//! `sori live`: the local named pipe of src/cli/pipe.js, same framing and names. One JSON request line per
//! connection, one JSON reply line, then the pipe closes. SORI_PIPE names it (smoke runs); else a new random name
//! each run, written to %APPDATA%\Sori\live-pipe once it listens, with a secret: each reply carries its proof
//! (sori_core::live). The request goes to the page as the 'live' event
//! (id, request); the page answers with send('live-reply', id, result).
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
// a lock a panicking thread left (poisoned) still holds a whole map: it is used as it is
use std::sync::{Arc, Mutex, PoisonError};
use tauri::{AppHandle, Emitter, Manager};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};
use tokio::sync::oneshot;

const OPS: [&str; 9] = [
    "state", "commands", "run", "select", "script", "verb", "settings", "find", "history",
];
const MAX: usize = 1 << 16; // request bytes

#[derive(Default)]
pub struct Live {
    pending: Mutex<HashMap<u64, oneshot::Sender<Value>>>,
    seq: AtomicU64,
}

impl Live {
    pub fn reply(&self, id: u64, res: Value) {
        if let Some(done) = self
            .pending
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&id)
        {
            let _ = done.send(res);
        }
    }
}

// unpredictable, so another account cannot take the name first (the security model of pipe.js); None: the OS
// gave no random bytes, and a guessable name would let another account answer for the app
fn random_hex() -> Option<String> {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).ok()?;
    Some(b.iter().map(|x| format!("{x:02x}")).collect())
}

/// whether a Sori already serves the pipe written down: the Electron build shares the data folder but not the
/// single-instance lock, and two apps would overwrite each other's autosave. Only a reply with the app's proof counts:
/// a name a crashed run left opens nothing, or a program of another account that cannot prove itself
pub fn other_app() -> bool {
    std::env::var_os("SORI_PIPE").is_none()
        && matches!(sori_core::live::ask("ping", 3000), Ok(Some(_)))
}

pub fn serve(app: AppHandle) {
    let fixed = std::env::var("SORI_PIPE").ok();
    let write_name = fixed.is_none();
    // the secret stays in this process and the user's own name file
    let (Some(id), Some(secret)) = (
        fixed.or_else(|| random_hex().map(|h| "sori-live-".to_string() + &h)),
        random_hex(),
    ) else {
        return; // no live mode in this run
    };
    let secret: Arc<str> = secret.into();
    let full = format!(r"\\.\pipe\{id}");
    tauri::async_runtime::spawn(async move {
        // could not listen: no live mode in this run
        let Ok(mut server) = ServerOptions::new().first_pipe_instance(true).create(&full) else {
            return;
        };
        if write_name {
            let f = sori_core::live::name_file();
            let _ = f.parent().map(std::fs::create_dir_all);
            let _ = std::fs::write(f, format!("{id} {secret}")); // not written: sori live answers NO_APP
        }
        loop {
            let connected = server.connect().await.is_ok();
            // the next instance before this one is handled, so a second client never finds no pipe (and a broken
            // instance is never waited on again)
            let Ok(next) = ServerOptions::new().create(&full) else {
                return;
            };
            let conn = std::mem::replace(&mut server, next);
            if connected {
                // one more handle on the app (a count) for the task: it outlives this loop step
                tauri::async_runtime::spawn(handle(conn, app.clone(), Arc::clone(&secret)));
            }
        }
    });
}

async fn request(app: &AppHandle, req: Value) -> Value {
    let closed =
        json!({ "ok": false, "error": "NO_WINDOW", "message": "the Sori window is closed" });
    if app.get_webview_window("main").is_none() {
        return closed;
    }
    let live = app.state::<Live>();
    let id = live.seq.fetch_add(1, Ordering::Relaxed) + 1;
    let (tx, rx) = oneshot::channel();
    live.pending
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(id, tx);
    let left = req.get("deadline").and_then(Value::as_f64).map(late);
    if app.emit("sori:live", (id, req)).is_err() {
        return closed;
    }
    // a page that never answers (hung, reloaded): past the CLI's own deadline nobody waits for this entry
    let Some(left) = left else {
        return rx.await.unwrap_or(closed);
    };
    match tokio::time::timeout(left, rx).await {
        Ok(res) => res.unwrap_or(closed),
        Err(_) => {
            live.pending
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .remove(&id);
            json!({ "ok": false, "error": "TIMEOUT", "message": "the app did not answer in time" })
        }
    }
}

/// a second past the request's deadline (ms since 1970, the CLI's clock: the same computer), a day at most
fn late(deadline: f64) -> std::time::Duration {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    let left = deadline - now.map_or(0.0, |d| d.as_secs_f64() * 1000.0);
    std::time::Duration::from_millis(left.clamp(0.0, 86_400_000.0) as u64 + 1000)
}

async fn handle(mut conn: NamedPipeServer, app: AppHandle, secret: Arc<str>) {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    let line = loop {
        match conn.read(&mut chunk).await {
            Ok(0) | Err(_) => return,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
        }
        if buf.len() > MAX {
            return;
        }
        if let Some(nl) = buf.iter().position(|&c| c == b'\n') {
            buf.truncate(nl);
            break buf;
        }
    };
    let mut req: Option<Value> = serde_json::from_slice(&line).ok();
    // for the proof, not for the app
    let nonce = req
        .as_mut()
        .and_then(Value::as_object_mut)
        .and_then(|o| o.remove("nonce"));
    let known = req
        .as_ref()
        .and_then(|r| r.get("op"))
        .and_then(Value::as_str)
        .is_some_and(|op| OPS.contains(&op));
    let mut res = match req {
        // ping: answered here, never queued behind the page (the other shell's "is a Sori running" check)
        Some(req) if req.get("op").and_then(Value::as_str) == Some("ping") => json!({ "ok": true }),
        Some(req) if known => request(&app, req).await,
        _ => {
            json!({ "ok": false, "error": "BAD_REQUEST", "message": format!("ops: {}", OPS.join(", ")) })
        }
    };
    if let (Some(Value::String(n)), Some(o)) = (nonce, res.as_object_mut()) {
        o.insert("proof".into(), sori_core::live::proof(&secret, &n).into());
    }
    let mut out = serde_json::to_vec(&res).unwrap_or_default();
    out.push(b'\n');
    if conn.write_all(&out).await.is_ok() {
        // the client reads the reply before the pipe closes (closing first can drop unread bytes).
        // unsafe: FlushFileBuffers is a raw Win32 call and tokio's pipe has no safe flush; waiting for the client to
        // close first is no way out either (pipe.js and the CLI wait for this side to close). The handle is valid:
        // `conn` lives until this await ends
        let h = std::os::windows::io::AsRawHandle::as_raw_handle(&conn) as isize;
        let _ = tauri::async_runtime::spawn_blocking(move || unsafe {
            let h = windows::Win32::Foundation::HANDLE(h as *mut _);
            let _ = windows::Win32::Storage::FileSystem::FlushFileBuffers(h);
        })
        .await;
    }
}
