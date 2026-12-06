//! The window and its WebView2: the app page only (no navigation, no new windows, no browser keys like F5 or
//! Alt+Left, no browser context menu), the mic allowed, a crashed page noted so the window closes without asking.
use crate::shell::{outer, Shell};
use std::sync::atomic::Ordering::Relaxed;
use tauri::webview::NewWindowResponse;
use tauri::window::Color;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::{PermissionRequestedEventHandler, ProcessFailedEventHandler};
use windows_core::Interface;

// wry's own defaults are replaced by any list given, so they are repeated here (one --disable-features: a second
// one would not add to the first). Loop playback and the metronome keep running when the window is covered or
// minimized (Tauri's background_throttling is unsupported on Windows); audio may start without a click (Electron's
// default)
const ARGS: &str =
    "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,CalculateNativeWinOcclusion \
    --autoplay-policy=no-user-gesture-required --disable-background-timer-throttling \
    --disable-renderer-backgrounding --disable-backgrounding-occluded-windows";
const FAKE_MIC: &str = " --use-fake-device-for-media-stream --use-fake-ui-for-media-stream";

pub fn create(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    let sh = app.state::<Shell>();
    // the Electron build's settings, while this side has none (a smoke run's data folder has no Electron storage)
    let seed = match sh.smoke {
        true => String::new(),
        false => crate::oldsettings::seed(&sh.data),
    };
    let script = format!(
        "{seed}window.__SORI_BOOT = {};\n{}",
        sh.boot(),
        include_str!("../host.js")
    );
    let mut args = if sh.smoke {
        format!("{ARGS}{FAKE_MIC}")
    } else {
        ARGS.into()
    };
    if sh.hidden {
        // a fixed scale, so a run does not depend on the screen it starts on
        args += &format!(
            " --force-device-scale-factor={}",
            crate::shell::hidden_scale()
        );
    }
    // the LGPL libraries come from their own files in the install folder (lgpl\, bundle.resources), not from the copy
    // built into the exe, so a user can replace them (LGPL-3.0, THIRD_PARTY_NOTICES.md); the page and its workers ask
    // for build/lgpl/ as before. A file that is not there (a dev build): the built-in copy
    let lgpl = app.path().resource_dir().ok().map(|d| d.join("lgpl"));
    let mut b = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("src/ui/index.html".into()))
        .on_web_resource_request(move |req, res| {
            let (Some(dir), Some(name)) = (&lgpl, req.uri().path().strip_prefix("/build/lgpl/"))
            else {
                return;
            };
            if !matches!(name, "lamejs.js" | "soundtouch.js") {
                return;
            }
            if let Ok(bytes) = std::fs::read(dir.join(name)) {
                res.headers_mut()
                    .insert(tauri::http::header::CONTENT_LENGTH, bytes.len().into());
                *res.body_mut() = bytes.into();
            }
        })
        .title("Sori")
        .background_color(Color(0x0F, 0x17, 0x2A, 255))
        .initialization_script(script)
        .additional_browser_args(&args)
        .browser_accelerator_keys(false)
        .zoom_hotkeys_enabled(false)
        // a file dropped outside the timeline must never replace the app page
        .on_navigation(|u| u.host_str() == Some("tauri.localhost"))
        .on_new_window(|_, _| NewWindowResponse::Deny);
    if sh.smoke {
        b = b.data_directory(sh.data.join("webview")); // settings (localStorage) of a smoke run go with its temp folder
    }
    if sh.hidden {
        // WebView2 has no offscreen mode and a hidden window gets no frames: shown off the screen, behind the
        // others, never focused, not in the taskbar
        b = b
            .position(-32000.0, -32000.0)
            .skip_taskbar(true)
            .focused(false)
            .visible(false) // shown below without activating (no_activate)
            .always_on_bottom(true);
    }
    let desktop = std::env::var("SORI_DESKTOP").ok().filter(|_| !sh.hidden);
    if desktop.is_some() {
        b = b.visible(false).focused(false); // moved, then shown below
    }
    let win = b.build()?;
    // Electron's sizes are the outer window's
    win.set_size(outer(&win, 1400.0, 860.0))?;
    win.set_min_size(Some(outer(&win, 900.0, 560.0)))?;
    let hidden = sh.hidden;
    if hidden {
        no_activate(&win)?;
    }
    if let Some(id) = desktop {
        on_desktop(&win, &id);
    }
    // one more handle on the app (a count): the crash handler below lives as long as the page
    let app = app.clone();
    // unsafe: WebView2 is a COM API, every call to it is unsafe in the windows crate; on the window's thread, as COM
    // requires
    win.with_webview(move |wv| unsafe {
        if let Ok(core) = wv.controller().CoreWebView2() {
            let _ = setup(&core, app, hidden);
        }
    })?;
    Ok(win)
}

/// SORI_DESKTOP=<virtual desktop GUID>: a test run with a real window on another virtual desktop than the one in
/// use, shown there without activating (a window may only move itself between desktops)
fn on_desktop(win: &WebviewWindow, id: &str) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
    use windows::Win32::UI::Shell::{IVirtualDesktopManager, VirtualDesktopManager};
    use windows::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_SHOWNOACTIVATE};
    let Ok(hwnd) = win.hwnd() else { return };
    let hwnd = HWND(hwnd.0 as _);
    // unsafe: COM (the virtual desktop manager) and Win32 window calls have no safe form in the windows crate
    let moved = (|| unsafe {
        let guid = windows_core::GUID::try_from(id.trim_matches(['{', '}']))
            .map_err(|_| windows_core::Error::empty())?;
        let m: IVirtualDesktopManager = CoCreateInstance(&VirtualDesktopManager, None, CLSCTX_ALL)?;
        m.MoveWindowToDesktop(hwnd, &guid)
    })();
    match moved {
        Ok(()) => unsafe {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        },
        Err(e) => eprintln!("SORI_DESKTOP {id}: {e}; the window stays hidden"),
    }
}

/// the hidden smoke window never comes to the front: a window that cannot be activated (not by a click, focus() or
/// the WebView taking focus), not in Alt+Tab, shown at the bottom of the stack without activating
fn no_activate(win: &WebviewWindow) -> tauri::Result<()> {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::*;
    let hwnd = HWND(win.hwnd()?.0 as _);
    // unsafe: raw Win32 window calls (no safe form in the windows crate) on this window's own handle
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        SetWindowLongPtrW(
            hwnd,
            GWL_EXSTYLE,
            ex | (WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW).0 as isize,
        );
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        let flags = SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE;
        let _ = SetWindowPos(hwnd, Some(HWND_BOTTOM), 0, 0, 0, 0, flags);
    }
    Ok(())
}

unsafe fn setup(core: &ICoreWebView2, app: AppHandle, muted: bool) -> windows_core::Result<()> {
    core.Settings()?.SetAreDefaultContextMenusEnabled(false)?;
    let mut token = 0i64;
    let allow = PermissionRequestedEventHandler::create(Box::new(|_, a| {
        if let Some(a) = a {
            let mut kind = COREWEBVIEW2_PERMISSION_KIND::default();
            a.PermissionKind(&mut kind)?;
            if kind == COREWEBVIEW2_PERMISSION_KIND_MICROPHONE {
                a.SetState(COREWEBVIEW2_PERMISSION_STATE_ALLOW)?;
            }
        }
        Ok(())
    }));
    core.add_PermissionRequested(&allow, &mut token)?;
    let failed = ProcessFailedEventHandler::create(Box::new(move |_, a| {
        if let Some(a) = a {
            let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
            a.ProcessFailedKind(&mut kind)?;
            let gone = [
                COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED,
                COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED,
            ];
            if gone.contains(&kind) {
                app.state::<Shell>().crashed.store(true, Relaxed);
            }
        }
        Ok(())
    }));
    core.add_ProcessFailed(&failed, &mut token)?;
    if muted {
        // the AudioContext keeps running, nothing reaches the speakers
        core.cast::<ICoreWebView2_8>()?.SetIsMuted(true)?;
    }
    Ok(())
}
