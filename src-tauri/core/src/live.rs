//! The client side of the `sori live` pipe (src/cli/pipe.js), shared by the Rust CLI and the Tauri app's start
//! check. The running app writes "<pipe id> <secret>" to <app data>/Sori/live-pipe, which only this user can read,
//! and adds `proof` = sha1(secret + the request's nonce) to every reply. Pipe names are listed to every account, so
//! a program of another account could serve a name a crashed run left behind; without the secret it cannot prove
//! itself, and such a reply counts as no app.
use serde_json::Value;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// <app data>/Sori/live-pipe: the pipe name (and secret) the running app wrote down
pub fn name_file() -> PathBuf {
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

/// the reply's proof for a request's nonce (pipe.js proof())
pub fn proof(secret: &str, nonce: &str) -> String {
    sha1_smol::Sha1::from(format!("{secret}{nonce}")).digest().to_string()
}

/// SORI_PIPE (smoke runs: no secret), else the pipe and secret the running app wrote down; None: no app served one
fn pipe() -> Option<(PathBuf, Option<String>)> {
    let (id, secret) = match std::env::var("SORI_PIPE") {
        Ok(id) => (id, None),
        Err(_) => {
            let text = std::fs::read_to_string(name_file()).ok()?;
            let mut parts = text.split_whitespace();
            (parts.next()?.to_string(), parts.next().map(str::to_string))
        }
    };
    let path =
        if cfg!(windows) { PathBuf::from(format!(r"\\.\pipe\{id}")) } else { std::env::temp_dir().join(id + ".sock") };
    Some((path, secret))
}

#[cfg(windows)]
fn connect(p: &Path) -> std::io::Result<impl Read + Write> {
    std::fs::OpenOptions::new().read(true).write(true).open(p)
}
#[cfg(unix)]
fn connect(p: &Path) -> std::io::Result<impl Read + Write> {
    std::os::unix::net::UnixStream::connect(p)
}

fn ask_at(p: &Path, op: &str, secret: Option<&str>, ms: u64) -> Result<Option<Value>, String> {
    let mut s = match connect(p) {
        Err(e) if matches!(e.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused) => {
            return Ok(None)
        }
        Err(e) => return Err(e.to_string()),
        Ok(s) => s,
    };
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    // only has to differ per request: a program of another account never sees a reply of the app to copy
    let nonce = format!("{now:x}{:x}", std::process::id());
    let req = format!("{{\"op\":\"{op}\",\"nonce\":\"{nonce}\",\"deadline\":{}}}\n", now / 1_000_000 + u128::from(ms));
    s.write_all(req.as_bytes()).map_err(|e| e.to_string())?;
    let mut buf = vec![];
    s.read_to_end(&mut buf).map_err(|e| e.to_string())?;
    let res: Value = serde_json::from_slice(&buf).map_err(|_| "Sori sent an unreadable reply".to_string())?;
    let proven = secret.is_none_or(|k| res["proof"].as_str() == Some(proof(k, &nonce).as_str()));
    Ok(proven.then_some(res))
}

/// the running app's reply to `op` (`state`, or `ping`, which the pipe answers without the page); Ok(None): no app
/// (nothing listening, or a reply without the app's proof); Err: it did not answer within `ms`
pub fn ask(op: &'static str, ms: u64) -> Result<Option<Value>, String> {
    let Some((p, secret)) = pipe() else { return Ok(None) };
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || _ = tx.send(ask_at(&p, op, secret.as_deref(), ms)));
    rx.recv_timeout(Duration::from_millis(ms)).unwrap_or_else(|_| Err(format!("Sori did not answer within {ms} ms")))
}

#[cfg(test)]
mod tests {
    // the same value pipe.js proof() gives (test/unit/pipe.js)
    #[test]
    fn proof_matches_node() {
        assert_eq!(super::proof("ab", "cd"), "81fe8bfe87576c3ecb22426f8e57847382917acf");
    }
}
