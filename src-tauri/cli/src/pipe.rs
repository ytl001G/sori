//! A file command must not race the app (src/cli/sori.js openInApp): a project open there would be overwritten by
//! its next save. Asks the running Sori over its local pipe (src/cli/pipe.js) which file it has open; the Node CLI
//! runs the command in the app then, this one refuses and names the Node CLI.
use crate::{Code, Fail};
use serde_json::Value;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// <app data>/Sori/live-pipe: the random pipe name the running app wrote down
fn name_file() -> PathBuf {
    let env = |k: &str| std::env::var_os(k).map(PathBuf::from);
    let home = env("USERPROFILE").or_else(|| env("HOME")).unwrap_or_default();
    let base = if cfg!(windows) {
        env("APPDATA").unwrap_or_else(|| home.join("AppData").join("Roaming"))
    } else if cfg!(target_os = "macos") {
        home.join("Library").join("Application Support")
    } else {
        env("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config"))
    };
    base.join("Sori").join("live-pipe")
}
/// SORI_PIPE, else the one the running app wrote down; None: no app has served one
fn pipe_name() -> Option<PathBuf> {
    let id =
        std::env::var("SORI_PIPE").ok().or_else(|| Some(std::fs::read_to_string(name_file()).ok()?.trim().into()))?;
    Some(if cfg!(windows) { PathBuf::from(format!(r"\\.\pipe\{id}")) } else { std::env::temp_dir().join(id + ".sock") })
}

#[cfg(windows)]
fn connect(p: &Path) -> std::io::Result<impl Read + Write> {
    std::fs::OpenOptions::new().read(true).write(true).open(p)
}
#[cfg(unix)]
fn connect(p: &Path) -> std::io::Result<impl Read + Write> {
    std::os::unix::net::UnixStream::connect(p)
}

/// the app's state reply; Ok(None): no app (nothing listening)
fn state(p: PathBuf) -> Result<Option<Value>, String> {
    let mut s = match connect(&p) {
        Err(e) if matches!(e.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused) => {
            return Ok(None)
        }
        Err(e) => return Err(e.to_string()),
        Ok(s) => s,
    };
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis());
    s.write_all(format!("{{\"op\":\"state\",\"deadline\":{}}}\n", now + 3000).as_bytes()).map_err(|e| e.to_string())?;
    let mut buf = vec![];
    s.read_to_end(&mut buf).map_err(|e| e.to_string())?;
    serde_json::from_slice(&buf).map(Some).map_err(|_| "Sori sent an unreadable reply".into())
}

/// Err when the running app has `file` open (or does not answer)
pub fn check(file: &Path) -> Result<(), Fail> {
    let Some(p) = pipe_name() else { return Ok(()) };
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || _ = tx.send(state(p)));
    let reply =
        rx.recv_timeout(Duration::from_secs(3)).unwrap_or_else(|_| Err("Sori did not answer within 3 s".into()));
    let res = match reply {
        Ok(None) => return Ok(()),
        Ok(Some(v)) => v,
        Err(why) => {
            let message = format!("Sori is running but did not answer ({why}); it may be showing a dialog. Try again");
            return Err(Fail::new(Code::AppNotResponding, message));
        }
    };
    let norm = |s: &str| {
        let p = crate::project::resolve(Path::new(""), s).display().to_string();
        if cfg!(windows) {
            p.to_lowercase()
        } else {
            p
        }
    };
    let open = res["app"]["filePath"].as_str().filter(|fp| !fp.is_empty());
    if open.is_none_or(|fp| norm(fp) != norm(&file.display().to_string())) {
        return Ok(());
    }
    let message = format!(
        "{} is open in Sori: run this command with the Node command line (node src/cli/sori.js), which runs it in \
         the app as one undo step",
        file.display()
    );
    Err(Fail::new(Code::NodeOnly, message))
}
