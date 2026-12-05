//! The other direction: files Rust writes, opened by the JS app's fileio (tests/fixtures/check.js) and compared with
//! the JS fixture they came from. Skipped with a note when node is not installed.
mod common;
use common::*;
use sori_core::{safewrite, vproj};
use std::path::{Path, PathBuf};
use std::process::Command;

/// Ok(false) = node missing
fn same_in_js(want: &Path, got: &Path, pool: Option<&Path>) -> std::io::Result<bool> {
    let script = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/check.js");
    let out = match Command::new("node").arg(script).arg(want).arg(got).args(pool).output() {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        r => r?,
    };
    let say = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    assert!(out.status.success(), "{}: {}{}", got.display(), say(&out.stdout), say(&out.stderr));
    Ok(true)
}

#[test]
fn js_opens_rust_files_to_the_same_project() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("node-check");
    let pool_dir = dir.join("pool");
    std::fs::create_dir_all(&pool_dir).unwrap();
    let mut files = vec![];
    // sound packed here, under the file's ids (the JS bytes) and under new ids (other bytes, the same project)
    let cases = [("project", "project", ""), ("script", "script", ""), ("legacy-v3", "script", "")];
    let renamed = [("project", "project", "rust-"), ("script", "script", "rust-")];
    for (src, want, prefix) in cases.into_iter().chain(renamed) {
        let p = repacked(&vproj::load(&bytes(&format!("{src}.vproj")), None).unwrap(), prefix);
        let got = dir.join(format!("{prefix}{src}.vproj"));
        vproj::save(&got, &p).unwrap();
        files.push((gen().join(format!("{want}.vproj")), got, None));
    }
    let p = repacked(&vproj::load(&bytes("thin.vproj"), Some(&pool)).unwrap(), "rust-");
    let (thin, blobs) = vproj::save_thin(&p);
    for b in blobs {
        safewrite::write_atomic(&pool_dir.join(&b.hash), &b.blob).unwrap();
    }
    safewrite::write_atomic(&dir.join("thin.vproj"), &thin).unwrap();
    files.push((gen().join("script.vproj"), dir.join("thin.vproj"), Some(pool_dir.clone())));
    for (want, got, pool) in &files {
        if !same_in_js(want, got, pool.as_deref()).unwrap() {
            println!("note: node not found, the JS side of the parity check was skipped");
            return;
        }
    }
}
