//! Running the Node CLI and this one on the same files, one after the other in the same folder (so paths in the
//! answers match), and comparing what they print and save.
#![allow(dead_code)] // each test file uses part of it
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

/// what a test returns: a step that cannot run fails the test with its error, no panic needed
pub type Res<T = ()> = Result<T, Box<dyn std::error::Error>>;

pub fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..") // src-tauri/cli -> the repo
}
pub fn fixture(name: &str) -> Res<Vec<u8>> {
    let p = repo().join("src-tauri/core/tests/fixtures/gen").join(name);
    std::fs::read(&p).map_err(|e| format!("{}: {e}", p.display()).into())
}
/// node, if it is there (the parity tests are skipped without it)
pub fn has_node() -> bool {
    let ok = Command::new("node").arg("--version").output().is_ok_and(|o| o.status.success());
    if !ok {
        eprintln!("node not found: the Node parity tests are skipped");
    }
    ok
}

/// the length of a .vproj's JSON head
fn head_len(bytes: &[u8]) -> Res<usize> {
    let b: [u8; 4] = bytes.get(8..12).ok_or("a .vproj shorter than its header")?.try_into()?;
    Ok(u32::from_le_bytes(b) as usize)
}

/// a .vproj's head JSON with a new edit, the blobs kept (made-up damage and old shapes for the loader). The edit
/// answers None when the head has not the shape it expects
pub fn rewrite(bytes: &[u8], edit: impl FnOnce(&mut Value) -> Option<()>) -> Res<Vec<u8>> {
    let jlen = head_len(bytes)?;
    let mut head: Value = serde_json::from_slice(&bytes[12..12 + jlen])?;
    edit(&mut head).ok_or("the fixture's head has another shape than the edit expects")?;
    let json = serde_json::to_vec(&head)?;
    let mut out = bytes[..8].to_vec();
    out.extend_from_slice(&(json.len() as u32).to_le_bytes());
    out.extend_from_slice(&json);
    out.resize((12 + json.len()).div_ceil(4) * 4, 0);
    out.extend_from_slice(&bytes[(12 + jlen).div_ceil(4) * 4..]);
    Ok(out)
}

/// a .vproj made comparable: source ids (fresh on every JS load) numbered in file order; the JSON head as text and
/// the blobs as bytes. Other files: as they are.
fn comparable(bytes: Vec<u8>) -> Res<(String, Vec<u8>)> {
    if !bytes.starts_with(b"VPRJ") {
        return Ok((String::new(), bytes));
    }
    let jlen = head_len(&bytes)?;
    let mut text = String::from_utf8(bytes[12..12 + jlen].to_vec())?;
    let head: Value = serde_json::from_str(&text)?;
    for (i, s) in head["sources"].as_array().ok_or("a head without sources")?.iter().enumerate() {
        let id = serde_json::to_string(&s["id"])?;
        text = text.replace(&id, &format!("\"#{i}\""));
    }
    Ok((text, bytes[(12 + jlen).div_ceil(4) * 4..].to_vec()))
}

/// what one implementation did: per step its exit code and stdout, then every file in the folder
#[derive(PartialEq, Debug)]
pub struct Trace {
    pub steps: Vec<(i32, String)>,
    pub files: Vec<(String, String, usize)>,
    pub blobs: Vec<Vec<u8>>,
}

pub enum Cli {
    Node,
    Rust,
}

fn command(cli: &Cli) -> Command {
    match cli {
        Cli::Node => {
            let mut c = Command::new("node");
            c.arg(repo().join("src/cli/sori.js"));
            c
        }
        Cli::Rust => Command::new(env!("CARGO_BIN_EXE_sori")),
    }
}

/// the files put in a fresh folder, then each step run in it
pub fn trace(cli: &Cli, dir: &Path, files: &[(&str, Vec<u8>)], steps: &[Vec<String>]) -> Res<Trace> {
    let _ = std::fs::remove_dir_all(dir);
    std::fs::create_dir_all(dir)?;
    for (name, bytes) in files {
        std::fs::write(dir.join(name), bytes)?;
    }
    let mut out = Trace { steps: vec![], files: vec![], blobs: vec![] };
    for args in steps {
        // a pipe nobody serves: the CLIs must not ask a Sori running on this computer
        let pipe = format!("sori-parity-none-{}", std::process::id());
        let o = command(cli).args(args).current_dir(dir).env("SORI_PIPE", pipe).output()?;
        out.steps.push((o.status.code().unwrap_or(-1), String::from_utf8_lossy(&o.stdout).into_owned()));
    }
    let mut names = std::fs::read_dir(dir)?.map(|e| e.map(|e| e.file_name())).collect::<Result<Vec<_>, _>>()?;
    names.sort();
    for n in names {
        let (head, blobs) = comparable(std::fs::read(dir.join(&n))?)?;
        out.files.push((n.to_string_lossy().into_owned(), head, blobs.len()));
        out.blobs.push(blobs);
    }
    Ok(out)
}

/// Node and Rust on the same files and steps: the same answers, the same files
pub fn same(case: &str, files: &[(&str, Vec<u8>)], steps: &[&[&str]]) -> Res {
    let steps: Vec<Vec<String>> = steps.iter().map(|s| s.iter().map(|x| (*x).to_owned()).collect()).collect();
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("parity").join(case);
    let js = trace(&Cli::Node, &dir, files, &steps)?;
    let rs = trace(&Cli::Rust, &dir, files, &steps)?;
    // a Node that could not start prints nothing: that must fail, not compare equal to a Rust that did the same
    for (i, (_, out)) in js.steps.iter().enumerate() {
        assert!(out.starts_with("{\"ok\":") && out.ends_with("}\n"), "{case}: Node step {} printed {out:?}", i + 1);
    }
    for (i, (a, b)) in js.steps.iter().zip(&rs.steps).enumerate() {
        assert_eq!(a, b, "{case}: step {} ({:?}) answers differ (left Node, right Rust)", i + 1, steps[i]);
    }
    assert_eq!(js.files, rs.files, "{case}: saved files differ (left Node, right Rust)");
    assert!(js.blobs == rs.blobs, "{case}: saved sound differs");
    Ok(())
}
