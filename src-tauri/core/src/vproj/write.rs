//! Saving a .vproj (fileio.js saveProject / saveThin): the same JSON text and blob layout as the JS app.
use super::model::{Marker, Packed, Project, Script, Source, Track};
use super::sources::{MAGIC, VERSION};
use crate::js;
use serde::Serialize;
use serde_json::Value;
use std::collections::HashSet;
use std::io::{self, Write};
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
fn write_to(p: &Project, pool: bool, sources: Vec<SourceOut>, blobs: &[&Packed], w: &mut impl Write) -> io::Result<()> {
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
    let pad = (12 + json.len()).div_ceil(4) * 4 - 12 - json.len();
    let mut top = Vec::with_capacity(12 + json.len() + pad);
    top.extend_from_slice(MAGIC);
    top.extend_from_slice(&VERSION.to_le_bytes());
    top.extend_from_slice(&(json.len() as u32).to_le_bytes());
    top.extend_from_slice(&json);
    top.resize(top.len() + pad, 0);
    w.write_all(&top)?;
    for b in blobs {
        w.write_all(&b.blob)?;
    }
    Ok(())
}

fn entry<'a>(s: &'a Source, e: &'a Packed, byte_offset: Option<usize>) -> SourceOut<'a> {
    let (id, channels, length) = (s.id(), s.channels(), s.frames());
    SourceOut { id, channels, length, byte_offset, size: e.blob.len(), hash: &e.hash }
}

/// The project as .vproj bytes into `w` (sources packed now if they have no blob yet).
pub fn write_project(p: &Project, w: &mut impl Write) -> io::Result<()> {
    let list = sources_of(p);
    let blobs: Vec<&Packed> = list.iter().map(|s| s.packed()).collect();
    let mut off = 0;
    let entries = list.iter().zip(&blobs).map(|(s, e)| {
        off += e.blob.len();
        entry(s, e, Some(off - e.blob.len()))
    });
    write_to(p, false, entries.collect(), &blobs, w)
}

/// The project as .vproj bytes.
pub fn save_project(p: &Project) -> Vec<u8> {
    let mut out = Vec::new();
    write_project(p, &mut out).expect("a Vec takes every write");
    out
}

/// 자동 백업: the project without its sound (each source names its blob by sha1), and the blobs for the pool.
pub fn save_thin(p: &Project) -> (Vec<u8>, Vec<&Packed>) {
    let list = sources_of(p);
    let blobs: Vec<&Packed> = list.iter().map(|s| s.packed()).collect();
    let entries = list.iter().zip(&blobs).map(|(s, e)| entry(s, e, None)).collect();
    let mut out = Vec::new();
    write_to(p, true, entries, &[], &mut out).expect("a Vec takes every write");
    (out, blobs)
}
