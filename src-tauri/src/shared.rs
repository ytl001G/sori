//! File reads to the page through WebView2 shared memory. Tauri's IPC body on Windows moved 200 MB at 44-70 MB/s
//! (a custom-protocol stream; release build no faster), a third of Electron's; a shared buffer is one copy on each
//! side. The page (host.js) takes the buffer on 'sharedbufferreceived' by its id, copies it out and releases it.
//! Also the smoke run's screenshots (capture): WebView2's CapturePreview straight to a PNG file.
use crate::disk::{bad, fail, read_bytes, Res};
use std::cell::RefCell;
use std::collections::HashMap;
use std::io::Write;
use tauri::webview::PlatformWebview;
use tauri::WebviewWindow;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use windows_core::{Interface, HSTRING};

/// read the file (or n bytes from `at`) and post it to the page as buffer `id`; false = nothing posted (no bytes)
#[tauri::command]
pub async fn disk_read_shared(
    win: WebviewWindow,
    path: String,
    at: Option<u64>,
    n: Option<usize>,
    id: u32,
) -> Res<bool> {
    let range = at.zip(n);
    let bytes = tauri::async_runtime::spawn_blocking(move || read_bytes(&path, range))
        .await
        .map_err(|e| bad(&e.to_string()))??;
    if bytes.is_empty() {
        return Ok(false);
    }
    let (tx, rx) = tokio::sync::oneshot::channel();
    // WebView2 calls belong on the window's thread. unsafe: COM calls and the copy into memory WebView2 made
    win.with_webview(move |wv| {
        let _ = tx.send(unsafe { post(&wv, &bytes, id) });
    })
    .map_err(|e| bad(&e.to_string()))?;
    match rx.await {
        Ok(Ok(())) => Ok(true),
        Ok(Err(e)) => Err(bad(&format!("shared buffer: {e}"))),
        Err(_) => Err(bad("shared buffer: the window is gone")),
    }
}

unsafe fn post(wv: &PlatformWebview, b: &[u8], id: u32) -> windows_core::Result<()> {
    let env: ICoreWebView2Environment12 = wv.environment().cast()?;
    let buf = env.CreateSharedBuffer(b.len() as u64)?;
    let mut p = std::ptr::null_mut();
    buf.Buffer(&mut p)?;
    // the buffer was made b.len() bytes long just above, and nothing else holds it yet
    std::ptr::copy_nonoverlapping(b.as_ptr(), p, b.len());
    let core: ICoreWebView2_17 = wv.controller().CoreWebView2()?.cast()?;
    let data = HSTRING::from(format!("{{\"id\":{id}}}"));
    core.PostSharedBufferToScript(&buf, COREWEBVIEW2_SHARED_BUFFER_ACCESS_READ_ONLY, &data)?;
    buf.Close() // the page's mapping keeps the memory until it releases it
}

// ---- writes: the page fills a buffer made here (the IPC body moved page -> Rust at only 35-64 MB/s) ----
thread_local! {
    // buffers the page is filling, by id; made, read and closed on the window's thread
    static OPEN: RefCell<HashMap<u32, ICoreWebView2SharedBuffer>> = RefCell::new(HashMap::new());
}

/// on the window's thread, its result awaited
async fn on_ui<T: Send + 'static>(
    win: &WebviewWindow,
    f: impl FnOnce(&PlatformWebview) -> windows_core::Result<T> + Send + 'static,
) -> Res<T> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    win.with_webview(move |wv| {
        let _ = tx.send(f(&wv));
    })
    .map_err(|e| bad(&e.to_string()))?;
    match rx.await {
        Ok(r) => r.map_err(|e| bad(&format!("shared buffer: {e}"))),
        Err(_) => Err(bad("shared buffer: the window is gone")),
    }
}

/// a buffer of `size` bytes for the page to fill, posted as `{ id, write: true }`
#[tauri::command]
pub async fn disk_write_open(win: WebviewWindow, size: u64, id: u32) -> Res<()> {
    // unsafe: WebView2 is a COM API, every call to it is unsafe in the windows crate
    on_ui(&win, move |wv| unsafe {
        let env: ICoreWebView2Environment12 = wv.environment().cast()?;
        let buf = env.CreateSharedBuffer(size)?;
        let core: ICoreWebView2_17 = wv.controller().CoreWebView2()?.cast()?;
        let data = HSTRING::from(format!("{{\"id\":{id},\"write\":true}}"));
        core.PostSharedBufferToScript(&buf, COREWEBVIEW2_SHARED_BUFFER_ACCESS_READ_WRITE, &data)?;
        OPEN.with(|o| o.borrow_mut().insert(id, buf));
        Ok(())
    })
    .await
}

/// the filled buffer `id` (None: no bytes) to `path`, straight from the shared memory; atomic = temp file + rename
#[tauri::command]
pub async fn disk_write_shared(
    win: WebviewWindow,
    id: Option<u32>,
    path: String,
    atomic: bool,
) -> Res<()> {
    // the memory stays mapped while the buffer sits in OPEN: its address goes to the writing thread as a number
    let at = match id {
        None => (0usize, 0usize),
        Some(id) => {
            // unsafe: COM calls on the buffer
            on_ui(&win, move |_| unsafe {
                OPEN.with(|o| {
                    let open = o.borrow();
                    let buf = open.get(&id).ok_or_else(windows_core::Error::empty)?;
                    let mut p = std::ptr::null_mut();
                    buf.Buffer(&mut p)?;
                    let mut n = 0u64;
                    buf.Size(&mut n)?;
                    Ok((p as usize, n as usize))
                })
            })
            .await?
        }
    };
    let wrote = tauri::async_runtime::spawn_blocking(move || {
        let data: &[u8] = if at.1 == 0 {
            &[]
        } else {
            // unsafe: the bytes are WebView2's shared memory, which Rust cannot check. It stays mapped and
            // unchanged while this thread runs: the buffer is closed only after the await below, and the page
            // finished filling it before it asked for this write
            unsafe { std::slice::from_raw_parts(at.0 as *const u8, at.1) }
        };
        let p = std::path::Path::new(&path);
        let r = if atomic {
            sori_core::safewrite::write_atomic(p, data)
        } else {
            std::fs::File::create(p).and_then(|mut f| f.write_all(data))
        };
        r.map_err(fail("open", &path))
    })
    .await;
    if let Some(id) = id {
        // unsafe: a COM call (Close)
        let _ = on_ui(&win, move |_| unsafe {
            OPEN.with(|o| o.borrow_mut().remove(&id))
                .map_or(Ok(()), |b| b.Close())
        })
        .await;
    }
    wrote.map_err(|e| bad(&e.to_string()))?
}

/// the page as it is drawn, saved as a PNG at `file` (smoke screenshots, SORI_SHOTS; main.js's capturePage)
pub async fn capture(win: &WebviewWindow, file: String) -> Result<(), String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    // unsafe: COM calls (a file stream, WebView2's CapturePreview)
    win.with_webview(move |wv| {
        if let Err(e) = unsafe { start_capture(&wv, &file, tx) } {
            eprintln!("capture {file}: {e}");
        }
    })
    .map_err(|e| e.to_string())?;
    rx.await
        .map_err(|_| "capture: the window is gone or the capture did not start".to_string())?
}

unsafe fn start_capture(
    wv: &PlatformWebview,
    file: &str,
    tx: tokio::sync::oneshot::Sender<Result<(), String>>,
) -> windows_core::Result<()> {
    use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL;
    use windows::Win32::UI::Shell::SHCreateStreamOnFileEx;
    const STGM_CREATE_WRITE: u32 = 0x1000 | 0x1;
    let stream = SHCreateStreamOnFileEx(
        &HSTRING::from(file),
        STGM_CREATE_WRITE,
        FILE_ATTRIBUTE_NORMAL.0,
        true,
        None,
    )?;
    let core = wv.controller().CoreWebView2()?;
    // one more COM reference (a count, no copy): the file closes when the last one goes, after the PNG is written
    let keep = stream.clone();
    let done = webview2_com::CapturePreviewCompletedHandler::create(Box::new(move |r| {
        drop(keep);
        let _ = tx.send(r.map_err(|e| e.to_string()));
        Ok(())
    }));
    core.CapturePreview(
        COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,
        &stream,
        &done,
    )
}
