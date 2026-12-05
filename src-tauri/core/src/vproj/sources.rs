//! The .vproj header and the sound part of a load (fileio.js readHead / readSources / blobFrom / packedSource).
use super::model::{sha1, Blob, Packed, Source};
use crate::{audiopack, js, Error, Result};
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

pub const MAGIC: &[u8; 4] = b"VPRJ";
pub const VERSION: u32 = 4;

/// A backup's pool: a blob's bytes by its sha1 (None: its pool file is gone).
pub type Pool<'a> = &'a dyn Fn(&str) -> Option<Vec<u8>>;

pub(crate) fn fail(why: &str) -> Error {
    Error::Format(format!("프로젝트 파일을 읽을 수 없어요: {why}"))
}
pub(crate) const DAMAGED_FILE: &str = "손상된 파일이에요";
const BAD_SOUND: &str = "소리 데이터가 손상됐어요";

/// The parsed JSON head of a .vproj, its version and where the sound starts.
pub struct Head {
    pub ver: u32,
    pub meta: Map<String, Value>,
    pub data_start: usize,
}

pub fn read_head(bytes: &[u8]) -> Result<Head> {
    if bytes.len() < 12 {
        return Err(fail("파일이 너무 짧아요"));
    }
    if &bytes[..4] != MAGIC {
        return Err(fail("Sori 프로젝트가 아니에요"));
    }
    let u32_at = |i: usize| u32::from_le_bytes([bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]);
    let ver = u32_at(4);
    if ver > VERSION {
        return Err(fail("더 새 버전의 Sori에서 만든 파일이에요. Sori를 업데이트하세요"));
    }
    if ver < 1 {
        return Err(fail("지원하지 않는 버전이에요"));
    }
    let jlen = u32_at(8) as usize;
    if 12 + jlen > bytes.len() {
        return Err(fail(DAMAGED_FILE));
    }
    let meta = match serde_json::from_slice(&bytes[12..12 + jlen]) {
        Ok(Value::Object(m)) => m,
        _ => return Err(fail(DAMAGED_FILE)),
    };
    // shortcut: a fractional or string rate (never written by Sori) is refused here, JS would open it
    let rate = js::int(meta.get("sampleRate")).is_some_and(|r| (3000..=768000).contains(&r));
    let arr = |k: &str| meta.get(k).is_some_and(Value::is_array);
    if !rate || !arr("tracks") || !arr("sources") {
        return Err(fail(DAMAGED_FILE));
    }
    Ok(Head { ver, meta, data_start: (12 + jlen).div_ceil(4) * 4 })
}

/// The sources by id, and the ids of those that opened as silence (damaged).
pub struct Sources {
    pub by_id: HashMap<String, Arc<Source>>,
    pub damaged: HashSet<String>,
}

pub fn read_sources(file: &Arc<Vec<u8>>, h: &Head, pool: Option<Pool>) -> Result<Sources> {
    let pooled = js::truthy(h.meta.get("pool"));
    if pooled && pool.is_none() {
        return Err(fail("백업 조각이라 Sori의 파일 > 백업에서 열기로만 열 수 있어요"));
    }
    let list = h.meta.get("sources").and_then(Value::as_array).ok_or_else(|| fail(DAMAGED_FILE))?;
    let ok = |m: &Value| {
        // more frames than a JS Float32Array holds (2^32 - 1) cannot be a Sori take: refused before any decode (a
        // source is decoded on first use, so a forged length must not get that far)
        js::int(m.get("length")).is_some_and(|n| (1..=u32::MAX as i64).contains(&n))
            && matches!(js::int(m.get("channels")), Some(1 | 2))
    };
    if !list.iter().all(ok) {
        return Err(fail(BAD_SOUND));
    }
    let start = h.data_start.min(file.len());
    let data = &file[start..];
    let mut out = Sources { by_id: HashMap::new(), damaged: HashSet::new() };
    let mut off = Some(0i64);
    for m in list {
        if h.ver >= 4 && !pooled && js::int(m.get("byteOffset")) != off {
            return Err(fail(BAD_SOUND)); // blobs one after another
        }
        off = off.zip(js::int(m.get("size"))).and_then(|(a, b)| a.checked_add(b));
        let id = js::string(m.get("id"), "undefined");
        let s = if h.ver >= 4 {
            packed_source(file, start, m, pool.filter(|_| pooled), &id)?
        } else {
            Some(raw_source(data, m, &id)?)
        };
        let s = match s {
            Some(s) => s,
            None => {
                // a copy: the id is a key in two tables (the damaged ones, and every source below)
                out.damaged.insert(id.clone());
                silence(m, &id)?
            }
        };
        out.by_id.insert(id, Arc::new(s));
    }
    Ok(out)
}

/// (channels, frames) of a checked source entry
fn dims(m: &Value) -> (usize, usize) {
    (js::int(m.get("channels")).unwrap_or(1) as usize, js::int(m.get("length")).unwrap_or(1) as usize)
}

/// a damaged source opens as silence of its stated size, with no blob: the next save packs the silence
fn silence(m: &Value, id: &str) -> Result<Source> {
    let (c, n) = dims(m);
    Ok(Source::new(id, (0..c).map(|_| audiopack::zeros(n)).collect::<Result<_>>()?))
}

/// v1-v3: float32 channels one after another
fn raw_source(data: &[u8], m: &Value, id: &str) -> Result<Source> {
    let (c, n) = dims(m);
    let at = js::int(m.get("byteOffset")).filter(|&o| o >= 0 && o % 4 == 0).map(|o| o as usize);
    let at = at.filter(|&o| o + c * n * 4 <= data.len()).ok_or_else(|| fail(BAD_SOUND))?;
    let mut blob = vec![0u8]; // a raw-kind blob: the same bytes after the kind byte
    blob.extend_from_slice(&data[at..at + c * n * 4]);
    Ok(Source::new(id, audiopack::unpack(&blob, c, n)?))
}

/// v4: a packed blob in the file, or in the backup pool; Ok(None) = missing, or not its hash
fn blob_from(file: &Arc<Vec<u8>>, start: usize, m: &Value, pool: Option<Pool>) -> Result<Option<Blob>> {
    let hash = m.get("hash");
    if let Some(pool) = pool {
        let h = hash.and_then(Value::as_str).unwrap_or("");
        if h.len() != 40 || !h.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f')) {
            return Err(fail(BAD_SOUND)); // checked before any read: a forged hash never reaches the pool
        }
        return Ok(pool(h).filter(|b| sha1(b) == h).map(Blob::from));
    }
    let (at, size) = (js::int(m.get("byteOffset")), js::int(m.get("size")));
    let range = at.zip(size).filter(|&(a, s)| a >= 0 && s >= 1).map(|(a, s)| a as usize..(a + s) as usize);
    let range = range.filter(|r| r.end <= file.len() - start).ok_or_else(|| fail(BAD_SOUND))?;
    let blob = Blob::of_file(file, start + range.start, range.len());
    let fine = hash.is_none_or(|h| h.as_str() == Some(sha1(&blob).as_str()));
    Ok(fine.then_some(blob))
}

/// 손상된 테이크만 무음: None when the blob is damaged (wrong hash, or an old file's blob that does not unpack). A
/// blob whose hash checked out is decoded on first use, as the JS app (Source::lazy)
fn packed_source(file: &Arc<Vec<u8>>, start: usize, m: &Value, pool: Option<Pool>, id: &str) -> Result<Option<Source>> {
    let Some(blob) = blob_from(file, start, m, pool)? else {
        return Ok(None);
    };
    let (c, n) = dims(m);
    if let Some(h) = m.get("hash").and_then(Value::as_str) {
        return Ok(Some(Source::lazy(id.to_owned(), c, n, Packed { hash: h.to_owned(), blob })));
    }
    // old files: no hash in the file, so the only check is that it unpacks
    let Ok(ch) = audiopack::unpack(&blob, c, n) else {
        return Ok(None);
    };
    Ok(Some(Source::with_packed(id.to_owned(), ch, Packed { hash: sha1(&blob), blob })))
}
