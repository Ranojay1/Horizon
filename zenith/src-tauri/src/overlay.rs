use tauri::{
    menu::{Menu, MenuItem},
    tray::TrayIconBuilder,
    AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, WebviewWindow,
};

#[cfg(windows)]
use windows::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST},
    UI::Shell::{SHQueryUserNotificationState, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN},
    UI::WindowsAndMessaging::{
        GetClassNameW, GetCursorPos, GetForegroundWindow, GetWindowLongW, GetWindowRect,
        GetWindowTextW, IsZoomed, SetWindowLongW, SetWindowPos, GWL_EXSTYLE, GWL_STYLE,
        HWND_TOPMOST, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
        WS_CAPTION, WS_EX_APPWINDOW, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
    },
};

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The native window is a fixed, transparent canvas big enough for the expanded card,
/// jelly overshoot, and full unclipped drop shadow. The web UI animates inside it, so the window never resizes (no flicker).
pub const WINDOW_WIDTH: f64 = 700.0;
pub const WINDOW_HEIGHT: f64 = 590.0;

static EXPANDED: AtomicBool = AtomicBool::new(false);
static INCOMING_CALL: AtomicBool = AtomicBool::new(false);
static NOTIFICATION_BANNER: AtomicBool = AtomicBool::new(false);
static CALL_PANEL: AtomicBool = AtomicBool::new(false);
static MUSIC_PANEL: AtomicBool = AtomicBool::new(false);
static AUTO_HIDE_FULLSCREEN: AtomicBool = AtomicBool::new(true);
static MANUAL_HIDDEN: AtomicBool = AtomicBool::new(false);
static FILE_DRAG_ACTIVE: AtomicBool = AtomicBool::new(false);
static OUTBOUND_DRAG_ACTIVE: AtomicBool = AtomicBool::new(false);
static FORCE_REVEAL_UNTIL_MS: AtomicU64 = AtomicU64::new(0);
static PILL_BOUNDS: Mutex<(f64, f64)> = Mutex::new((272.0, 38.0));

pub fn set_file_drag_active(active: bool) {
    FILE_DRAG_ACTIVE.store(active, Ordering::Relaxed);
}

pub fn set_outbound_drag_active(active: bool) {
    OUTBOUND_DRAG_ACTIVE.store(active, Ordering::Relaxed);
}

pub fn is_outbound_drag_active() -> bool {
    OUTBOUND_DRAG_ACTIVE.load(Ordering::Relaxed)
}

fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn trigger_startup_reveal(ms: u64) {
    FORCE_REVEAL_UNTIL_MS.store(now_epoch_ms().saturating_add(ms), Ordering::Relaxed);
}

/// Centers the overlay window horizontally and flush with the top edge (y = 0) of the primary monitor.
pub fn position_top_center(window: &WebviewWindow, width: f64, height: f64) {
    let scale = window.scale_factor().unwrap_or(1.0);
    let _ = window.set_size(LogicalSize::new(width, height));

    if let Ok(Some(monitor)) = window.primary_monitor() {
        let mon_size = monitor.size();
        let mon_pos = monitor.position();
        let phys_w = (width * scale).round() as i32;

        let x = mon_pos.x + (mon_size.width as i32 - phys_w) / 2;
        let y = mon_pos.y;

        let _ = window.set_position(PhysicalPosition::new(x, y));
    }
}

/// Applies WS_EX_TOOLWINDOW so the overlay never appears in Alt+Tab.
#[cfg(windows)]
pub fn apply_tool_window_style(window: &WebviewWindow) {
    if let Ok(hwnd) = window.hwnd() {
        unsafe {
            let hwnd = HWND(hwnd.0);
            let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE);
            let new_style = (ex_style | WS_EX_TOOLWINDOW.0 as i32) & !(WS_EX_APPWINDOW.0 as i32);
            SetWindowLongW(hwnd, GWL_EXSTYLE, new_style);
        }
    }
}

#[cfg(not(windows))]
pub fn apply_tool_window_style(_window: &WebviewWindow) {}

/// Directly synchronizes Win32 `WS_EX_LAYERED | WS_EX_TRANSPARENT` click-through state against the
/// actual OS `GWL_EXSTYLE` (preserving `WS_EX_TOOLWINDOW`), eliminating `tao` async/cache desync.
#[cfg(windows)]
pub fn enforce_click_through(window: &WebviewWindow, ignore: bool) {
    if let Ok(hwnd_raw) = window.hwnd() {
        let hwnd = HWND(hwnd_raw.0);
        unsafe {
            let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
            let desired = if ignore {
                (ex | WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0 | WS_EX_TOOLWINDOW.0)
                    & !(WS_EX_APPWINDOW.0)
            } else {
                ((ex & !(WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0)) | WS_EX_TOOLWINDOW.0)
                    & !(WS_EX_APPWINDOW.0)
            };
            if desired != ex {
                SetWindowLongW(hwnd, GWL_EXSTYLE, desired as i32);
                let _ = SetWindowPos(
                    hwnd,
                    HWND::default(),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOZORDER | SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
            }
        }
    }
}

#[cfg(not(windows))]
pub fn enforce_click_through(window: &WebviewWindow, ignore: bool) {
    let _ = window.set_ignore_cursor_events(ignore);
}

#[cfg(windows)]
fn cursor_and_window_rect(window: &WebviewWindow) -> Option<(f64, f64, f64, f64, f64, f64)> {
    let hwnd_raw = window.hwnd().ok()?;
    let hwnd = HWND(hwnd_raw.0);
    unsafe {
        let mut pt = POINT::default();
        if GetCursorPos(&mut pt).is_err() {
            return None;
        }
        let mut rect = RECT::default();
        if GetWindowRect(hwnd, &mut rect).is_err() {
            return None;
        }
        let w = (rect.right - rect.left) as f64;
        let h = (rect.bottom - rect.top) as f64;
        if w <= 0.0 || h <= 0.0 {
            return None;
        }
        Some((
            pt.x as f64,
            pt.y as f64,
            rect.left as f64,
            rect.top as f64,
            w,
            h,
        ))
    }
}

#[cfg(not(windows))]
fn cursor_and_window_rect(window: &WebviewWindow) -> Option<(f64, f64, f64, f64, f64, f64)> {
    let cursor = window.cursor_position().ok()?;
    let pos = window.outer_position().ok()?;
    let size = window.outer_size().ok()?;
    Some((
        cursor.x,
        cursor.y,
        pos.x as f64,
        pos.y as f64,
        size.width as f64,
        size.height as f64,
    ))
}

/// Tells Edge WebView2 to aggressively trim V8 heap, image caches, and idle compositor memory.
#[cfg(windows)]
pub fn apply_low_memory_mode(window: &WebviewWindow) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        ICoreWebView2_19, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW,
    };
    use windows_core_wv2::Interface;

    let _ = window.with_webview(|wv| unsafe {
        if let Ok(core) = wv.controller().CoreWebView2() {
            if let Ok(wv19) = core.cast::<ICoreWebView2_19>() {
                let _ = wv19.SetMemoryUsageTargetLevel(COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW);
            }
        }
    });
}

#[cfg(not(windows))]
pub fn apply_low_memory_mode(_window: &WebviewWindow) {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HideMode {
    None,
    Maximized,
    Fullscreen,
}

/// Detects whether another application on the SAME monitor as freeNusa is currently maximized
/// (e.g. Brave, Chrome, VS Code, Explorer) or running in true fullscreen (games / video).
#[cfg(windows)]
fn detect_hide_mode(own_window: &WebviewWindow) -> HideMode {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() {
            return HideMode::None;
        }

        let Ok(own_hwnd_raw) = own_window.hwnd() else {
            return HideMode::None;
        };
        let own_hwnd = HWND(own_hwnd_raw.0);
        if fg.0 == own_hwnd.0 {
            return HideMode::None;
        }

        // Only hide if the foreground window is on the SAME monitor as freeNusa
        let own_monitor = MonitorFromWindow(own_hwnd, MONITOR_DEFAULTTONEAREST);
        let fg_monitor = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
        if fg_monitor != own_monitor {
            return HideMode::None;
        }

        // Ignore Windows desktop, taskbar, and sister HUD freeDock
        let mut class_buf = [0u16; 128];
        let len = GetClassNameW(fg, &mut class_buf);
        if len > 0 {
            let class_name = String::from_utf16_lossy(&class_buf[..len as usize]);
            if matches!(
                class_name.as_str(),
                "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
            ) {
                return HideMode::None;
            }
        }

        let mut title_buf = [0u16; 128];
        let tlen = GetWindowTextW(fg, &mut title_buf);
        if tlen > 0 {
            let title = String::from_utf16_lossy(&title_buf[..tlen as usize]);
            if title.eq_ignore_ascii_case("Harbor") || title.eq_ignore_ascii_case("freeDock") {
                return HideMode::None;
            }
        }

        // Maximized windows (Brave, Chrome, Discord, VS Code, Antigravity, Explorer, etc.)
        if IsZoomed(fg).as_bool() {
            return HideMode::Maximized;
        }

        let mut win_rect = RECT::default();
        if GetWindowRect(fg, &mut win_rect).is_err() {
            return HideMode::None;
        }

        let mut mon_info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(fg_monitor, &mut mon_info).as_bool() {
            return HideMode::None;
        }

        let mr = mon_info.rcMonitor;
        let w = win_rect.right - win_rect.left;
        let h = win_rect.bottom - win_rect.top;
        if w <= 0 || h <= 0 {
            return HideMode::None;
        }

        let covers_monitor = win_rect.left <= mr.left
            && win_rect.top <= mr.top
            && win_rect.right >= mr.right
            && win_rect.bottom >= mr.bottom;

        // True borderless or D3D fullscreen covering this monitor
        if covers_monitor {
            if let Ok(state) = SHQueryUserNotificationState() {
                if state == QUNS_RUNNING_D3D_FULL_SCREEN || state == QUNS_PRESENTATION_MODE {
                    return HideMode::Fullscreen;
                }
            }
            let style = GetWindowLongW(fg, GWL_STYLE) as u32;
            let has_caption = (style & WS_CAPTION.0) == WS_CAPTION.0;
            if !has_caption {
                return HideMode::Fullscreen;
            }
        }

        HideMode::None
    }
}

#[cfg(not(windows))]
fn detect_hide_mode(_own_window: &WebviewWindow) -> HideMode {
    HideMode::None
}

/// Checks whether the cursor is touching the top-center edge (to peek freeNusa over maximized apps)
/// or currently hovering inside the visible freeNusa pill.
#[cfg(windows)]
fn is_cursor_peeking_top(own_window: &WebviewWindow, currently_visible: bool) -> bool {
    let Ok(own_hwnd_raw) = own_window.hwnd() else {
        return false;
    };
    let own_hwnd = HWND(own_hwnd_raw.0);
    let scale = own_window.scale_factor().unwrap_or(1.0);

    unsafe {
        let mut pt = POINT::default();
        if GetCursorPos(&mut pt).is_err() {
            return false;
        }
        let own_monitor = MonitorFromWindow(own_hwnd, MONITOR_DEFAULTTONEAREST);
        let mut mon_info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(own_monitor, &mut mon_info).as_bool() {
            return false;
        }
        let mr = mon_info.rcMonitor;
        let center_x = (mr.left + mr.right) / 2;
        let half_w = (320.0 * scale).round() as i32;
        let in_horiz = pt.x >= center_x - half_w && pt.x <= center_x + half_w;

        if !in_horiz {
            return false;
        }

        if currently_visible {
            let pill_h = (64.0 * scale).round() as i32;
            pt.y >= mr.top && pt.y <= mr.top + pill_h
        } else {
            let edge_h = (10.0 * scale).round().max(8.0) as i32;
            pt.y >= mr.top && pt.y <= mr.top + edge_h
        }
    }
}

#[cfg(not(windows))]
fn is_cursor_peeking_top(_own_window: &WebviewWindow, _currently_visible: bool) -> bool {
    false
}

#[cfg(windows)]
fn reinforce_topmost(window: &WebviewWindow) {
    if let Ok(hwnd) = window.hwnd() {
        unsafe {
            let _ = SetWindowPos(
                HWND(hwnd.0),
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }
}

#[cfg(not(windows))]
fn reinforce_topmost(_window: &WebviewWindow) {}

#[cfg(windows)]
fn is_left_mouse_down() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    unsafe { GetAsyncKeyState(0x01) < 0 }
}

#[cfg(not(windows))]
fn is_left_mouse_down() -> bool {
    false
}

/// Unified 33ms watcher for smooth auto-hide (never destroys/hides the native WebView2 HWND),
/// top-edge peek over maximized apps (with dwell delay), topmost reinforcement, and click-through hit-testing.
pub fn start_fullscreen_watcher(app: AppHandle) {
    const PEEK_REVEAL_DELAY_MS: u64 = 500;
    const PEEK_GRACE_MS: u64 = 750;

    trigger_startup_reveal(3500);
    tauri::async_runtime::spawn(async move {
        let mut last_visible: Option<bool> = None;
        let mut last_peek: Option<Instant> = None;
        let mut peek_started: Option<Instant> = None;
        let mut last_pill_hover = false;
        let mut cached_mode = HideMode::None;
        let mut mem_optimizer = crate::mem_opt::IdleMemoryOptimizer::new();
        let mut tick: u32 = 0;

        loop {
            let interactive_fast = EXPANDED.load(Ordering::Relaxed)
                || INCOMING_CALL.load(Ordering::Relaxed)
                || CALL_PANEL.load(Ordering::Relaxed)
                || MUSIC_PANEL.load(Ordering::Relaxed)
                || NOTIFICATION_BANNER.load(Ordering::Relaxed)
                || FILE_DRAG_ACTIVE.load(Ordering::Relaxed)
                || last_pill_hover
                || peek_started.is_some();
            let sleep_ms = if interactive_fast {
                33
            } else {
                100
            };
            tokio::time::sleep(Duration::from_millis(sleep_ms)).await;
            tick = tick.wrapping_add(1);

            let Some(window) = app.get_webview_window("main") else {
                continue;
            };
            if MANUAL_HIDDEN.load(Ordering::Relaxed) || !window.is_visible().unwrap_or(false) {
                enforce_click_through(&window, true);
                if last_pill_hover {
                    last_pill_hover = false;
                    let _ = app.emit("pill-hover", false);
                }
                continue;
            }

            let interactive_open = EXPANDED.load(Ordering::Relaxed)
                || INCOMING_CALL.load(Ordering::Relaxed)
                || CALL_PANEL.load(Ordering::Relaxed)
                || MUSIC_PANEL.load(Ordering::Relaxed)
                || NOTIFICATION_BANNER.load(Ordering::Relaxed)
                || FILE_DRAG_ACTIVE.load(Ordering::Relaxed);
            let within_force = now_epoch_ms() < FORCE_REVEAL_UNTIL_MS.load(Ordering::Relaxed);

            let currently_visible = last_visible.unwrap_or(true);
            let peeking = is_cursor_peeking_top(&window, currently_visible);
            let peek_active = if currently_visible {
                peek_started = None;
                if peeking {
                    last_peek = Some(Instant::now());
                }
                peeking
            } else if peeking {
                let reveal_delay_ms = if is_left_mouse_down() {
                    100
                } else {
                    PEEK_REVEAL_DELAY_MS
                };
                let start = *peek_started.get_or_insert_with(Instant::now);
                if start.elapsed() >= Duration::from_millis(reveal_delay_ms) {
                    last_peek = Some(Instant::now());
                    true
                } else {
                    false
                }
            } else {
                peek_started = None;
                false
            };

            let within_peek_grace = last_peek
                .map(|t| t.elapsed() < Duration::from_millis(PEEK_GRACE_MS))
                .unwrap_or(false);

            let should_show = if !AUTO_HIDE_FULLSCREEN.load(Ordering::Relaxed) || within_force {
                true
            } else {
                if tick % 4 == 1 || peeking {
                    cached_mode = detect_hide_mode(&window);
                }
                match cached_mode {
                    HideMode::None => true,
                    HideMode::Fullscreen => false,
                    HideMode::Maximized => interactive_open || peek_active || within_peek_grace,
                }
            };

            if !should_show {
                last_peek = None;
            }

            if last_visible != Some(should_show) {
                last_visible = Some(should_show);
                let _ = app.emit("overlay-visible", should_show);
                let _ = app.emit("overlay-fullscreen", !should_show);
                if should_show {
                    reinforce_topmost(&window);
                }
            } else if should_show && tick % 45 == 0 {
                reinforce_topmost(&window);
            }

            // Dynamic click-through hit-testing using live OS cursor + window rect
            let ignore = if !should_show || OUTBOUND_DRAG_ACTIVE.load(Ordering::Relaxed) {
                true
            } else if let Some((cursor_x, cursor_y, rect_left, rect_top, rect_w, _rect_h)) =
                cursor_and_window_rect(&window)
            {
                let scale = window.scale_factor().unwrap_or(1.0);
                let win_w = rect_w / scale;
                let cx = win_w / 2.0;
                let lx = (cursor_x - rect_left) / scale;
                let ly = (cursor_y - rect_top) / scale;
                let (pill_w, pill_h) = PILL_BOUNDS.lock().map(|g| *g).unwrap_or((272.0, 38.0));

                let (half_w, height) = if EXPANDED.load(Ordering::Relaxed) {
                    (262.0, 464.0)
                } else if MUSIC_PANEL.load(Ordering::Relaxed) {
                    ((pill_w / 2.0).max(207.0) + 4.0, pill_h.max(156.0) + 8.0)
                } else if INCOMING_CALL.load(Ordering::Relaxed)
                    || CALL_PANEL.load(Ordering::Relaxed)
                {
                    ((pill_w / 2.0).max(207.0) + 4.0, pill_h.max(140.0) + 8.0)
                } else if NOTIFICATION_BANNER.load(Ordering::Relaxed) {
                    (208.0, 82.0)
                } else if FILE_DRAG_ACTIVE.load(Ordering::Relaxed) {
                    ((pill_w / 2.0).max(195.0) + 16.0, pill_h.max(52.0) + 16.0)
                } else {
                    (pill_w / 2.0 + 4.0, pill_h.min(46.0) + 4.0)
                };
                let inside = lx >= cx - half_w && lx <= cx + half_w && ly >= 0.0 && ly <= height;
                !inside
            } else {
                true
            };

            enforce_click_through(&window, ignore);

            let pill_hover = should_show && !ignore && !interactive_open;
            if pill_hover != last_pill_hover {
                last_pill_hover = pill_hover;
                let _ = app.emit("pill-hover", pill_hover);
            }

            if tick % 20 == 0 {
                if let Some(cmd) = crate::antigravity::poll_external_timer_cmd() {
                    let _ = app.emit("external-timer-cmd", cmd);
                }
            }

            mem_optimizer.on_tick(
                &window,
                interactive_open || pill_hover || within_force || peek_started.is_some(),
            );

            if tick % 40 == 0 && !EXPANDED.load(Ordering::Relaxed) {
                tauri::async_runtime::spawn(crate::antigravity::reap_idle_agy_worker());
            }
        }
    });
}

/// Sets up the system tray icon and menu.
pub fn setup_tray(app: &AppHandle) -> tauri::Result<()> {
    let toggle_i = MenuItem::with_id(app, "toggle", "Mostrar / Ocultar", true, None::<&str>)?;
    let recenter_i = MenuItem::with_id(app, "recenter", "Centrar arriba", true, None::<&str>)?;
    let quit_i = MenuItem::with_id(app, "quit", "Salir de Zenith", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&toggle_i, &recenter_i, &quit_i])?;

    let mut builder = TrayIconBuilder::new()
        .menu(&menu)
        .tooltip("Zenith")
        .on_menu_event(|app, event| match event.id.as_ref() {
            "toggle" => {
                if let Some(win) = app.get_webview_window("main") {
                    if win.is_visible().unwrap_or(true) && !MANUAL_HIDDEN.load(Ordering::Relaxed) {
                        MANUAL_HIDDEN.store(true, Ordering::Relaxed);
                        let _ = win.hide();
                    } else {
                        MANUAL_HIDDEN.store(false, Ordering::Relaxed);
                        trigger_startup_reveal(4000);
                        let _ = win.show();
                        reinforce_topmost(&win);
                        let _ = app.emit("overlay-visible", true);
                        let _ = win.set_focus();
                    }
                }
            }
            "recenter" => {
                if let Some(win) = app.get_webview_window("main") {
                    MANUAL_HIDDEN.store(false, Ordering::Relaxed);
                    trigger_startup_reveal(4000);
                    position_top_center(&win, WINDOW_WIDTH, WINDOW_HEIGHT);
                    let _ = win.show();
                    reinforce_topmost(&win);
                    let _ = app.emit("overlay-visible", true);
                }
            }
            "quit" => {
                app.exit(0);
            }
            _ => {}
        });

    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }

    builder.build(app)?;
    Ok(())
}

/// The frontend tells us whether the card is expanded so the hit-test area matches.
#[tauri::command]
pub fn set_overlay_expanded(window: WebviewWindow, expanded: bool) {
    EXPANDED.store(expanded, Ordering::Relaxed);
    if expanded {
        let _ = window.set_focus();
    }
}

#[tauri::command]
pub fn update_pill_bounds(width: f64, height: f64) {
    if let Ok(mut b) = PILL_BOUNDS.lock() {
        *b = (
            width.clamp(120.0, WINDOW_WIDTH),
            height.clamp(24.0, WINDOW_HEIGHT),
        );
    }
}

#[tauri::command]
pub fn set_auto_hide_fullscreen(enabled: bool) {
    AUTO_HIDE_FULLSCREEN.store(enabled, Ordering::Relaxed);
}

#[tauri::command]
pub fn set_notification_banner_visible(visible: bool) {
    NOTIFICATION_BANNER.store(visible, Ordering::Relaxed);
}

#[tauri::command]
pub fn set_incoming_call_visible(window: WebviewWindow, visible: bool) {
    INCOMING_CALL.store(visible, Ordering::Relaxed);
    if visible {
        reinforce_topmost(&window);
    }
}

#[tauri::command]
pub fn set_call_panel_visible(window: WebviewWindow, visible: bool) {
    CALL_PANEL.store(visible, Ordering::Relaxed);
    if visible {
        let _ = window.set_focus();
    }
}

#[tauri::command]
pub fn set_music_panel_visible(window: WebviewWindow, visible: bool) {
    MUSIC_PANEL.store(visible, Ordering::Relaxed);
    if visible {
        let _ = window.set_focus();
    }
}

#[cfg(windows)]
fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[tauri::command]
pub fn get_autostart_enabled() -> bool {
    #[cfg(windows)]
    {
        use windows::core::PCWSTR;
        use windows::Win32::System::Registry::{
            RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ,
        };
        let subkey = to_wide("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
        let name = to_wide("Zenith");
        let mut hkey = HKEY::default();
        unsafe {
            if RegOpenKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(subkey.as_ptr()),
                0,
                KEY_READ,
                &mut hkey,
            )
            .is_err()
            {
                return false;
            }
            let exists = RegQueryValueExW(
                hkey,
                PCWSTR(name.as_ptr()),
                None,
                None,
                None,
                None,
            )
            .is_ok();
            let _ = RegCloseKey(hkey);
            exists
        }
    }
    #[cfg(not(windows))]
    {
        false
    }
}

#[tauri::command]
pub fn set_autostart_enabled(enabled: bool) -> Result<bool, String> {
    #[cfg(windows)]
    {
        use windows::core::PCWSTR;
        use windows::Win32::System::Registry::{
            RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
            KEY_SET_VALUE, REG_SZ,
        };
        let subkey = to_wide("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
        let name = to_wide("Zenith");
        let mut hkey = HKEY::default();
        unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(subkey.as_ptr()),
                0,
                KEY_SET_VALUE,
                &mut hkey,
            )
            .ok()
            .map_err(|e| e.to_string())?;

            let result = if enabled {
                let exe = std::env::current_exe().map_err(|e| e.to_string())?;
                let val = format!("\"{}\"", exe.to_string_lossy());
                let wide = to_wide(&val);
                let bytes = std::slice::from_raw_parts(
                    wide.as_ptr() as *const u8,
                    wide.len() * std::mem::size_of::<u16>(),
                );
                RegSetValueExW(hkey, PCWSTR(name.as_ptr()), 0, REG_SZ, Some(bytes))
                    .ok()
                    .map_err(|e| e.to_string())
            } else {
                let _ = RegDeleteValueW(hkey, PCWSTR(name.as_ptr()));
                Ok(())
            };

            let _ = RegCloseKey(hkey);
            result?;
        }
        Ok(enabled)
    }
    #[cfg(not(windows))]
    {
        Ok(false)
    }
}

/// Kept as a no-op because hit-testing is now unified inside `start_fullscreen_watcher`.
pub fn start_hit_test_watcher(_app: AppHandle) {}
