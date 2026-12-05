//! The project as .vproj stores it (docs/architecture.md "Data model"). Frames are integer sample frames at the
//! project rate. Differences from the JS objects: no runtime ids (track, clip, marker, line ids are not saved; a
//! line's ★ is a take index), and in a script project the lines own their takes and `tracks` stays empty (the JS app
//! keeps the current line's takes in `project.tracks`). Effect settings, the master and the script's characters are
//! kept as the JSON they were read from: the JS app clamps them when it loads the file.
use crate::audiopack;
use serde::{Serialize, Serializer};
use serde_json::Value;
use std::fmt;
use std::ops::Deref;
use std::sync::{Arc, OnceLock};

/// Packed sound bytes: a range of a loaded file's bytes, shared (a 60 min take is not copied out of its file), or
/// bytes of their own (a new pack, a pool file).
#[derive(Clone)]
pub struct Blob {
    data: Arc<Vec<u8>>,
    at: usize,
    len: usize,
}

impl Blob {
    pub(crate) fn of_file(data: &Arc<Vec<u8>>, at: usize, len: usize) -> Self {
        // one more handle on the file's bytes (a count), so the blob is a range of them and nothing is copied
        Blob { data: Arc::clone(data), at, len }
    }
}
impl From<Vec<u8>> for Blob {
    fn from(v: Vec<u8>) -> Self {
        let len = v.len();
        Blob { data: Arc::new(v), at: 0, len }
    }
}
impl Deref for Blob {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        &self.data[self.at..self.at + self.len]
    }
}
impl PartialEq for Blob {
    fn eq(&self, o: &Self) -> bool {
        **self == **o
    }
}
impl fmt::Debug for Blob {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Blob({} bytes)", self.len)
    }
}

/// A source's packed blob (audiopack) and its sha1, as saved.
#[derive(Debug, Clone, PartialEq)]
pub struct Packed {
    pub blob: Blob,
    pub hash: String,
}

impl Packed {
    pub fn of(blob: Vec<u8>) -> Self {
        let hash = sha1(&blob);
        Packed { blob: blob.into(), hash }
    }
}

pub(crate) fn sha1(b: &[u8]) -> String {
    sha1_smol::Sha1::from(b).digest().to_string()
}

/// Sound that never changes (Invariant 1): 1 or 2 channels of equal length. Packed once, on first save; a loaded
/// source keeps its file's blob, so saving it again writes the same bytes. A loaded source whose hash checked out
/// is decoded on first use (as the JS app): file commands that never touch samples never decode a 60 min take.
pub struct Source {
    id: String,
    channels: usize,
    frames: usize,
    ch: OnceLock<Vec<Vec<f32>>>,
    packed: OnceLock<Packed>,
}

impl Source {
    pub fn new(id: impl Into<String>, ch: Vec<Vec<f32>>) -> Self {
        let (channels, frames) = (ch.len(), ch.first().map_or(0, Vec::len));
        Source { id: id.into(), channels, frames, ch: OnceLock::from(ch), packed: OnceLock::new() }
    }
    pub(crate) fn with_packed(id: String, ch: Vec<Vec<f32>>, p: Packed) -> Self {
        let s = Source::new(id, ch);
        let _ = s.packed.set(p);
        s
    }
    /// decoded on first ch(); a blob that does not unpack then gives silence (its hash matched the file's)
    pub(crate) fn lazy(id: String, channels: usize, frames: usize, p: Packed) -> Self {
        Source { id, channels, frames, ch: OnceLock::new(), packed: OnceLock::from(p) }
    }
    pub fn id(&self) -> &str {
        &self.id
    }
    pub fn ch(&self) -> &[Vec<f32>] {
        self.ch.get_or_init(|| {
            let sound = self.packed.get().and_then(|p| audiopack::unpack(&p.blob, self.channels, self.frames).ok());
            sound.unwrap_or_else(|| {
                (0..self.channels).map(|_| audiopack::zeros(self.frames).unwrap_or_default()).collect()
            })
        })
    }
    pub fn channels(&self) -> usize {
        self.channels
    }
    pub fn frames(&self) -> usize {
        self.frames
    }
    /// the blob saves write (packed now if this source has none yet)
    pub fn packed(&self) -> &Packed {
        self.packed.get_or_init(|| Packed::of(audiopack::pack(self.ch())))
    }
}

impl fmt::Debug for Source {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Source({}, {} ch x {})", self.id, self.channels(), self.frames())
    }
}

fn src_id<S: Serializer>(s: &Arc<Source>, ser: S) -> Result<S::Ok, S::Error> {
    ser.serialize_str(&s.id)
}
fn no(b: &bool) -> bool {
    !b
}
fn redo_state<S: Serializer>(_: &bool, ser: S) -> Result<S::Ok, S::Error> {
    ser.serialize_str("redo")
}
fn star_index<S: Serializer>(s: &Option<usize>, ser: S) -> Result<S::Ok, S::Error> {
    ser.serialize_i64(s.map_or(-1, |i| i as i64))
}

/// A window (offset, length) into a source, placed at `start` on the timeline. Fields in the file's order.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Clip {
    pub name: String,
    pub start: u64,
    pub offset: u64,
    pub length: u64,
    #[serde(serialize_with = "src_id")]
    pub src: Arc<Source>,
    pub gain: f64,
    pub fade_in: u64,
    pub fade_out: u64,
    /// 'smooth' | 'fast' | 'slow'; None = linear
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fade_in_shape: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fade_out_shape: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Track {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    pub gain: f64,
    pub pan: f64,
    pub mute: bool,
    pub solo: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fx: Option<Value>,
    pub clips: Vec<Clip>,
}

/// what the timeline snaps to; the loader reads anything but "beats" as Time, as the JS one does
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Grid {
    #[default]
    Time,
    Beats,
}

impl Grid {
    /// the name as the file and the command line write it
    pub fn named(name: &str) -> Option<Grid> {
        match name {
            "time" => Some(Grid::Time),
            "beats" => Some(Grid::Beats),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Marker {
    pub frame: u64,
    pub name: String,
}

/// A script line (대본 녹음 모드); `num` is a number or the text as written.
#[derive(Debug, Clone, Serialize)]
pub struct Line {
    pub char: String,
    pub num: Value,
    pub text: String,
    pub memo: String,
    /// marked 다시 녹음 (the file's state: "redo"; the loader drops any other state, as the JS one does)
    #[serde(rename = "state", skip_serializing_if = "no", serialize_with = "redo_state")]
    pub redo: bool,
    #[serde(serialize_with = "star_index")]
    pub star: Option<usize>,
    pub takes: Vec<Track>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Script {
    /// the current line's index
    pub line: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chars: Option<Value>,
    pub lines: Vec<Line>,
}

#[derive(Debug, Clone)]
pub struct Project {
    pub sample_rate: u32,
    pub master: Option<Value>,
    pub bpm: f64,
    pub beats: u32,
    pub grid: Grid,
    pub markers: Vec<Marker>,
    pub tracks: Vec<Track>,
    pub script: Option<Script>,
    /// load result: tracks (or "line take") playing a source that opened as silence; never saved
    pub damaged: Vec<String>,
}

impl Default for Project {
    fn default() -> Self {
        Project {
            sample_rate: 48000,
            master: None,
            bpm: 120.0,
            beats: 4,
            grid: Grid::Time,
            markers: vec![],
            tracks: vec![],
            script: None,
            damaged: vec![],
        }
    }
}
