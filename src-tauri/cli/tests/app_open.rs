//! A write command on a project the running app has open is refused (the app's next save would overwrite it); a
//! project the app does not have open is edited. The app is played by a small Node pipe server (skipped without node).
mod run;
use run::{fixture, has_node};
use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};

/// a pipe server answering `state` with this open file; returns once it listens
fn fake_app(name: &str, open: &str) -> std::process::Child {
    let js = r#"const net=require('net'),[name,open]=process.argv.slice(1);
const where=process.platform==='win32'?'\\\\.\\pipe\\'+name:require('path').join(require('os').tmpdir(),name+'.sock');
net.createServer((s)=>s.on('data',()=>s.end(JSON.stringify({ok:true,app:{filePath:open,dirty:false}})+'\n')))
.listen(where,()=>console.log('ready'));"#;
    let mut child = Command::new("node").args(["-e", js, name, open]).stdout(Stdio::piped()).spawn().unwrap();
    let mut line = String::new();
    BufReader::new(child.stdout.as_mut().unwrap()).read_line(&mut line).unwrap();
    assert_eq!(line.trim(), "ready");
    child
}

#[test]
fn a_project_open_in_the_app_is_not_written() {
    if !has_node() {
        return;
    }
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("app-open");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join("p.vproj");
    std::fs::write(&p, fixture("project.vproj")).unwrap();
    let name = format!("sori-test-app-{}", std::process::id());
    let sori = |args: &[&str]| {
        let mut c = Command::new(env!("CARGO_BIN_EXE_sori"));
        String::from_utf8(c.args(args).current_dir(&dir).env("SORI_PIPE", &name).output().unwrap().stdout).unwrap()
    };
    // the app has P.VPROJ open: case aside on Windows, the same file
    let open = if cfg!(windows) { p.display().to_string().to_uppercase() } else { p.display().to_string() };
    let mut app = fake_app(&name, &open);
    let out = sori(&["track", "add", "p.vproj"]);
    let read_only = sori(&["info", "p.vproj"]);
    app.kill().unwrap();
    let _ = app.wait();
    assert!(out.starts_with("{\"ok\":false,\"error\":\"NODE_ONLY\""), "{out}");
    assert!(read_only.starts_with("{\"ok\":true"), "info does not ask the app: {read_only}");
    assert!(std::fs::read(&p).unwrap() == fixture("project.vproj"), "the open project was written");

    let mut app = fake_app(&name, &dir.join("other.vproj").display().to_string());
    let out = sori(&["track", "add", "p.vproj"]);
    app.kill().unwrap();
    let _ = app.wait();
    assert!(out.starts_with("{\"ok\":true"), "{out}");
}
