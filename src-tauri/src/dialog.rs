//! open-dialog / save-dialog with Electron's options and answers: { title, properties, filters, defaultPath } ->
//! { canceled, filePaths } / { canceled, filePath }. 'createDirectory' is macOS-only in Electron: Windows always can.
use serde_json::{json, Value};
use std::path::Path;
use tauri::WebviewWindow;
use tauri_plugin_dialog::{DialogExt, FileDialogBuilder, FilePath};
use tokio::sync::oneshot;

fn builder(win: &WebviewWindow, o: &Value) -> FileDialogBuilder<tauri::Wry> {
    let mut d = win.dialog().file().set_parent(win);
    if let Some(t) = o["title"].as_str() {
        d = d.set_title(t);
    }
    for f in o["filters"].as_array().into_iter().flatten() {
        let ext: Vec<&str> = f["extensions"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        d = d.add_filter(f["name"].as_str().unwrap_or(""), &ext);
    }
    if let Some(p) = o["defaultPath"].as_str().filter(|p| !p.is_empty()) {
        let p = Path::new(p);
        if p.is_dir() {
            d = d.set_directory(p);
        } else {
            if let Some(dir) = p.parent().filter(|d| d.is_dir()) {
                d = d.set_directory(dir);
            }
            if let Some(name) = p.file_name() {
                d = d.set_file_name(name.to_string_lossy());
            }
        }
    }
    d
}

fn paths(v: Option<Vec<FilePath>>) -> Vec<String> {
    let all = v
        .unwrap_or_default()
        .into_iter()
        .filter_map(|p| p.into_path().ok());
    all.map(|p| p.to_string_lossy().into_owned()).collect()
}

pub async fn open(win: &WebviewWindow, o: &Value) -> Value {
    let has = |p: &str| {
        o["properties"]
            .as_array()
            .is_some_and(|a| a.iter().any(|x| x == p))
    };
    let (tx, rx) = oneshot::channel();
    let d = builder(win, o);
    let one = |tx: oneshot::Sender<_>| move |p: Option<FilePath>| drop(tx.send(p.map(|p| vec![p])));
    match (has("openDirectory"), has("multiSelections")) {
        (true, true) => d.pick_folders(move |p| drop(tx.send(p))),
        (true, false) => d.pick_folder(one(tx)),
        (false, true) => d.pick_files(move |p| drop(tx.send(p))),
        (false, false) => d.pick_file(one(tx)),
    }
    let got = paths(rx.await.ok().flatten());
    json!({ "canceled": got.is_empty(), "filePaths": got })
}

pub async fn save(win: &WebviewWindow, o: &Value) -> Value {
    let (tx, rx) = oneshot::channel();
    builder(win, o).save_file(move |p| drop(tx.send(p)));
    let got = paths(rx.await.ok().flatten().map(|p| vec![p]));
    match got.into_iter().next() {
        Some(p) => json!({ "canceled": false, "filePath": p }),
        None => json!({ "canceled": true, "filePath": "" }),
    }
}
