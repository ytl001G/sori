//! What this sori leaves to the Node CLI is answered with NODE_ONLY (exit code 1) and changes no file.
mod run;
use run::{fixture, Res};
use std::process::Command;

#[test]
fn node_only_commands_name_the_node_cli() -> Res {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("node-only");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir)?;
    let (p, s) = (dir.join("p.vproj"), dir.join("s.vproj"));
    std::fs::write(&p, fixture("project.vproj")?)?;
    std::fs::write(&s, fixture("script.vproj")?)?;
    let cases: &[&[&str]] = &[
        &[],
        &["--help"],
        &["help", "info"],
        &["live", "state"],
        &["import", "p.vproj", "a.wav"],
        &["export", "p.vproj", "out.wav"],
        &["apply", "p.vproj", "fxGain"],
        &["track", "sort", "p.vproj"],
        &["clip", "merge", "p.vproj", "--track", "1"],
        &["fx", "p.vproj", "--track", "1", "eq", "--on"],
        &["batch", "p.vproj", "-"],
        &["script", "take", "remove", "s.vproj", "--line", "캐릭터A-001", "--take", "1"],
        &["clip", "split", "s.vproj", "--at", "0.001", "--line", "캐릭터A-001"],
    ];
    let before = (std::fs::read(&p)?, std::fs::read(&s)?);
    for args in cases {
        let o = Command::new(env!("CARGO_BIN_EXE_sori")).args(*args).current_dir(&dir).output()?;
        let out = String::from_utf8(o.stdout)?;
        assert_eq!(o.status.code(), Some(1), "{args:?}");
        assert!(out.starts_with("{\"ok\":false,\"error\":\"NODE_ONLY\""), "{args:?}: {out}");
        assert!(out.contains("node src/cli/sori.js") && out.ends_with("}\n"), "{args:?}: {out}");
    }
    assert!((std::fs::read(&p)?, std::fs::read(&s)?) == before, "a Node-only command changed a file");
    Ok(())
}
