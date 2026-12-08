//! The startup splash. Creating the window and the graphics device takes a
//! while, and egui can't draw until both exist, so on Windows a small native
//! window, with its own thread and message loop, covers that time. Meanwhile
//! the main window is kept invisible ("cloaked"): it is drawn and maximized
//! out of sight, and appears already finished. Elsewhere these functions do
//! nothing.

/// Shows the splash with the program's `title` and a `message` under it.
pub fn show(title: &str, message: &str) {
    #[cfg(windows)]
    win32::show(title, message);
    #[cfg(not(windows))]
    let _ = (title, message);
}

/// Hides the application's window, just created, until [`close`].
pub fn cover(creation: &eframe::CreationContext<'_>) {
    #[cfg(windows)]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        if let Ok(RawWindowHandle::Win32(window)) = creation.window_handle().map(|h| h.as_raw()) {
            win32::cover(window.hwnd.get() as usize);
        }
    }
    #[cfg(not(windows))]
    let _ = creation;
}

/// Reveals the covered window and closes the splash. Safe to call when there
/// is neither.
pub fn close() {
    #[cfg(windows)]
    {
        win32::reveal();
        win32::close();
    }
}

#[cfg(windows)]
mod win32 {
    use std::cell::Cell;
    use std::ptr::{null, null_mut};
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::mpsc;
    use std::time::Duration;

    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_CLOAK};
    use windows_sys::Win32::Graphics::Gdi::*;
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::HiDpi::{
        GetDpiForSystem, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    use crate::startup_log;

    /// The window's handle while the splash is up, 0 otherwise.
    static SPLASH: AtomicUsize = AtomicUsize::new(0);
    /// The application's window, once `cover` has seen it.
    static MAIN: AtomicUsize = AtomicUsize::new(0);
    static COVERED: AtomicBool = AtomicBool::new(false);

    /// The watchdog looks at the application's window this often...
    const WATCH_EVERY: Duration = Duration::from_millis(500);
    /// ...for two minutes, and uncovers it after 20 seconds whatever happens:
    /// it must never stay invisible.
    const WATCHES: u32 = 240;
    const REVEAL_AT_WATCH: u32 = 40;

    /// Size at 100% scaling; the icon keeps its own pixels, to stay sharp.
    const WIDTH: i32 = 360;
    const HEIGHT: i32 = 250;
    const ICON_SIDE: i32 = 128;
    const TICK_MILLIS: u32 = 30;
    /// The splash gives up after a minute, so it can never stay on top forever.
    const MAX_TICKS: u32 = 60_000 / TICK_MILLIS;

    thread_local! {
        static TICKS: Cell<u32> = const { Cell::new(0) };
        static ART: Cell<Option<&'static Art>> = const { Cell::new(None) };
    }

    /// What the window paints, fixed for its whole life.
    struct Art {
        title: Vec<u16>,
        message: Vec<u16>,
        icon: HICON,
        scale: f32,
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain([0]).collect()
    }

    const fn rgb(r: u8, g: u8, b: u8) -> u32 {
        r as u32 | (g as u32) << 8 | (b as u32) << 16
    }

    fn set_cloak(window: usize, cloaked: bool) {
        let value = i32::from(cloaked);
        // SAFETY: the attribute is a BOOL, passed with its size.
        unsafe {
            DwmSetWindowAttribute(window as HWND, DWMWA_CLOAK as u32, (&raw const value).cast(), 4);
        }
    }

    pub fn cover(window: usize) {
        MAIN.store(window, Ordering::SeqCst);
        COVERED.store(true, Ordering::SeqCst);
        set_cloak(window, true);
        std::thread::spawn(move || watch(window));
    }

    pub fn reveal() {
        if COVERED.swap(false, Ordering::SeqCst) {
            set_cloak(MAIN.load(Ordering::SeqCst), false);
            startup_log::note("window revealed");
        }
    }

    /// Logs when Windows considers the window "not responding" (what puts that
    /// text in its title).
    fn watch(window: usize) {
        let mut hung = false;
        for watch in 1..=WATCHES {
            std::thread::sleep(WATCH_EVERY);
            // SAFETY: a query; a window that is gone is simply not hung.
            let now = unsafe { IsHungAppWindow(window as HWND) } != 0;
            if now != hung {
                hung = now;
                startup_log::note(if now { "window NOT RESPONDING" } else { "window responding again" });
            }
            if watch == REVEAL_AT_WATCH {
                reveal();
            }
        }
    }

    pub fn show(title: &str, message: &str) {
        let (title, message) = (wide(title), wide(message));
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            // SAFETY: plain Win32 calls; every pointer passed outlives its call,
            // and the window is only touched from this thread.
            let window = unsafe { create_window(title, message) };
            let _ = sender.send(window as usize);
            if !window.is_null() {
                unsafe { run_message_loop() };
            }
        });
        // Wait for the window, so that a later `close` finds it.
        SPLASH.store(receiver.recv().unwrap_or(0), Ordering::SeqCst);
    }

    pub fn close() {
        let window = SPLASH.swap(0, Ordering::SeqCst);
        if window != 0 {
            // Posted, not waited for: the splash's thread closes it at once.
            // SAFETY: posting to a window that is already gone just fails.
            unsafe { PostMessageW(window as HWND, WM_CLOSE, 0, 0) };
        }
    }

    unsafe fn create_window(title: Vec<u16>, message: Vec<u16>) -> HWND {
        unsafe {
            // Before the first window of the process: the same awareness winit
            // asks for later, which would otherwise be too late.
            SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let scale = GetDpiForSystem() as f32 / 96.0;
            let (width, height) = ((WIDTH as f32 * scale) as i32, (HEIGHT as f32 * scale) as i32);

            let instance = GetModuleHandleW(null());
            let class = wide("bm-gui-splash");
            let definition = WNDCLASSW {
                style: 0,
                lpfnWndProc: Some(window_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: instance,
                hIcon: null_mut(),
                hCursor: LoadCursorW(null_mut(), IDC_WAIT),
                hbrBackground: null_mut(),
                lpszMenuName: null(),
                lpszClassName: class.as_ptr(),
            };
            RegisterClassW(&definition);

            // The same pixels as the window's icon, in the BGRA order GDI wants.
            let mut pixels = crate::app_icon().rgba;
            pixels.chunks_exact_mut(4).for_each(|p| p.swap(0, 2));
            let mask = vec![0u8; (ICON_SIDE * ICON_SIDE / 8) as usize];
            let icon = CreateIcon(instance, ICON_SIDE, ICON_SIDE, 1, 32, mask.as_ptr(), pixels.as_ptr());
            // One splash per run: leaked on purpose, the window uses it to the end.
            ART.set(Some(Box::leak(Box::new(Art { title, message, icon, scale }))));

            // No taskbar button, and it never takes the focus, so the main
            // window still gets it when it appears.
            let window = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class.as_ptr(),
                class.as_ptr(),
                WS_POPUP,
                (GetSystemMetrics(SM_CXSCREEN) - width) / 2,
                (GetSystemMetrics(SM_CYSCREEN) - height) / 2,
                width,
                height,
                null_mut(),
                null_mut(),
                instance,
                null(),
            );
            if !window.is_null() {
                ShowWindow(window, SW_SHOWNOACTIVATE);
                UpdateWindow(window);
                SetTimer(window, 1, TICK_MILLIS, None);
            }
            window
        }
    }

    unsafe fn run_message_loop() {
        unsafe {
            let mut message: MSG = std::mem::zeroed();
            while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    }

    unsafe extern "system" fn window_proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        unsafe {
            match message {
                // Everything is painted in WM_PAINT; erasing first would flicker.
                WM_ERASEBKGND => 1,
                WM_PAINT => {
                    paint(window);
                    0
                }
                WM_TIMER => {
                    TICKS.set(TICKS.get() + 1);
                    if TICKS.get() >= MAX_TICKS {
                        DestroyWindow(window);
                    } else {
                        InvalidateRect(window, null(), 0);
                    }
                    0
                }
                WM_DESTROY => {
                    PostQuitMessage(0);
                    0
                }
                _ => DefWindowProcW(window, message, wparam, lparam),
            }
        }
    }

    unsafe fn fill(dc: HDC, rect: RECT, color: u32) {
        unsafe {
            let brush = CreateSolidBrush(color);
            FillRect(dc, &rect, brush);
            DeleteObject(brush);
        }
    }

    unsafe fn text(dc: HDC, line: &[u16], mut rect: RECT, height: i32, weight: u32, color: u32) {
        unsafe {
            let face = wide("Segoe UI");
            let font = CreateFontW(
                -height, 0, 0, 0, weight as i32, 0, 0, 0,
                DEFAULT_CHARSET as u32, OUT_DEFAULT_PRECIS as u32, CLIP_DEFAULT_PRECIS as u32,
                CLEARTYPE_QUALITY as u32, 0, face.as_ptr(),
            );
            let previous = SelectObject(dc, font);
            SetTextColor(dc, color);
            DrawTextW(dc, line.as_ptr(), -1, &mut rect, DT_CENTER | DT_SINGLELINE | DT_VCENTER);
            SelectObject(dc, previous);
            DeleteObject(font);
        }
    }

    /// Icon, title, message and a bar with a block sliding along it, drawn off
    /// screen and copied in one go.
    unsafe fn paint(window: HWND) {
        let Some(art) = ART.get() else { return };
        let px = |points: i32| (points as f32 * art.scale) as i32;
        unsafe {
            let mut state: PAINTSTRUCT = std::mem::zeroed();
            let screen = BeginPaint(window, &mut state);
            let mut area: RECT = std::mem::zeroed();
            GetClientRect(window, &mut area);

            let dc = CreateCompatibleDC(screen);
            let bitmap = CreateCompatibleBitmap(screen, area.right, area.bottom);
            let previous = SelectObject(dc, bitmap);

            fill(dc, area, rgb(30, 30, 32));
            let icon_top = px(20);
            DrawIconEx(
                dc, (area.right - ICON_SIDE) / 2, icon_top, art.icon,
                ICON_SIDE, ICON_SIDE, 0, null_mut(), DI_NORMAL,
            );
            SetBkMode(dc, TRANSPARENT as i32);
            let row = |top: i32, height: i32| RECT { left: 0, top, right: area.right, bottom: top + height };
            let title_top = icon_top + ICON_SIDE + px(10);
            text(dc, &art.title, row(title_top, px(26)), px(19), FW_SEMIBOLD, rgb(235, 235, 235));
            text(dc, &art.message, row(title_top + px(28), px(20)), px(14), FW_NORMAL, rgb(160, 160, 165));

            let bar = RECT { left: px(40), top: area.bottom - px(20), right: area.right - px(40), bottom: area.bottom - px(16) };
            fill(dc, bar, rgb(60, 60, 64));
            let block = px(70);
            let travel = bar.right - bar.left + block;
            let start = bar.left - block + (TICKS.get() as i32 * px(6)) % travel;
            let moving = RECT { left: start.max(bar.left), right: (start + block).min(bar.right), ..bar };
            if moving.right > moving.left {
                fill(dc, moving, rgb(86, 156, 214));
            }

            BitBlt(screen, 0, 0, area.right, area.bottom, dc, 0, 0, SRCCOPY);
            SelectObject(dc, previous);
            DeleteObject(bitmap);
            DeleteDC(dc);
            EndPaint(window, &state);
        }
    }
}
