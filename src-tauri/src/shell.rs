//! The window's state and rules, as main.js: the close guard, the start file and a second start, the data folder,
//! and the smoke-only doors (win, resize, cli-run, smoke-done).
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
// a lock a panicking thread left (poisoned) still holds a whole value: it is used as it is
use std::sync::{Mutex, PoisonError};
use tauri::{AppHandle, Manager, PhysicalSize, WebviewWindow, WindowEvent};

pub struct Shell {
    pub smoke: bool,   // a self-test run: `data` is its temp folder, removed at the end
    pub hidden: bool,  // smoke draws off screen; SORI_SHOW=1 to watch it
    pub data: PathBuf, // %APPDATA%\Sori, Electron's userData: autosave and backups carry over (smoke: a temp folder)
    pub dirty: AtomicBool,
    pub recovering: AtomicBool, // the page is asking about / loading the autosave: it must survive any close
    pub closing: AtomicBool,
    pub crashed: AtomicBool,
    start_file: Mutex<Option<String>>,
    start_asked: AtomicBool,
}

// a double-clicked .vproj comes as an argument: at start, or to the running window
fn project_arg(argv: &[String], cwd: &Path) -> Option<String> {
    let f = argv
        .iter()
        .skip(1)
        .find(|a| a.to_lowercase().ends_with(".vproj"))?;
    Some(cwd.join(f).to_string_lossy().into_owned())
}

impl Shell {
    pub fn new() -> Self {
        let argv: Vec<String> = std::env::args().collect();
        let smoke = argv.iter().any(|a| a == "--smoke").then(|| {
            let mut r = [0u8; 6];
            let _ = getrandom::fill(&mut r);
            let id: String = r.iter().map(|x| format!("{x:02x}")).collect();
            // own live pipe: smoke never drives the user's app (the CLI child inherits it)
            std::env::set_var("SORI_PIPE", format!("sori-smoke-{}", std::process::id()));
            std::env::temp_dir().join(format!("sori-smoke-{id}"))
        });
        let roaming = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let (smoke, data) = match smoke {
            Some(dir) => (true, dir),
            None => (false, roaming.join("Sori")),
        };
        let _ = std::fs::create_dir_all(&data);
        let cwd = std::env::current_dir().unwrap_or_default();
        Shell {
            hidden: smoke && std::env::var_os("SORI_SHOW").is_none(),
            start_file: Mutex::new(if smoke {
                None
            } else {
                project_arg(&argv, &cwd)
            }),
            smoke,
            data,
            dirty: AtomicBool::new(false),
            recovering: AtomicBool::new(false),
            closing: AtomicBool::new(false),
            crashed: AtomicBool::new(false),
            start_asked: AtomicBool::new(false),
        }
    }

    /// window.__SORI_BOOT for host.js: argv, env (smoke only), the temp folder
    pub fn boot(&self) -> Value {
        let env: serde_json::Map<String, Value> = match self.smoke {
            true => std::env::vars().map(|(k, v)| (k, json!(v))).collect(),
            false => Default::default(),
        };
        let tmp = std::env::temp_dir()
            .to_string_lossy()
            .trim_end_matches('\\')
            .to_string(); // os.tmpdir()
        json!({ "args": std::env::args().collect::<Vec<_>>(), "env": env, "smoke": self.smoke, "tmpdir": tmp })
    }

    // until the page asks (after the recovery question) a new double-click only replaces it: two loads never overlap
    pub fn take_start_file(&self) -> Option<String> {
        self.start_asked.store(true, Relaxed);
        self.start_file
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }

    pub fn second_instance(&self, app: &AppHandle, argv: &[String], cwd: &str) {
        let f = project_arg(argv, Path::new(cwd));
        // before the page asked: kept for it; after: sent to it
        let to_page = if self.start_asked.load(Relaxed) {
            f
        } else {
            if f.is_some() {
                *self
                    .start_file
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner) = f;
            }
            None
        };
        let Some(win) = app.get_webview_window("main") else {
            return;
        };
        if !self.hidden {
            // a test window never comes forward
            let _ = win.unminimize();
            let _ = win.set_focus();
        }
        if let Some(f) = to_page {
            crate::emit(app, "open-path", vec![f.into()]);
        }
    }
}

// autosave files are only for crash recovery: a normal close removes them, and the folder holding their sound
fn drop_autosave(dir: &Path) {
    for f in ["autosave.vproj", "autosave.json"] {
        let _ = std::fs::remove_file(dir.join(f));
    }
    let _ = std::fs::remove_dir_all(dir.join("autosave"));
}

/// unsaved changes: the page asks in its own window and sends close-now; a normal close removes the autosave. A
/// crashed page cannot ask: the window closes and the autosave stays (also while the page is recovering)
pub fn guard_close(win: &WebviewWindow) {
    // one more handle on the app (a count): the event handler lives as long as the window
    let app = win.app_handle().clone();
    win.on_window_event(move |e| {
        if let WindowEvent::CloseRequested { api, .. } = e {
            if close_request(&app, false) {
                api.prevent_close();
            }
        }
    });
}

/// true: the close waits, the page asks. probe: smoke's close-request, the guard as a click on X would run it
/// (smoke's own closes never ask)
pub fn close_request(app: &AppHandle, probe: bool) -> bool {
    let sh = app.state::<Shell>();
    if sh.crashed.load(Relaxed) || sh.recovering.load(Relaxed) {
        return false;
    }
    if !sh.dirty.load(Relaxed) || (sh.smoke && !probe) || sh.closing.load(Relaxed) {
        drop_autosave(&sh.data);
        return false;
    }
    crate::emit(app, "ask-close", vec![]);
    true
}

/// the screen scale a hidden smoke run draws at: 1.5, a fractional scale (Electron's offscreen smoke covers 1);
/// SORI_SCALE sets another
pub fn hidden_scale() -> f64 {
    std::env::var("SORI_SCALE")
        .ok()
        .and_then(|s| s.parse().ok())
        .filter(|s: &f64| *s > 0.0)
        .unwrap_or(1.5)
}

/// Electron's window sizes (setSize, minWidth) are the outer window's; Tauri's are the inner. A hidden smoke run
/// draws at scale 1 (as Electron's offscreen window), so its CSS px are physical px
pub fn outer(win: &WebviewWindow, w: f64, h: f64) -> PhysicalSize<f64> {
    let s = if win.state::<Shell>().hidden {
        hidden_scale()
    } else {
        win.scale_factor().unwrap_or(1.0)
    };
    let (o, i) = (
        win.outer_size().unwrap_or_default(),
        win.inner_size().unwrap_or_default(),
    );
    let dx = o.width as f64 - i.width as f64;
    let dy = o.height as f64 - i.height as f64;
    PhysicalSize::new(w * s - dx, h * s - dy)
}

pub async fn smoke_invoke(win: &WebviewWindow, ch: &str, a: &[Value]) -> Result<Value, Value> {
    let hidden = win.state::<Shell>().hidden;
    let num = |i: usize| a.get(i).and_then(Value::as_f64).unwrap_or(0.0);
    let r = match (ch, a.first().and_then(Value::as_str)) {
        ("win", _) if hidden => Ok(()), // a hidden run is already not visible
        ("win", Some("minimize")) => win.minimize(),
        ("win", Some("restore")) => win.unminimize(),
        ("resize", _) => win.set_size(outer(win, num(0), num(1))),
        ("cli-run", _) => return Ok(cli_run(a).await),
        ("close-request", _) => {
            close_request(win.app_handle(), true);
            Ok(())
        }
        ("second-start", _) => {
            let argv: Vec<String> = a
                .first()
                .and_then(|v| Vec::<String>::deserialize(v).ok())
                .unwrap_or_default();
            let cwd = a.get(1).and_then(Value::as_str).unwrap_or("");
            win.state::<Shell>()
                .second_instance(win.app_handle(), &argv, cwd);
            Ok(())
        }
        _ => Ok(()),
    };
    r.map(|_| Value::Null)
        .map_err(|e| json!({ "message": e.to_string(), "code": null }))
}

// smoke steps run the real CLI (node src/cli/sori.js) as a child, from the repo this exe was built in (dev only)
async fn cli_run(a: &[Value]) -> Value {
    let s: Vec<String> = a
        .iter()
        .map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_string))
        .collect();
    let node = std::env::var("npm_node_execpath").unwrap_or_else(|_| "node".into());
    let sori = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("src/cli/sori.js");
    let mut cmd = tokio::process::Command::new(node);
    cmd.arg(sori)
        .args(&s[1..])
        .current_dir(&s[0])
        .kill_on_drop(true)
        .creation_flags(0x0800_0000); // no console
    let run = tokio::time::timeout(std::time::Duration::from_secs(60), cmd.output()).await;
    match run {
        Ok(Ok(o)) => {
            let (out, err) = (
                String::from_utf8_lossy(&o.stdout),
                String::from_utf8_lossy(&o.stderr),
            );
            let err = if err.is_empty() && !o.status.success() {
                o.status.to_string()
            } else {
                err.into_owned()
            };
            json!({ "out": out, "err": err })
        }
        Ok(Err(e)) => json!({ "out": "", "err": e.to_string() }),
        Err(_) => json!({ "out": "", "err": "timed out" }),
    }
}

/// smoke: print the run's log, remove its temp data folder, exit with its result
pub fn smoke_done(app: &AppHandle, ok: bool, log: &str) {
    println!("{log}");
    exit(app, if ok { 0 } else { 1 });
}

/// another Sori (the other build) has the data folder: say so and leave once it is read, as a second start of this
/// build would. No window is made meanwhile
pub fn already_open(app: &AppHandle) {
    use tauri_plugin_dialog::{DialogExt, MessageDialogKind};
    app.dialog()
        .message("Sori가 이미 켜져 있어요.\n\n다른 버전의 Sori 창이 열려 있어요. 그 창을 닫은 뒤 다시 열어 주세요.")
        .title("Sori")
        .kind(MessageDialogKind::Info)
        .show(|_| std::process::exit(0));
}

pub fn exit(app: &AppHandle, code: i32) {
    let sh = app.state::<Shell>();
    // a copy of the path: the thread below outlives this borrow of the app's state
    let dir = sh.smoke.then(|| sh.data.clone());
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.destroy();
    }
    std::thread::spawn(move || {
        // the WebView2 processes let go of the data folder a moment after the window is gone
        for _ in 0..20 {
            if dir
                .as_ref()
                .is_none_or(|d| std::fs::remove_dir_all(d).is_ok() || !d.exists())
            {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(150));
        }
        std::process::exit(code);
    });
}
