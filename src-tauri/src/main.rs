//! Sori's Tauri shell: the same page (build/web, staged by bundle.js) and the same window.soriHost contract as the
//! Electron shell (main.js + preload.js; docs/architecture.md "Host contract"). host.js builds soriHost on top of
//! the commands here. `--smoke` runs the page's self-test with a temp data folder and its own live pipe.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod dialog;
mod disk;
mod live;
mod oldsettings;
mod shared;
mod shell;
mod webview;

use serde_json::{json, Value};
use shell::Shell;
use std::sync::atomic::Ordering::Relaxed;
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};

// the page and Rust share one error shape: { message, code }
fn msg(m: impl Into<String>) -> Value {
    json!({ "message": m.into(), "code": null })
}

#[tauri::command]
async fn host_invoke(
    win: WebviewWindow,
    sh: State<'_, Shell>,
    ch: String,
    args: Vec<Value>,
) -> Result<Value, Value> {
    let a0 = args.first().unwrap_or(&Value::Null);
    Ok(match ch.as_str() {
        "open-dialog" => dialog::open(&win, a0).await,
        "save-dialog" => dialog::save(&win, a0).await,
        "user-data" => json!(sh.data.to_string_lossy()),
        "start-file" => json!(sh.take_start_file()),
        "zoom" => {
            win.set_zoom(a0.as_f64().unwrap_or(1.0))
                .map_err(|e| msg(e.to_string()))?;
            Value::Null
        }
        "win" | "resize" | "cli-run" | "close-request" | "second-start" if sh.smoke => {
            shell::smoke_invoke(&win, &ch, &args).await?
        }
        "capture" if sh.smoke => {
            shared::capture(&win, a0.as_str().unwrap_or("").into())
                .await
                .map_err(msg)?;
            Value::Null
        }
        _ => return Err(msg(format!("No handler registered for '{ch}'"))),
    })
}

#[tauri::command]
fn host_send(
    app: AppHandle,
    win: WebviewWindow,
    sh: State<'_, Shell>,
    ch: String,
    mut args: Vec<Value>,
) {
    let flag = |i: usize| args.get(i).and_then(Value::as_bool).unwrap_or(false);
    let text = |i: usize| args.get(i).and_then(Value::as_str).unwrap_or("");
    match ch.as_str() {
        "set-dirty" => sh.dirty.store(flag(0), Relaxed),
        "recovery" => sh.recovering.store(flag(0), Relaxed),
        "close-now" => {
            sh.closing.store(true, Relaxed);
            let _ = win.close();
        }
        "live-reply" => {
            let id = args.first().and_then(Value::as_u64).unwrap_or(0);
            let res = args.get_mut(1).map(Value::take).unwrap_or(Value::Null);
            app.state::<live::Live>().reply(id, res);
        }
        "toggle-devtools" if win.is_devtools_open() => win.close_devtools(),
        "toggle-devtools" => win.open_devtools(),
        "smoke-done" => shell::smoke_done(&app, flag(0), text(1)),
        "log" if sh.smoke => println!("[renderer] {}", text(0)),
        _ => {}
    }
}

fn main() {
    let sh = Shell::new();
    let smoke = sh.smoke;
    let mut b = tauri::Builder::default();
    if !smoke {
        // one window per user: two would overwrite each other's autosave. A second start only hands its .vproj over
        b = b.plugin(tauri_plugin_single_instance::init(|app, argv, cwd| {
            app.state::<Shell>().second_instance(app, &argv, &cwd);
        }));
    }
    let built = b
        .plugin(tauri_plugin_dialog::init())
        .manage(sh)
        .manage(live::Live::default())
        .invoke_handler(tauri::generate_handler![
            host_invoke,
            host_send,
            shared::disk_read_shared,
            disk::disk_op,
            shared::disk_write_open,
            shared::disk_write_shared,
        ])
        .setup(move |app| {
            // after the single-instance plugin: a second start of this build has left already
            if !smoke && live::other_app() {
                shell::already_open(app.handle());
                return Ok(());
            }
            let win = webview::create(app.handle())?;
            shell::guard_close(&win);
            // one more handle on the app (a count): the pipe server runs as long as the app
            live::serve(app.handle().clone());
            if smoke {
                // the whole run takes 2-3 min on a slow machine; this only catches a step that hangs. One more
                // handle on the app (a count) for the timer thread
                let app = app.handle().clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_secs(300));
                    println!("smoke timeout");
                    shell::exit(&app, 1);
                });
            }
            Ok(())
        })
        .build(tauri::generate_context!());
    // no window could be made (WebView2 missing or broken): the reason on stderr, a failed exit
    let app = match built {
        Ok(app) => app,
        Err(e) => {
            eprintln!("Sori could not start: {e}");
            std::process::exit(1);
        }
    };
    app.run(move |_, e| {
        // smoke leaves through shell::exit, which removes its data folder once the window is gone
        if let (
            true,
            tauri::RunEvent::ExitRequested {
                api, code: None, ..
            },
        ) = (smoke, e)
        {
            api.prevent_exit();
        }
    });
}

/// an event to the page: host.js calls the listener with the args spread, so they always go as an array (a bare
/// value or () would reach it as a string spread into letters, or null)
pub(crate) fn emit(app: &AppHandle, ch: &str, args: Vec<Value>) {
    let _ = app.emit(&format!("sori:{ch}"), args);
}
