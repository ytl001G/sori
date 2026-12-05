//! Running the Node CLI and this one on the same files, one after the other in the same folder (so paths in the
//! answers match), and comparing what they print and save.
#![allow(dead_code)] // each test file uses part of it
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

pub fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().and_then(Path::parent).unwrap().to_path_buf()
}
pub fn fixture(name: &str) -> Vec<u8> {
    let p = repo().join("src-tauri/core/tests/fixtures/gen").join(name);
    std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}
/// node, if it is there (the parity tests are skipped without it)
pub fn has_node() -> bool {
    let ok = Command::new("node").arg("--version").output().is_ok_and(|o| o.status.success());
    if !ok {
        eprintln!("node not found: the Node parity tests are skipped");
    }
    ok
}

/// a .vproj's head JSON with a new edit, the blobs kept (made-up damage and old shapes for the loader)
pub fn rewrite(bytes: &[u8], edit: impl FnOnce(&mut Value)) -> Vec<u8> {
    let jlen = u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
    let mut head: Value = serde_json::from_slice(&bytes[12..12 + jlen]).unwrap();
    edit(&mut head);
    let json = serde_json::to_vec(&head).unwrap();
    let mut out = bytes[..8].to_vec();
    out.extend_from_slice(&(json.len() as u32).to_le_bytes());
    out.extend_from_slice(&json);
    out.resize((12 + json.len()).div_ceil(4) * 4, 0);
    out.extend_from_slice(&bytes[(12 + jlen).div_ceil(4) * 4..]);
    out
}

/// a .vproj made comparable: source ids (fresh on every JS load) numbered in file order; the JSON head as text and
/// the blobs as bytes. Other files: as they are.
fn comparable(bytes: Vec<u8>) -> (String, Vec<u8>) {
    if !bytes.starts_with(b"VPRJ") {
        return (String::new(), bytes);
    }
    let jlen = u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
    let mut text = String::from_utf8(bytes[12..12 + jlen].to_vec()).unwrap();
    let head: Value = serde_json::from_str(&text).unwrap();
    for (i, s) in head["sources"].as_array().unwrap().iter().enumerate() {
        let id = serde_json::to_string(&s["id"]).unwrap();
        text = text.replace(&id, &format!("\"#{i}\""));
    }
    (text, bytes[(12 + jlen).div_ceil(4) * 4..].to_vec())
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
pub fn trace(cli: &Cli, dir: &Path, files: &[(&str, Vec<u8>)], steps: &[Vec<String>]) -> Trace {
    let _ = std::fs::remove_dir_all(dir);
    std::fs::create_dir_all(dir).unwrap();
    for (name, bytes) in files {
        std::fs::write(dir.join(name), bytes).unwrap();
    }
    let mut out = Trace { steps: vec![], files: vec![], blobs: vec![] };
    for args in steps {
        // a pipe nobody serves: the CLIs must not ask a Sori running on this computer
        let pipe = format!("sori-parity-none-{}", std::process::id());
        let o = command(cli).args(args).current_dir(dir).env("SORI_PIPE", pipe).output().unwrap();
        out.steps.push((o.status.code().unwrap_or(-1), String::from_utf8_lossy(&o.stdout).into_owned()));
    }
    let mut names: Vec<_> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name()).collect();
    names.sort();
    for n in names {
        let (head, blobs) = comparable(std::fs::read(dir.join(&n)).unwrap());
        out.files.push((n.to_string_lossy().into_owned(), head, blobs.len()));
        out.blobs.push(blobs);
    }
    out
}

/// Node and Rust on the same files and steps: the same answers, the same files
pub fn same(case: &str, files: &[(&str, Vec<u8>)], steps: &[&[&str]]) {
    let steps: Vec<Vec<String>> = steps.iter().map(|s| s.iter().map(|x| (*x).to_owned()).collect()).collect();
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("parity").join(case);
    let js = trace(&Cli::Node, &dir, files, &steps);
    let rs = trace(&Cli::Rust, &dir, files, &steps);
    // a Node that could not start prints nothing: that must fail, not compare equal to a Rust that did the same
    for (i, (_, out)) in js.steps.iter().enumerate() {
        assert!(out.starts_with("{\"ok\":") && out.ends_with("}\n"), "{case}: Node step {} printed {out:?}", i + 1);
    }
    for (i, (a, b)) in js.steps.iter().zip(&rs.steps).enumerate() {
        assert_eq!(a, b, "{case}: step {} ({:?}) answers differ (left Node, right Rust)", i + 1, steps[i]);
    }
    assert_eq!(js.files, rs.files, "{case}: saved files differ (left Node, right Rust)");
    assert!(js.blobs == rs.blobs, "{case}: saved sound differs");
}
