//! Shared by the parity tests: the fixtures `tests/fixtures/make.js` wrote with the JS app's modules.
#![allow(dead_code)] // each test file uses part of it
use sori_core::vproj::{Project, Source, Track};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

/// what a test returns: a step that cannot run fails the test with its error, no panic needed
pub type Res<T = ()> = Result<T, Box<dyn std::error::Error>>;

#[derive(serde::Deserialize)]
pub struct PackCase {
    pub name: String,
    pub channels: usize,
    pub length: usize,
    pub kind: u8,
    pub decoded: String,
}
#[derive(serde::Deserialize)]
pub struct WavCase {
    pub input: String,
    pub file: String,
    pub channels: usize,
    pub length: usize,
    pub rate: u32,
    pub bits: u16,
}
/// gen/manifest.json: each case with the sha1 of the samples the JS decodes
#[derive(serde::Deserialize)]
pub struct Manifest {
    pub pack: Vec<PackCase>,
    pub wav: Vec<WavCase>,
    pub vproj: HashMap<String, Vec<String>>,
}

pub fn gen() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/gen")
}
pub fn bytes(name: &str) -> Res<Vec<u8>> {
    std::fs::read(gen().join(name)).map_err(|e| format!("{name}: {e}").into())
}
pub fn manifest() -> Res<Manifest> {
    Ok(serde_json::from_slice(&bytes("manifest.json")?)?)
}
/// a .f32 input: channels one after another, little endian
pub fn input(name: &str, channels: usize, length: usize) -> Res<Vec<Vec<f32>>> {
    let b = bytes(&format!("{name}.f32"))?;
    let all: Vec<f32> = b.as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes(*c)).collect();
    assert_eq!(all.len(), channels * length, "{name}");
    Ok(all.chunks(length).map(<[f32]>::to_vec).collect())
}
/// sha1 of samples as the JS hashes them (each channel's float32 bytes, one after another)
pub fn sound_sha(chs: &[Vec<f32>]) -> String {
    let mut h = sha1_smol::Sha1::new();
    for v in chs.iter().flatten() {
        h.update(&v.to_le_bytes());
    }
    h.digest().to_string()
}
/// the project's sources once each, in file order (current line's takes first in a script project)
pub fn sources(p: &Project) -> Vec<&Source> {
    let mut tracks: Vec<_> = p.tracks.iter().collect();
    if let Some(s) = &p.script {
        tracks.extend(&s.lines[s.line].takes);
        tracks.extend(s.lines.iter().flat_map(|l| &l.takes));
    }
    let mut seen = HashSet::new();
    let all = tracks.into_iter().flat_map(|t| &t.clips).map(|c| &*c.src);
    all.filter(|s| seen.insert(s.id().to_owned())).collect()
}
/// the project with every source rebuilt from its samples (ids prefixed), so a save packs them here
pub fn repacked(p: &Project, prefix: &str) -> Project {
    let fresh: HashMap<&str, Arc<Source>> = sources(p)
        .into_iter()
        .map(|s| (s.id(), Arc::new(Source::new(format!("{prefix}{}", s.id()), s.ch().to_vec()))))
        .collect();
    let redo = |ts: &mut Vec<Track>| {
        // one more handle on the rebuilt source (a count): clips that shared a source share the new one too
        ts.iter_mut().flat_map(|t| &mut t.clips).for_each(|c| c.src = Arc::clone(&fresh[c.src.id()]));
    };
    let mut q = p.clone(); // a copy: the test compares a second project with the one it was made from
    redo(&mut q.tracks);
    q.script.iter_mut().flat_map(|s| &mut s.lines).for_each(|l| redo(&mut l.takes));
    q
}
/// a pool reading the fixture's pool folder
pub fn pool(hash: &str) -> Option<Vec<u8>> {
    std::fs::read(gen().join("pool").join(hash)).ok()
}
