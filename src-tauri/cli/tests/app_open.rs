//! A write command on a project the running app has open is refused (the app's next save would overwrite it); a
//! project the app does not have open is edited. The app is played by a small Node pipe server (skipped without node).
mod run;
use run::{fixture, has_node, Res};
use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};

/// a pipe server answering `state` with this open file; returns once it listens
fn fake_app(name: &str, open: &str) -> Res<std::process::Child> {
    let js = r#"const net=require('net'),[name,open]=process.argv.slice(1);
const where=process.platform==='win32'?'\\\\.\\pipe\\'+name:require('path').join(require('os').tmpdir(),name+'.sock');
net.createServer((s)=>s.on('data',()=>s.end(JSON.stringify({ok:true,app:{filePath:open,dirty:false}})+'\n')))
.listen(where,()=>console.log('ready'));"#;
    let mut child = Command::new("node").args(["-e", js, name, open]).stdout(Stdio::piped()).spawn()?;
    let mut line = String::new();
    BufReader::new(child.stdout.as_mut().ok_or("the server's output is not piped")?).read_line(&mut line)?;
    assert_eq!(line.trim(), "ready");
    Ok(child)
}

#[test]
fn a_project_open_in_the_app_is_not_written() -> Res {
    if !has_node() {
        return Ok(());
    }
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("app-open");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir)?;
    let p = dir.join("p.vproj");
    std::fs::write(&p, fixture("project.vproj")?)?;
    let name = format!("sori-test-app-{}", std::process::id());
    let sori = |args: &[&str]| -> Res<String> {
        let mut c = Command::new(env!("CARGO_BIN_EXE_sori"));
        Ok(String::from_utf8(c.args(args).current_dir(&dir).env("SORI_PIPE", &name).output()?.stdout)?)
    };
    // the app has P.VPROJ open: case aside on Windows, the same file
    let open = if cfg!(windows) { p.display().to_string().to_uppercase() } else { p.display().to_string() };
    let mut app = fake_app(&name, &open)?;
    let (out, read_only) = (sori(&["track", "add", "p.vproj"]), sori(&["info", "p.vproj"]));
    app.kill()?;
    let _ = app.wait();
    let (out, read_only) = (out?, read_only?);
    assert!(out.starts_with("{\"ok\":false,\"error\":\"NODE_ONLY\""), "{out}");
    assert!(read_only.starts_with("{\"ok\":true"), "info does not ask the app: {read_only}");
    assert!(std::fs::read(&p)? == fixture("project.vproj")?, "the open project was written");

    let mut app = fake_app(&name, &dir.join("other.vproj").display().to_string())?;
    let out = sori(&["track", "add", "p.vproj"]);
    app.kill()?;
    let _ = app.wait();
    let out = out?;
    assert!(out.starts_with("{\"ok\":true"), "{out}");
    Ok(())
}
