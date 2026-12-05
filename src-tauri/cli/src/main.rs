//! `sori`: the file commands of Sori's AI command line that need no audio (docs/cli.md), a port of src/cli on
//! sori-core. Prints one JSON line, the same bytes as the Node CLI for the same command and file; exit code 0 = ok,
//! 1 = error. What needs audio decoding or rendering (import, export, apply, measure, ...), `live`, `batch` and help
//! stay in Node: those are answered with NODE_ONLY.
#![forbid(unsafe_code)] // file commands: nothing here needs memory checks turned off
#![warn(clippy::too_many_lines)]

mod args;
mod clips;
mod edit;
mod fx;
mod jsx;
mod pipe;
mod pow;
mod project;
mod script;
mod summary;
mod tracks;
mod verbs;

use args::{track_no, Val};
use project::{fresh, kind, load, resolve, save, Ctx};
use serde_json::{Map, Value};
use std::io::Write;
use verbs::{Verb, PORTED};

/// the error codes the answers carry (docs/cli.md), as the Node CLI writes them: a misspelt code does not compile
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Code {
    AppNotResponding,
    BadArg,
    BadProject,
    Changed,
    Exists,
    Failed,
    NodeOnly,
    NothingToDo,
    NotScript,
    NoClip,
    NoFile,
    NoMarker,
    NoTrack,
    ReadFailed,
    ScriptProject,
    UnknownCommand,
    WriteFailed,
}

impl Code {
    pub fn as_str(self) -> &'static str {
        match self {
            Code::AppNotResponding => "APP_NOT_RESPONDING",
            Code::BadArg => "BAD_ARG",
            Code::BadProject => "BAD_PROJECT",
            Code::Changed => "CHANGED",
            Code::Exists => "EXISTS",
            Code::Failed => "FAILED",
            Code::NodeOnly => "NODE_ONLY",
            Code::NothingToDo => "NOTHING_TO_DO",
            Code::NotScript => "NOT_SCRIPT",
            Code::NoClip => "NO_CLIP",
            Code::NoFile => "NO_FILE",
            Code::NoMarker => "NO_MARKER",
            Code::NoTrack => "NO_TRACK",
            Code::ReadFailed => "READ_FAILED",
            Code::ScriptProject => "SCRIPT_PROJECT",
            Code::UnknownCommand => "UNKNOWN_COMMAND",
            Code::WriteFailed => "WRITE_FAILED",
        }
    }
}

/// an error answer: { ok: false, error, message, usage? }
#[derive(Debug)]
pub struct Fail {
    pub code: Code,
    pub message: String,
    pub usage: Option<String>,
}

impl Fail {
    pub fn new(code: Code, message: impl Into<String>) -> Self {
        Fail { code, message: message.into(), usage: None }
    }
    fn json(self) -> Value {
        let mut m = Map::new();
        m.insert("ok".into(), false.into());
        m.insert("error".into(), self.code.as_str().into());
        m.insert("message".into(), self.message.into());
        if let Some(u) = self.usage {
            m.insert("usage".into(), u.into());
        }
        Value::Object(m)
    }
}

fn node_only(what: &str) -> Fail {
    Fail::new(
        Code::NodeOnly,
        format!(
            "{what} is not in this sori (it needs audio, the running app or the help text): run the same command with \
             the Node command line, node src/cli/sori.js"
        ),
    )
}

/// help: the first word; --help anywhere; -h first or last
fn is_help(argv: &[String]) -> bool {
    argv.is_empty()
        || argv
            .iter()
            .enumerate()
            .any(|(i, x)| (i == 0 && (x == "help" || x == "-h")) || x == "--help" || (x == "-h" && i == argv.len() - 1))
}

/// --track / --to-track given by name -> numbers in the project's order
fn track_names(c: &mut Ctx) -> Result<(), Fail> {
    let names: Vec<&str> = c.p.tracks.iter().map(|t| t.name.as_str()).collect();
    let o = &mut c.o;
    for k in ["track", "to-track"] {
        let v = match o.get(k) {
            Some(Val::Trk(r)) => Val::Num(track_no(&names, r, k)?),
            Some(Val::Trks(rs)) => Val::Nums(rs.iter().map(|r| track_no(&names, r, k)).collect::<Result<_, _>>()?),
            _ => continue,
        };
        o.insert(k.into(), v);
    }
    Ok(())
}

fn execute(v: &Verb, o: std::collections::HashMap<String, Val>, file: std::path::PathBuf) -> Result<Value, Fail> {
    let mut c = Ctx { p: fresh(48000), o, file, made: 0, stamp: None };
    if v.name != "new" {
        let (p, made, stamp) = load(&c.file)?;
        (c.p, c.made, c.stamp) = (p, made, Some(stamp));
        kind(&c.p, v.kind, &c.file, v.use_)?;
        if v.takes && c.p.script.is_some() {
            return Err(node_only(&format!("\"{}\" on a script project's takes", v.name)));
        }
        if v.takes && ["line", "take", "to-take"].iter().any(|k| c.o.contains_key(*k)) {
            let message = "--line / --take are for script projects; this project has tracks: use --track";
            return Err(Fail::new(Code::NotScript, message));
        }
        track_names(&mut c)?;
    }
    let res = (v.run)(&mut c)?;
    if v.write {
        save(&c)?;
    }
    let mut out = Map::from_iter([("ok".to_owned(), Value::Bool(true))]);
    if let Value::Object(res) = res {
        out.extend(res);
    }
    Ok(Value::Object(out))
}

fn run(argv: &[String]) -> Result<Value, Fail> {
    if is_help(argv) {
        return Err(node_only("help"));
    }
    if argv[0] == "live" {
        return Err(node_only("live"));
    }
    let Some(name) = verbs::verb_of(argv) else { return Err(verbs::unknown(argv)) };
    let Some(v) = PORTED.iter().find(|v| v.name == name) else { return Err(node_only(&format!("\"{name}\""))) };
    let p = verbs::parse(v, argv.get(name.split(" ").count()..).unwrap_or_default())?;
    let cwd = std::env::current_dir().map_err(|e| Fail::new(Code::Failed, e.to_string()))?;
    let file = resolve(&cwd, p.pos[0]);
    if v.write {
        pipe::check(&file)?;
    }
    execute(v, p.o, file)
}

fn main() {
    let argv: Vec<String> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    let res = run(&argv).unwrap_or_else(Fail::json);
    // an answer that cannot be written as JSON is itself an error answer
    let (ok, mut line) = match sori_core::js::stringify(&res) {
        Ok(line) => (res["ok"] == Value::Bool(true), line),
        Err(_) => (false, br#"{"ok":false,"error":"FAILED","message":"the answer could not be written"}"#.to_vec()),
    };
    line.push(b'\n');
    let _ = std::io::stdout().lock().write_all(&line);
    std::process::exit(if ok { 0 } else { 1 });
}
