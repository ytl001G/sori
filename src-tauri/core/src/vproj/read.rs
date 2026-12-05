//! Loading a .vproj (fileio.js loadSteps): every value checked or clamped like the JS loader (a trust boundary:
//! files from disk). Not ported: effect / master clamping (fxparams.js) and the script text clean-up (unescape,
//! trim, cut to length, renumbering): those values are kept as written and the JS app applies them when it loads
//! a file this crate saved, so it opens to the same project.
use super::model::{Clip, Line, Marker, Project, Script, Track};
use super::sources::{fail, read_head, read_sources, Pool, Sources, DAMAGED_FILE};
use crate::{js, Result};
use serde_json::Value;

fn read_clip(src: &Sources, c: &Value) -> Result<Clip> {
    let bad = || fail("클립 정보가 손상됐어요");
    let s = c.get("src").and_then(|id| src.by_id.get(&js::string(Some(id), ""))).ok_or_else(bad)?;
    let [offset, length, start] = ["offset", "length", "start"].map(|k| js::int(c.get(k)));
    let (Some(offset), Some(length), Some(start)) = (offset, length, start) else {
        return Err(bad());
    };
    if offset < 0 || length < 1 || offset + length > s.frames() as i64 || start < 0 {
        return Err(bad());
    }
    let length = length as u64;
    let fade = |k: &str| js::int(c.get(k)).unwrap_or(0).clamp(0, length as i64) as u64; // clampFades
    let fade_in = fade("fadeIn");
    let shape = |k: &str| {
        let v = c.get(k).and_then(Value::as_str);
        v.filter(|s| matches!(*s, "smooth" | "fast" | "slow")).map(str::to_owned)
    };
    Ok(Clip {
        name: js::string(c.get("name"), ""),
        start: start as u64,
        offset: offset as u64,
        length,
        src: s.clone(), // the clip shares the source: one more handle (a count), no samples copied
        gain: js::num(c.get("gain"), 0.0, 4.0, 1.0),
        fade_in,
        fade_out: fade("fadeOut").min(length - fade_in),
        fade_in_shape: shape("fadeInShape"),
        fade_out_shape: shape("fadeOutShape"),
    })
}

/// a saved track or take; its clips are checked against their sources
fn read_track(src: &Sources, t: &mut Value) -> Result<Track> {
    let clips = match t.get("clips") {
        _ if !t.is_object() => return Err(fail("트랙 정보가 손상됐어요")),
        None | Some(Value::Null) => vec![],
        Some(Value::Array(cs)) => cs.iter().map(|c| read_clip(src, c)).collect::<Result<_>>()?,
        Some(_) => return Err(fail("트랙 정보가 손상됐어요")),
    };
    let color = t.get("color").and_then(Value::as_str);
    let hex = |s: &&str| s.len() == 7 && s.starts_with('#') && s[1..].bytes().all(|b| b.is_ascii_hexdigit());
    let color = color.filter(hex).map(str::to_owned);
    Ok(Track {
        name: js::string(t.get("name"), "트랙"),
        color,
        gain: js::num(t.get("gain"), 0.0, 2.0, 1.0),
        pan: js::num(t.get("pan"), -1.0, 1.0, 0.0),
        mute: js::truthy(t.get("mute")),
        solo: js::truthy(t.get("solo")),
        fx: t.get_mut("fx").map(Value::take), // moved out of the file's JSON, which is dropped after the load
        clips,
    })
}

fn read_markers(ms: Option<&Value>) -> Vec<Marker> {
    let list = ms.and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
    let mut out: Vec<Marker> = list
        .iter()
        .filter_map(|m| {
            let frame = js::int(m.get("frame")).filter(|&f| f >= 0)? as u64;
            Some(Marker { frame, name: js::slice16(&js::string(m.get("name"), ""), 100) })
        })
        .collect();
    out.sort_by_key(|m| m.frame); // stable, like Array#sort
    out
}

fn read_line(src: &Sources, l: &mut Value) -> Result<Line> {
    let takes = match l.get_mut("takes") {
        Some(Value::Array(ts)) => ts.iter_mut().map(|t| read_track(src, t)).collect::<Result<Vec<_>>>()?,
        _ => vec![],
    };
    let star = js::int(l.get("star")).filter(|&i| i >= 0 && (i as usize) < takes.len());
    Ok(Line {
        char: js::string(l.get("char"), ""),
        num: l.get_mut("num").map_or(Value::Null, Value::take),
        text: js::string(l.get("text"), ""),
        memo: js::string(l.get("memo"), ""),
        state: (l.get("state").and_then(Value::as_str) == Some("redo")).then(|| "redo".into()),
        star: star.map(|i| i as usize),
        takes,
    })
}

/// v3+: the lines with their takes (entries that are not objects are dropped, as the JS loader does)
fn read_script(src: &Sources, ms: &mut Value) -> Result<Script> {
    let rows = ms.get_mut("lines").and_then(Value::as_array_mut).ok_or_else(|| fail(DAMAGED_FILE))?;
    let rows = rows.iter_mut().filter(|l| l.is_object() || l.is_array());
    let lines: Vec<Line> = rows.map(|l| read_line(src, l)).collect::<Result<_>>()?;
    let line = js::int(ms.get("line")).filter(|&i| i >= 0 && (i as usize) < lines.len());
    Ok(Script { line: line.unwrap_or(0) as usize, chars: ms.get_mut("chars").map(Value::take), lines })
}

/// `char-005`: a line's name as the app shows it (script.js lineName)
fn line_name(l: &Line) -> String {
    let num = match &l.num {
        Value::String(s) => s.to_owned(),
        n => format!("{:0>3}", js::string(Some(n), "")),
    };
    format!("{}-{num}", l.char)
}

/// 손상된 테이크 알림: the tracks (names) and takes (line name + take name) that play a damaged source
fn damaged_labels(tracks: &[Track], script: Option<&Script>, src: &Sources) -> Vec<String> {
    let bad = |t: &&Track| t.clips.iter().any(|c| src.damaged.contains(c.src.id()));
    match script {
        _ if src.damaged.is_empty() => vec![],
        // a copy: the list of names stands beside the tracks in the project, and each track keeps its own
        None => tracks.iter().filter(bad).map(|t| t.name.clone()).collect(),
        Some(s) => {
            let takes = |l: &Line| l.takes.iter().filter(bad).map(|t| format!("{} {}", line_name(l), t.name)).collect();
            s.lines.iter().flat_map(|l| -> Vec<String> { takes(l) }).collect()
        }
    }
}

/// A .vproj's bytes to a project; `pool` gives a backup's sound (자동 백업).
pub fn load(bytes: &[u8], pool: Option<Pool>) -> Result<Project> {
    // a copy: the sources keep ranges of the file's bytes, which a borrowed slice cannot give them (load_owned: none)
    load_owned(bytes.to_vec(), pool)
}

/// load, keeping the file's bytes: the sources' blobs are ranges of them (not copied out)
pub fn load_owned(bytes: Vec<u8>, pool: Option<Pool>) -> Result<Project> {
    let file = std::sync::Arc::new(bytes);
    let mut h = read_head(&file)?;
    let src = read_sources(&file, &h, pool)?;
    let (ver, m) = (h.ver, &mut h.meta);
    let tracks = m.get_mut("tracks").and_then(Value::as_array_mut).ok_or_else(|| fail(DAMAGED_FILE))?;
    let tracks: Vec<Track> = tracks.iter_mut().map(|t| read_track(&src, t)).collect::<Result<_>>()?;
    let ms = m.get_mut("script").filter(|s| ver >= 3 && s.get("lines").is_some_and(Value::is_array));
    let script = ms.map(|s| read_script(&src, s)).transpose()?;
    let beats = js::int(m.get("beats")).filter(|b| (1..=12).contains(b));
    Ok(Project {
        sample_rate: js::int(m.get("sampleRate")).ok_or_else(|| fail(DAMAGED_FILE))? as u32,
        master: m.get_mut("master").map(Value::take),
        bpm: js::num(m.get("bpm"), 20.0, 300.0, 120.0),
        beats: beats.unwrap_or(4) as u32,
        grid: if m.get("grid").and_then(Value::as_str) == Some("beats") { "beats" } else { "time" }.into(),
        markers: read_markers(m.get("markers")),
        damaged: damaged_labels(&tracks, script.as_ref(), &src),
        tracks: if script.is_some() { vec![] } else { tracks },
        script,
    })
}
