//! File reads to the page through WebView2 shared memory. Tauri's IPC body on Windows moved 200 MB at 44-70 MB/s
//! (a custom-protocol stream; release build no faster), a third of Electron's; a shared buffer is one copy on each
//! side. The page (host.js) takes the buffer on 'sharedbufferreceived' by its id, copies it out and releases it.
//! Also the smoke run's screenshots (capture): WebView2's CapturePreview straight to a PNG file.
use crate::disk::{bad, read_bytes, Res};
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
    // WebView2 calls belong on the window's thread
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
    std::ptr::copy_nonoverlapping(b.as_ptr(), p, b.len());
    let core: ICoreWebView2_17 = wv.controller().CoreWebView2()?.cast()?;
    let data = HSTRING::from(format!("{{\"id\":{id}}}"));
    core.PostSharedBufferToScript(&buf, COREWEBVIEW2_SHARED_BUFFER_ACCESS_READ_ONLY, &data)?;
    buf.Close() // the page's mapping keeps the memory until it releases it
}

/// the page as it is drawn, saved as a PNG at `file` (smoke screenshots, SORI_SHOTS; main.js's capturePage)
pub async fn capture(win: &WebviewWindow, file: String) -> Result<(), String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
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
    let keep = stream.clone(); // the file closes when the last reference goes, after the PNG is written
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
