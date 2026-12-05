//! Saving a .vproj (fileio.js saveProject / saveThin): the same JSON text and blob layout as the JS app.
use super::model::{Marker, Packed, Project, Script, Source, Track};
use super::sources::{MAGIC, VERSION};
use crate::js;
use serde::Serialize;
use serde_json::Value;
use std::collections::HashSet;
use std::sync::Arc;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SourceOut<'a> {
    id: &'a str,
    channels: usize,
    length: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    byte_offset: Option<usize>,
    size: usize,
    hash: &'a str,
}

/// the JSON head, keys in the order JS writes them: `{ ...head, pool?, sources }`
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Head<'a> {
    sample_rate: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    master: Option<&'a Value>,
    bpm: f64,
    beats: u32,
    grid: &'a str,
    markers: &'a [Marker],
    tracks: &'a [Track],
    #[serde(skip_serializing_if = "Option::is_none")]
    script: Option<&'a Script>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pool: Option<bool>,
    sources: Vec<SourceOut<'a>>,
}

/// every source the project uses, once each by id, in the JS order: the current line's takes first (the JS app
/// keeps them in project.tracks), then every line's takes; a plain project: its tracks
fn sources_of(p: &Project) -> Vec<&Arc<Source>> {
    let tracks: Vec<&Track> = match &p.script {
        None => p.tracks.iter().collect(),
        Some(s) => {
            let now = s.lines.get(s.line).map_or(&[][..], |l| &l.takes[..]);
            now.iter().chain(s.lines.iter().flat_map(|l| &l.takes)).collect()
        }
    };
    let mut seen = HashSet::new();
    let clips = tracks.into_iter().flat_map(|t| &t.clips);
    clips.map(|c| &c.src).filter(|s| seen.insert(s.id())).collect()
}

/// "VPRJ" | version | JSON length | JSON | padding to 4 | the blobs
fn assemble(p: &Project, pool: bool, sources: Vec<SourceOut>, blobs: &[&Packed]) -> Vec<u8> {
    let head = Head {
        sample_rate: p.sample_rate,
        master: p.master.as_ref(),
        bpm: p.bpm,
        beats: p.beats,
        grid: &p.grid,
        markers: &p.markers,
        tracks: if p.script.is_some() { &[] } else { &p.tracks },
        script: p.script.as_ref(),
        pool: pool.then_some(true),
        sources,
    };
    let json = js::stringify(&head);
    let at0 = (12 + json.len()).div_ceil(4) * 4;
    let mut out = Vec::with_capacity(at0 + blobs.iter().map(|b| b.blob.len()).sum::<usize>());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&VERSION.to_le_bytes());
    out.extend_from_slice(&(json.len() as u32).to_le_bytes());
    out.extend_from_slice(&json);
    out.resize(at0, 0);
    for b in blobs {
        out.extend_from_slice(&b.blob);
    }
    out
}

fn entry<'a>(s: &'a Source, e: &'a Packed, byte_offset: Option<usize>) -> SourceOut<'a> {
    let (id, channels, length) = (s.id(), s.channels(), s.frames());
    SourceOut { id, channels, length, byte_offset, size: e.blob.len(), hash: &e.hash }
}

/// The project as .vproj bytes (sources packed now if they have no blob yet).
pub fn save_project(p: &Project) -> Vec<u8> {
    let list = sources_of(p);
    let blobs: Vec<&Packed> = list.iter().map(|s| s.packed()).collect();
    let mut off = 0;
    let entries = list.iter().zip(&blobs).map(|(s, e)| {
        off += e.blob.len();
        entry(s, e, Some(off - e.blob.len()))
    });
    assemble(p, false, entries.collect(), &blobs)
}

/// 자동 백업: the project without its sound (each source names its blob by sha1), and the blobs for the pool.
pub fn save_thin(p: &Project) -> (Vec<u8>, Vec<&Packed>) {
    let list = sources_of(p);
    let blobs: Vec<&Packed> = list.iter().map(|s| s.packed()).collect();
    let entries = list.iter().zip(&blobs).map(|(s, e)| entry(s, e, None)).collect();
    (assemble(p, true, entries, &[]), blobs)
}
