//! Native application window: a `tao` window hosting a `wry` WebView2 view.
//!
//! The WebView2 user data folder is redirected to `<data dir>\WEB` so nothing (no `.WebView2`
//! cache folder) is ever written next to the executable. On systems without the WebView2 runtime
//! the window cannot be created; in that case the UI URL is handed to the default browser instead.

use std::path::Path;

/// Bring the top-level window of process `pid` to the foreground (used for the MAME game window
/// so it shows in front of the app window). Polls briefly for the window to appear.
#[cfg(windows)]
pub fn focus_process_window(pid: u32) {
    use windows::core::BOOL;
    use windows::Win32::Foundation::{HWND, LPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        BringWindowToTop, EnumWindows, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
        SetForegroundWindow, SetWindowPos, ShowWindow, HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOMOVE, SWP_NOSIZE,
        SWP_SHOWWINDOW, SW_RESTORE,
    };

    struct Ctx {
        pid: u32,
        found: isize,
    }
    unsafe extern "system" fn proc(hwnd: HWND, lp: LPARAM) -> BOOL {
        let ctx = &mut *(lp.0 as *mut Ctx);
        let mut wpid = 0u32;
        let _ = GetWindowThreadProcessId(hwnd, Some(&mut wpid));
        if wpid == ctx.pid && IsWindowVisible(hwnd).as_bool() {
            let mut buf = [0u16; 256];
            let n = GetWindowTextW(hwnd, &mut buf);
            if n > 0 {
                ctx.found = hwnd.0 as isize;
                return BOOL(0);
            }
        }
        BOOL(1)
    }

    for _ in 0..40 {
        let mut ctx = Ctx { pid, found: 0 };
        unsafe {
            let _ = EnumWindows(Some(proc), LPARAM(&mut ctx as *mut Ctx as isize));
        }
        if ctx.found != 0 {
            let hwnd = HWND(ctx.found as *mut core::ffi::c_void);
            unsafe {
                if IsIconic(hwnd).as_bool() {
                    let _ = ShowWindow(hwnd, SW_RESTORE);
                }
                let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW);
                let _ = SetWindowPos(hwnd, Some(HWND_NOTOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW);
                let _ = BringWindowToTop(hwnd);
                let _ = SetForegroundWindow(hwnd);
            }
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
}

#[cfg(not(windows))]
pub fn focus_process_window(_pid: u32) {}

/// Bring an already running MXUI·RS window back to the front (single-instance behaviour: a second
/// launch must not open a second window). Returns true when a window was found.
#[cfg(windows)]
pub fn focus_existing_window(title: &str) -> bool {
    use windows::core::BOOL;
    use windows::Win32::Foundation::{HWND, LPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        BringWindowToTop, EnumWindows, GetWindowTextW, IsIconic, IsWindowVisible, SetForegroundWindow, SetWindowPos,
        ShowWindow, HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SW_RESTORE,
    };

    struct Ctx<'a> {
        title: &'a str,
        found: isize,
    }
    unsafe extern "system" fn proc(hwnd: HWND, lp: LPARAM) -> BOOL {
        let ctx = &mut *(lp.0 as *mut Ctx);
        if IsWindowVisible(hwnd).as_bool() {
            let mut buf = [0u16; 256];
            let n = GetWindowTextW(hwnd, &mut buf) as usize;
            if n > 0 {
                let t = String::from_utf16_lossy(&buf[..n]);
                if t == ctx.title {
                    ctx.found = hwnd.0 as isize;
                    return BOOL(0);
                }
            }
        }
        BOOL(1)
    }

    let mut ctx = Ctx { title, found: 0 };
    unsafe {
        let _ = EnumWindows(Some(proc), LPARAM(&mut ctx as *mut Ctx as isize));
    }
    if ctx.found == 0 {
        return false;
    }
    let hwnd = HWND(ctx.found as *mut core::ffi::c_void);
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW);
        let _ = SetWindowPos(hwnd, Some(HWND_NOTOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW);
        let _ = BringWindowToTop(hwnd);
        let _ = SetForegroundWindow(hwnd);
    }
    true
}

#[cfg(not(windows))]
pub fn focus_existing_window(_title: &str) -> bool {
    false
}

/// Last-resort fallback when no WebView2 window can be created: hand the URL to the default browser.
pub fn open_in_default_browser(url: &str) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("cmd")
            .args(["/c", "start", "", url])
            .creation_flags(0x0800_0000)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = std::process::Command::new("xdg-open").arg(url).spawn();
    }
}

/// Show a file in Windows Explorer with the file selected (falls back to opening the parent
/// folder on other systems). The path is passed as a ShellExecuteW parameter string, never
/// through a shell, so no cmd metacharacters are interpreted.
#[cfg(windows)]
pub fn reveal_in_explorer(path: &std::path::Path) -> Result<(), String> {
    use windows::core::PCWSTR;
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let p = path.to_string_lossy();
    if p.contains('"') {
        return Err("invalid path".to_string());
    }
    let verb: Vec<u16> = "open\0".encode_utf16().collect();
    let file: Vec<u16> = "explorer.exe\0".encode_utf16().collect();
    let params = format!("/select,\"{}\"", p);
    let params_w: Vec<u16> = params.encode_utf16().chain(std::iter::once(0)).collect();
    let r = unsafe {
        ShellExecuteW(
            None,
            PCWSTR(verb.as_ptr()),
            PCWSTR(file.as_ptr()),
            PCWSTR(params_w.as_ptr()),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    if r.0 as isize > 32 {
        Ok(())
    } else {
        Err(format!("ShellExecuteW failed: {}", r.0 as isize))
    }
}

#[cfg(not(windows))]
pub fn reveal_in_explorer(path: &std::path::Path) -> Result<(), String> {
    let dir = path.parent().unwrap_or(path);
    let cmd = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    std::process::Command::new(cmd).arg(dir).spawn().map(|_| ()).map_err(|e| e.to_string())
}

/// Window geometry in logical (DIP) pixels: (x, y, inner width, inner height).
pub type Geom = (i32, i32, i32, i32);

const WINDOW_TITLE: &str = "MXUI·RS";
const DEFAULT_W: f64 = 1500.0;
const DEFAULT_H: f64 = 940.0;

/// Commands sent by the page's custom title bar (`window.ipc.postMessage("drag" | "min" | "max" | "close")`).
enum Cmd {
    Drag,
    Min,
    Max,
    Close,
}

/// Visible (non-maximized) client geometry in logical pixels. `outer_position` includes the
/// invisible resize border / shadow of an undecorated window, so the inner position is used to
/// keep the saved position from drifting on every start.
fn visible_geom(window: &tao::window::Window) -> Option<Geom> {
    let scale = window.scale_factor();
    let p = window.inner_position().ok()?.to_logical::<i32>(scale);
    let s = window.inner_size().to_logical::<i32>(scale);
    if s.width >= 300 && s.height >= 200 && p.x > -20000 && p.y > -20000 {
        Some((p.x, p.y, s.width, s.height))
    } else {
        None
    }
}

fn save_and_close(
    window: &tao::window::Window,
    last_normal: Option<Geom>,
    on_close: &mut dyn FnMut(Option<Geom>, bool),
) {
    let maxed = window.is_maximized();
    // while maximized the window covers the whole screen: remember the normal geometry instead
    let geom = if maxed { last_normal } else { visible_geom(window).or(last_normal) };
    on_close(geom, maxed);
}

/// Run the app window until the user closes it. Blocks the calling thread and never returns.
/// The window is undecorated (no system title bar / frame): the page draws its own title bar and
/// window buttons, which send `Cmd` through the WebView2 IPC channel.
/// `data_dir` is the WebView2 user data folder (`<data>\WEB`); `on_close` is called with the last
/// known normal window geometry and the maximized flag right before the process exits.
pub fn run(
    url: &str,
    data_dir: &Path,
    saved: Option<Geom>,
    maximized: bool,
    mut on_close: Box<dyn FnMut(Option<Geom>, bool)>,
) -> ! {
    use tao::{
        dpi::{LogicalPosition, LogicalSize},
        event::{Event, WindowEvent},
        event_loop::{ControlFlow, EventLoopBuilder},
        window::WindowBuilder,
    };

    let event_loop = EventLoopBuilder::<Cmd>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    // No system frame at all (tao's undecorated-shadow mode keeps the DWM frame, which draws a
    // 1px accent-coloured border on the left/right/bottom on Windows 10). The window is made
    // transparent instead and the page clips itself to rounded corners, so the desktop shows
    // through the four corners.
    let mut wb = WindowBuilder::new()
        .with_title(WINDOW_TITLE)
        .with_decorations(false)
        .with_transparent(true)
        .with_resizable(true)
        .with_min_inner_size(LogicalSize::new(900.0, 600.0))
        .with_maximized(maximized);
    #[cfg(windows)]
    {
        use tao::platform::windows::WindowBuilderExtWindows;
        // tao's undecorated-shadow mode is ON by default on Windows: it keeps the DWM frame
        // (which paints a 1px accent-coloured border along the left / right / bottom edge) and
        // insets the client area for the shadow. Turn it off: no frame, no border, and the page
        // clips itself to rounded corners over a transparent window instead.
        wb = wb.with_undecorated_shadow(false);
    }
    match saved {
        Some((x, y, w, h)) if w >= 300 && h >= 200 => {
            wb = wb
                .with_inner_size(LogicalSize::new(w as f64, h as f64))
                .with_position(LogicalPosition::new(x as f64, y as f64));
        }
        _ => {
            wb = wb.with_inner_size(LogicalSize::new(DEFAULT_W, DEFAULT_H));
            if let Some(m) = event_loop.primary_monitor() {
                let s = m.scale_factor();
                let sz = m.size();
                let lw = sz.width as f64 / s;
                let lh = sz.height as f64 / s;
                let pos = LogicalPosition::new(((lw - DEFAULT_W) / 2.0).max(0.0), ((lh - DEFAULT_H) / 2.0).max(0.0));
                wb = wb.with_position(pos);
            }
        }
    }
    let window = match wb.build(&event_loop) {
        Ok(w) => w,
        Err(e) => {
            eprintln!("window error: {e}");
            open_in_default_browser(url);
            std::process::exit(1);
        }
    };
    // WebView2 with its user data folder inside <data>\WEB (no files next to the exe).
    let mut ctx = wry::WebContext::new(Some(data_dir.to_path_buf()));
    let built = wry::WebViewBuilder::new_with_web_context(&mut ctx)
        .with_url(url)
        .with_transparent(true)
        .with_clipboard(true) // allow navigator.clipboard (copy image / copy path)
        .with_devtools(cfg!(debug_assertions))
        .with_initialization_script(format!("window.__WIN_MAX = {};", maximized))
        .with_ipc_handler(move |req: wry::http::Request<String>| {
            let cmd = match req.body().as_str() {
                "drag" => Cmd::Drag,
                "min" => Cmd::Min,
                "max" => Cmd::Max,
                "close" => Cmd::Close,
                _ => return,
            };
            let _ = proxy.send_event(cmd);
        })
        .build(&window);
    let webview = match built {
        Ok(w) => w,
        Err(e) => {
            eprintln!("webview2 unavailable ({e}) — falling back to the default browser");
            open_in_default_browser(url);
            // keep the HTTP server alive while the fallback browser window is in use
            loop {
                std::thread::sleep(std::time::Duration::from_secs(3600));
            }
        }
    };

    #[cfg(windows)]
    let (want_pos, want_size) = (window.inner_position().ok(), window.inner_size());
    // tao keeps WS_CAPTION | WS_THICKFRAME on undecorated windows (it only trims the frame in
    // WM_NCCALCSIZE), and DWM then paints its 1px accent-coloured border along the left, right
    // and bottom edge. Strip the frame styles once the web view exists so the window has no
    // system frame at all; tao's own WM_NCHITTEST still handles edge resizing.
    #[cfg(windows)]
    unsafe {
        use tao::platform::windows::WindowExtWindows;
        use windows::Win32::{
            Foundation::HWND,
            UI::WindowsAndMessaging::{
                GetWindowLongPtrW, SetWindowLongPtrW, SetWindowPos, GWL_EXSTYLE, GWL_STYLE,
                SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, WS_CAPTION,
                WS_EX_WINDOWEDGE, WS_POPUP, WS_THICKFRAME,
            },
        };
        let hwnd = HWND(window.hwnd() as *mut core::ffi::c_void);
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
        // WS_POPUP: without it an overlapped window keeps a hidden frame inset in its client
        // area even after WS_CAPTION / WS_THICKFRAME are gone.
        let stripped = (style & !((WS_CAPTION.0 | WS_THICKFRAME.0) as isize)) | WS_POPUP.0 as isize;
        if stripped != style {
            SetWindowLongPtrW(hwnd, GWL_STYLE, stripped);
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let ex_stripped = ex & !(WS_EX_WINDOWEDGE.0 as isize);
            if ex_stripped != ex {
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex_stripped);
            }
            let _ = SetWindowPos(
                hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED,
            );
            // tao sized the window as a framed one (client = requested size, outer = client +
            // frame insets); without a frame the client is the whole window, so shrink the window
            // back to the requested client size at the position the client had.
            if !window.is_maximized() {
                if let Some(p) = want_pos {
                    // direct SetWindowPos: also makes tao / wry pick up the new client size
                    let _ = SetWindowPos(
                        hwnd,
                        None,
                        p.x,
                        p.y,
                        want_size.width as i32,
                        want_size.height as i32,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
            }
        }
    }

    // The exe carries the app icon (assets/icon.ico, embedded by build.rs), but a frameless tao
    // window has no icon of its own: the taskbar button, Alt-Tab and the thumbnail preview would
    // show a blank icon. Push the embedded icon group (id 1) onto the window.
    #[cfg(windows)]
    unsafe {
        use tao::platform::windows::WindowExtWindows;
        use windows::core::PCWSTR;
        use windows::Win32::{
            Foundation::{HINSTANCE, HWND, LPARAM, WPARAM},
            System::LibraryLoader::GetModuleHandleW,
            UI::WindowsAndMessaging::{
                LoadImageW, SendMessageW, ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_DEFAULTSIZE, WM_SETICON,
            },
        };
        if let Ok(hinst) = GetModuleHandleW(None) {
            let hinst = HINSTANCE(hinst.0);
            let id = PCWSTR(1 as *const u16);
            for (which, cx) in [(ICON_BIG, 64i32), (ICON_SMALL, 32i32)] {
                if let Ok(hicon) = LoadImageW(Some(hinst), id, IMAGE_ICON, cx, cx, LR_DEFAULTSIZE) {
                    SendMessageW(
                        HWND(window.hwnd() as *mut core::ffi::c_void),
                        WM_SETICON,
                        Some(WPARAM(which as usize)),
                        Some(LPARAM(hicon.0 as isize)),
                    );
                }
            }
        }
    }

    let mut last_normal: Option<Geom> = saved;
    let mut was_max = maximized;
    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                save_and_close(&window, last_normal, &mut *on_close);
                *control_flow = ControlFlow::Exit;
            }
            Event::UserEvent(cmd) => match cmd {
                Cmd::Drag => {
                    let _ = window.drag_window();
                }
                Cmd::Min => window.set_minimized(true),
                Cmd::Max => {
                    let m = !window.is_maximized();
                    window.set_maximized(m);
                    if was_max != m {
                        was_max = m;
                        let _ = webview.evaluate_script(&format!("window.__winMax && window.__winMax({});", m));
                    }
                }
                Cmd::Close => {
                    save_and_close(&window, last_normal, &mut *on_close);
                    *control_flow = ControlFlow::Exit;
                }
            },
            Event::WindowEvent {
                event: WindowEvent::Moved(_) | WindowEvent::Resized(_),
                ..
            } => {
                if !window.is_maximized() {
                    if let Some(g) = visible_geom(&window) {
                        last_normal = Some(g);
                    }
                }
                // maximize / restore can also come from the taskbar or a system drag gesture
                let m = window.is_maximized();
                if m != was_max {
                    was_max = m;
                    let _ = webview.evaluate_script(&format!("window.__winMax && window.__winMax({});", m));
                }
            }
            _ => {}
        }
        // keep the WebView and its WebContext alive for the whole lifetime of the event loop
        let _ = (&webview, &ctx);
    });
}
