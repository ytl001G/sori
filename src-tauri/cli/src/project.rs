//! The project a command works on (src/cli/project.js): load it as the JS app has it after opening (effects
//! clamped, track colors, script texts), save it atomically unless the file changed since it was read.
use crate::args::Val;
use crate::fx::{clamp_chain, clamp_master, TRACK_KINDS};
use crate::{Code, Fail};
use sori_core::js;
use sori_core::vproj::{self, Clip, Project, Track};
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::time::SystemTime;

pub const COLORS: [&str; 8] = ["#38BDF8", "#A78BFA", "#F472B6", "#FBBF24", "#34D399", "#FB923C", "#60A5FA", "#E879F9"];

/// what a command has: the project, its flags, the file, how many tracks were made so far (state.js colorIdx:
/// each picks the next color), and the file's stamp as load read it
pub struct Ctx {
    pub p: Project,
    pub o: HashMap<String, Val>,
    pub file: PathBuf,
    pub made: usize,
    pub stamp: Option<Stamp>,
}

pub type Stamp = Option<(SystemTime, u64)>;
fn stamp_of(file: &Path) -> Stamp {
    let m = std::fs::metadata(file).ok()?;
    Some((m.modified().ok()?, m.len()))
}

/// path.resolve(cwd, p): absolute, `.` and `..` worked out
pub fn resolve(cwd: &Path, p: &str) -> PathBuf {
    let mut out = PathBuf::new();
    for c in cwd.join(p).components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => _ = out.pop(),
            c => out.push(c),
        }
    }
    out
}

/// which projects a verb takes: plain ones, script ones, or both
#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Plain,
    Script,
    Any,
}

/// a script project keeps its takes in its lines: what takes do not have is refused (use = the script command)
pub fn kind(p: &Project, want: Kind, where_: &Path, use_: Option<&str>) -> Result<(), Fail> {
    if want == Kind::Any || p.script.is_some() == (want == Kind::Script) {
        return Ok(());
    }
    let w = where_.display();
    if p.script.is_some() {
        let instead = use_.map_or("the \"script ...\" commands".to_owned(), |u| format!("\"sori {u}\""));
        return Err(Fail::new(Code::ScriptProject, format!("{w} is a script project (대본 녹음 모드): use {instead}")));
    }
    Err(Fail::new(Code::NotScript, format!("{w} is not a script project; make one with \"sori script import\"")))
}

/// the tracks as the app's loadProjectFile leaves them: effects clamped, a color for each that has none (each
/// track takes the next color either way)
fn normalize(p: &mut Project) -> usize {
    p.master = Some(clamp_master(p.master.as_ref()));
    if let Some(s) = &mut p.script {
        crate::script::normalize(s);
        return 0;
    }
    for (i, t) in p.tracks.iter_mut().enumerate() {
        t.fx = Some(clamp_chain(TRACK_KINDS, t.fx.as_ref()));
        t.color = t.color.take().or_else(|| Some(COLORS[i % COLORS.len()].into()));
    }
    p.tracks.len()
}

pub fn load(file: &Path) -> Result<(Project, usize, Stamp), Fail> {
    // stat before read: a write in between makes the stamp differ at save, never hides it
    let stamp = stamp_of(file);
    let bytes = std::fs::read(file).map_err(|e| {
        let none = e.kind() == std::io::ErrorKind::NotFound;
        let why = if none { "does not exist".into() } else { e.to_string() };
        Fail::new(if none { Code::NoFile } else { Code::ReadFailed }, format!("{}: {why}", file.display()))
    })?;
    let mut p = vproj::load_owned(bytes, None).map_err(|e| Fail::new(Code::BadProject, e.to_string()))?;
    let made = normalize(&mut p);
    Ok((p, made, stamp))
}

/// write-then-rename; refused when someone wrote the file since it was loaded
pub fn save(c: &Ctx) -> Result<(), Fail> {
    if c.stamp.is_some_and(|s| stamp_of(&c.file) != s) {
        let message =
            format!("{} changed on disk while the command ran; nothing was saved. Run it again", c.file.display());
        return Err(Fail::new(Code::Changed, message));
    }
    vproj::save(&c.file, &c.p).map_err(|e| Fail::new(Code::WriteFailed, format!("{}: {e}", c.file.display())))
}

/// a new, empty project (state.js newProjectData)
pub fn fresh(rate: u32) -> Project {
    Project { sample_rate: rate, master: Some(clamp_master(None)), ..Project::default() }
}
/// makeTrack: the next number's name and the next color, default mixer values and effects
pub fn make_track(c: &mut Ctx, name: Option<String>) -> Track {
    c.made += 1;
    Track {
        name: name.unwrap_or_else(|| format!("트랙 {}", c.p.tracks.len() + 1)),
        color: Some(COLORS[(c.made - 1) % COLORS.len()].into()),
        gain: 1.0,
        pan: 0.0,
        mute: false,
        solo: false,
        fx: Some(clamp_chain(TRACK_KINDS, None)),
        clips: vec![],
    }
}

// ---- flags, numbers and lookups as project.js has them ----
pub fn num(c: &Ctx, k: &str) -> Option<f64> {
    match c.o.get(k) {
        Some(Val::Num(x)) => Some(*x),
        Some(Val::Trk(crate::args::TrackRef::No(x))) => Some(*x),
        _ => None,
    }
}
/// a number the command's flag table requires (the parser refuses the command without it)
pub fn need(c: &Ctx, k: &str) -> Result<f64, Fail> {
    num(c, k).ok_or_else(|| crate::args::bad(format!("--{k} is required")))
}
/// a text flag's value, taken out of the flags (a command reads each of its flags once)
pub fn text(c: &mut Ctx, k: &str) -> Option<String> {
    match c.o.remove(k)? {
        Val::Str(s) => Some(s),
        other => {
            c.o.insert(k.into(), other);
            None
        }
    }
}
pub fn flag(c: &Ctx, k: &str) -> Option<bool> {
    match c.o.get(k) {
        Some(Val::Bool(b)) => Some(*b),
        _ => None,
    }
}
pub fn frames(c: &Ctx, sec: f64) -> u64 {
    js::round(sec * f64::from(c.p.sample_rate)) as u64
}
pub fn secs(c: &Ctx, f: u64) -> f64 {
    js::round(f as f64 / f64::from(c.p.sample_rate) * 1e4) / 1e4
}
/// an index from 1 (an integer flag value) -> from 0, if it is there
fn at(n: f64, len: usize) -> Option<usize> {
    (n >= 1.0 && n <= len as f64).then(|| n as usize - 1)
}
pub fn track(c: &Ctx, n: f64) -> Result<usize, Fail> {
    let len = c.p.tracks.len();
    at(n, len).ok_or_else(|| {
        Fail::new(Code::NoTrack, format!("track {} does not exist; the project has {len} track(s)", js::number(n)))
    })
}
pub fn clip_of(c: &Ctx, ti: usize, n: f64, k: f64) -> Result<usize, Fail> {
    let len = c.p.tracks[ti].clips.len();
    let message = || format!("track {} has no clip {}; it has {len}", js::number(n), js::number(k));
    at(k, len).ok_or_else(|| Fail::new(Code::NoClip, message()))
}
pub fn clips(c: &mut Ctx, ti: usize) -> &mut Vec<Clip> {
    &mut c.p.tracks[ti].clips
}
/// the name a command gives: trimmed, at most 100 characters, not empty
pub fn name(s: &str) -> Result<String, Fail> {
    let n = js::slice16(crate::jsx::js_trim(s), 100);
    if n.is_empty() {
        return Err(crate::args::bad("the name is empty"));
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// a file written by someone else since load is not overwritten; an untouched one saves
    #[test]
    fn save_refuses_a_file_changed_since_load() -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!("sori-cli-stamp-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let file = dir.join("p.vproj");
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../core/tests/fixtures/gen/project.vproj");
        std::fs::copy(&fixture, &file)?;
        let ctx = || {
            let (p, made, stamp) = load(&file).map_err(|e| e.message)?;
            Ok::<Ctx, String>(Ctx { p, o: HashMap::new(), file: dir.join("p.vproj"), made, stamp: Some(stamp) })
        };
        let c = ctx()?;
        let mut other = std::fs::OpenOptions::new().append(true).open(&file)?;
        std::io::Write::write_all(&mut other, b"x")?;
        drop(other);
        let before = std::fs::read(&file)?;
        assert!(save(&c).is_err_and(|e| e.code == Code::Changed));
        assert!(std::fs::read(&file)? == before, "the changed file was written");
        std::fs::copy(&fixture, &file)?;
        save(&ctx()?).map_err(|e| e.message)?;
        Ok(())
    }
}
