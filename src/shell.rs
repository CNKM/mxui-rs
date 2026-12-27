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

/// Window geometry in logical (DIP) pixels: (x, y, inner width, inner height).
pub type Geom = (i32, i32, i32, i32);

const WINDOW_TITLE: &str = "MXUI·RS";
const DEFAULT_W: f64 = 1500.0;
const DEFAULT_H: f64 = 940.0;

/// Run the app window until the user closes it. Blocks the calling thread and never returns.
/// `data_dir` is the WebView2 user data folder (`<data>\WEB`); `on_close` is called with the last
/// known window geometry right before the process exits.
pub fn run(url: &str, data_dir: &Path, saved: Option<Geom>, mut on_close: Box<dyn FnMut(Option<Geom>)>) -> ! {
    use tao::{
        dpi::{LogicalPosition, LogicalSize},
        event::{Event, WindowEvent},
        event_loop::{ControlFlow, EventLoop},
        window::WindowBuilder,
    };

    let event_loop = EventLoop::new();
    let mut wb = WindowBuilder::new()
        .with_title(WINDOW_TITLE)
        .with_min_inner_size(LogicalSize::new(900.0, 600.0));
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
        .with_background_color((9, 12, 22, 255))
        .with_devtools(cfg!(debug_assertions))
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

    let mut last: Option<Geom> = saved;
    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                let scale = window.scale_factor();
                if let Ok(p) = window.outer_position() {
                    let lp = p.to_logical::<i32>(scale);
                    let ls = window.inner_size().to_logical::<i32>(scale);
                    if ls.width >= 300 && ls.height >= 200 && lp.x > -20000 && lp.y > -20000 {
                        last = Some((lp.x, lp.y, ls.width, ls.height));
                    }
                }
                on_close(last);
                *control_flow = ControlFlow::Exit;
            }
            Event::WindowEvent {
                event: WindowEvent::Moved(p),
                ..
            } => {
                let lp = p.to_logical::<i32>(window.scale_factor());
                if lp.x > -20000 && lp.y > -20000 {
                    if let Some(g) = last {
                        last = Some((lp.x, lp.y, g.2, g.3));
                    } else {
                        let ls = window.inner_size().to_logical::<i32>(window.scale_factor());
                        last = Some((lp.x, lp.y, ls.width, ls.height));
                    }
                }
            }
            Event::WindowEvent {
                event: WindowEvent::Resized(sz),
                ..
            } => {
                let ls = sz.to_logical::<i32>(window.scale_factor());
                if ls.width >= 300 && ls.height >= 200 {
                    if let Some(g) = last {
                        last = Some((g.0, g.1, ls.width, ls.height));
                    } else if let Ok(p) = window.outer_position() {
                        let lp = p.to_logical::<i32>(window.scale_factor());
                        last = Some((lp.x, lp.y, ls.width, ls.height));
                    }
                }
            }
            _ => {}
        }
        // keep the WebView and its WebContext alive for the whole lifetime of the event loop
        let _ = (&webview, &ctx);
    });
}
