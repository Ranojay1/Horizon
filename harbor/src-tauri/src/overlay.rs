use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::{
    menu::{Menu, MenuItem},
    tray::TrayIconBuilder,
    AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, WebviewWindow,
};

#[cfg(windows)]
use windows::Win32::{
    Foundation::{BOOL, HWND, LPARAM, POINT, RECT},
    Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED},
    Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, HMONITOR, MONITORINFO, MONITOR_DEFAULTTONEAREST},
    System::Threading::{AttachThreadInput, GetCurrentThreadId},
    UI::Shell::{SHQueryUserNotificationState, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN},
    UI::WindowsAndMessaging::{
        AllowSetForegroundWindow, BringWindowToTop, EnumWindows, FindWindowW, GetClassNameW,
        GetCursorPos, GetForegroundWindow, GetWindowLongW, GetWindowRect,
        GetWindowThreadProcessId, IsIconic, IsWindowVisible, IsZoomed, SetForegroundWindow,
        SetWindowLongW, SetWindowPos, ASFW_ANY, GWL_EXSTYLE, GWL_STYLE, HWND_TOPMOST,
        SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, WS_CAPTION,
        WS_EX_APPWINDOW, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
    },
};

pub const DEFAULT_WINDOW_WIDTH: f64 = 1360.0;
pub const WINDOW_HEIGHT: f64 = 590.0;

#[derive(Debug, Clone, Copy)]
pub struct HitBounds {
    pub dock_w: f64,
    pub dock_h: f64,
    pub panel_open: bool,
    pub panel_is_hover: bool,
    pub panel_w: f64,
    pub panel_h: f64,
    pub panel_offset_x: f64,
    pub win_w: f64,
}

impl Default for HitBounds {
    fn default() -> Self {
        Self {
            dock_w: 420.0,
            dock_h: 72.0,
            panel_open: false,
            panel_is_hover: false,
            panel_w: 0.0,
            panel_h: 0.0,
            panel_offset_x: 0.0,
            win_w: DEFAULT_WINDOW_WIDTH,
        }
    }
}

static HIT_BOUNDS: Mutex<HitBounds> = Mutex::new(HitBounds {
    dock_w: 420.0,
    dock_h: 72.0,
    panel_open: false,
    panel_is_hover: false,
    panel_w: 0.0,
    panel_h: 0.0,
    panel_offset_x: 0.0,
    win_w: DEFAULT_WINDOW_WIDTH,
});

static SMART_AUTO_HIDE: AtomicBool = AtomicBool::new(true);
static AUTO_HIDE_FULLSCREEN: AtomicBool = AtomicBool::new(true);
static LAUNCHER_OPEN: AtomicBool = AtomicBool::new(false);
static FORCE_REVEAL_UNTIL_MS: AtomicU64 = AtomicU64::new(0);
static PREV_FOREGROUND_HWND: AtomicIsize = AtomicIsize::new(0);

fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Positions the transparent canvas centered horizontally and flush with the bottom edge of the primary monitor.
pub fn position_bottom_center(window: &WebviewWindow) {
    let scale = window.scale_factor().unwrap_or(1.0);

    if let Ok(Some(monitor)) = window.primary_monitor() {
        let mon_size = monitor.size();
        let mon_pos = monitor.position();
        let mon_logical_w = (mon_size.width as f64) / scale;
        let width = mon_logical_w.min(1520.0).max(800.0);

        if let Ok(mut b) = HIT_BOUNDS.lock() {
            b.win_w = width;
        }

        let _ = window.set_size(LogicalSize::new(width, WINDOW_HEIGHT));

        let phys_w = (width * scale).round() as i32;
        let phys_h = (WINDOW_HEIGHT * scale).round() as i32;
        let x = mon_pos.x + (mon_size.width as i32 - phys_w) / 2;
        let y = mon_pos.y + mon_size.height as i32 - phys_h;

        let _ = window.set_position(PhysicalPosition::new(x, y));
    } else {
        let _ = window.set_size(LogicalSize::new(DEFAULT_WINDOW_WIDTH, WINDOW_HEIGHT));
    }
}

/// Applies WS_EX_TOOLWINDOW so freeDock never shows up in Alt+Tab or window lists.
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

/// Attaches a native WebView2 `AcceleratorKeyPressed` listener so solo `Win` taps are caught
/// even when Harbor's own `<input>` has focus and antivirus anti-keylogger filters suppress
/// global `WH_KEYBOARD_LL` hooks on browser inputs.
#[cfg(windows)]
pub fn attach_webview_hotkey_guard(window: &WebviewWindow) {
    use webview2_com::AcceleratorKeyPressedEventHandler;
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_KEY_EVENT_KIND, COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN,
        COREWEBVIEW2_KEY_EVENT_KIND_KEY_UP, COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN,
        COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_UP, COREWEBVIEW2_PHYSICAL_KEY_STATUS,
    };

    let _ = window.with_webview(|wv| unsafe {
        let handler = AcceleratorKeyPressedEventHandler::create(Box::new(|_controller, args| {
            if let Some(args) = args {
                let mut kind = COREWEBVIEW2_KEY_EVENT_KIND::default();
                let mut vk = 0u32;
                let mut status = COREWEBVIEW2_PHYSICAL_KEY_STATUS::default();
                if args.KeyEventKind(&mut kind).is_ok() && args.VirtualKey(&mut vk).is_ok() {
                    let _ = args.PhysicalKeyStatus(&mut status);
                    let is_down = kind == COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN
                        || kind == COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN;
                    let is_up = kind == COREWEBVIEW2_KEY_EVENT_KIND_KEY_UP
                        || kind == COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_UP;
                    if is_down || is_up {
                        let is_repeat = status.WasKeyDown.as_bool();
                        if crate::hotkey::on_webview_accelerator_key(vk, is_down, is_repeat) {
                            let _ = args.SetHandled(true);
                        }
                    }
                }
            }
            Ok(())
        }));
        let mut token = 0i64;
        let _ = wv.controller().add_AcceleratorKeyPressed(&handler, &mut token);
    });
}

#[cfg(not(windows))]
pub fn attach_webview_hotkey_guard(_window: &WebviewWindow) {}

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

/// Returns true only if `hwnd` is a real, visible, non-cloaked user window —
/// never the hidden/cloaked Windows 11 Start Menu (`Windows.UI.Core.CoreWindow` /
/// `StartMenuExperienceHost`), SearchHost, or Taskbar. Calling `SetForegroundWindow` on a
/// cloaked `Windows.UI.Core.CoreWindow` wakes up and pops open the Windows Start Menu!
#[cfg(windows)]
fn is_safe_focus_target(hwnd: HWND) -> bool {
    if hwnd.0.is_null() {
        return false;
    }
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            return false;
        }
        let mut cloaked: u32 = 0;
        let _ = DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            &mut cloaked as *mut u32 as *mut _,
            std::mem::size_of::<u32>() as u32,
        );
        if cloaked != 0 {
            return false;
        }
        let mut class_buf = [0u16; 128];
        let len = GetClassNameW(hwnd, &mut class_buf);
        if len > 0 {
            let class_name = String::from_utf16_lossy(&class_buf[..len as usize]);
            if matches!(
                class_name.as_str(),
                "Windows.UI.Core.CoreWindow"
                    | "Shell_TrayWnd"
                    | "Shell_SecondaryTrayWnd"
                    | "NotifyIconOverflowWindow"
                    | "TopLevelWindowForOverflowXamlIsland"
                    | "XamlExplorerHostIslandWindow"
                    | "MultitaskingViewFrame"
            ) {
                return false;
            }
        }
        true
    }
}

#[cfg(windows)]
fn is_shell_flyout_window(hwnd: HWND) -> bool {
    if hwnd.0.is_null() {
        return false;
    }
    unsafe {
        let mut class_buf = [0u16; 128];
        let len = GetClassNameW(hwnd, &mut class_buf);
        if len > 0 {
            let class_name = String::from_utf16_lossy(&class_buf[..len as usize]);
            return class_name == "Windows.UI.Core.CoreWindow";
        }
        false
    }
}

#[cfg(windows)]
pub fn dismiss_shell_flyout_if_active() {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP,
        VK_ESCAPE,
    };
    unsafe {
        let fg = GetForegroundWindow();
        if is_shell_flyout_window(fg) {
            let esc = [
                INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 {
                        ki: KEYBDINPUT {
                            wVk: VK_ESCAPE,
                            wScan: 0x01,
                            dwFlags: KEYBD_EVENT_FLAGS(0),
                            time: 0,
                            dwExtraInfo: 0x4841_5242,
                        },
                    },
                },
                INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 {
                        ki: KEYBDINPUT {
                            wVk: VK_ESCAPE,
                            wScan: 0x01,
                            dwFlags: KEYEVENTF_KEYUP,
                            time: 0,
                            dwExtraInfo: 0x4841_5242,
                        },
                    },
                },
            ];
            let _ = SendInput(&esc, std::mem::size_of::<INPUT>() as i32);
            std::thread::sleep(Duration::from_millis(35));
        }
    }
}

/// Reliably focuses our overlay window even when invoked from a global hotkey (Win key).
#[cfg(windows)]
pub fn force_focus_overlay(window: &WebviewWindow) {
    if let Ok(hwnd_raw) = window.hwnd() {
        let hwnd = HWND(hwnd_raw.0);
        unsafe {
            let _ = AllowSetForegroundWindow(ASFW_ANY);
            let mut fg = GetForegroundWindow();
            if is_shell_flyout_window(fg) {
                dismiss_shell_flyout_if_active();
                fg = GetForegroundWindow();
            }
            if !fg.0.is_null() && fg.0 != hwnd.0 && is_safe_focus_target(fg) {
                PREV_FOREGROUND_HWND.store(fg.0 as isize, Ordering::Relaxed);
            }
            let fg_thread = if !fg.0.is_null() {
                GetWindowThreadProcessId(fg, None)
            } else {
                0
            };
            let cur_thread = GetCurrentThreadId();
            let target_thread = GetWindowThreadProcessId(hwnd, None);

            if fg_thread != 0 && fg_thread != cur_thread {
                let _ = AttachThreadInput(cur_thread, fg_thread, true);
            }
            if target_thread != 0 && target_thread != cur_thread {
                let _ = AttachThreadInput(cur_thread, target_thread, true);
            }

            let _ = SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE,
            );
            let _ = BringWindowToTop(hwnd);
            let _ = SetForegroundWindow(hwnd);

            if target_thread != 0 && target_thread != cur_thread {
                let _ = AttachThreadInput(cur_thread, target_thread, false);
            }
            if fg_thread != 0 && fg_thread != cur_thread {
                let _ = AttachThreadInput(cur_thread, fg_thread, false);
            }

            // Fallback if `fg` was an AppContainer (e.g. SearchHost / StartMenu) where
            // `AttachThreadInput` is rejected: a harmless 0xE8 key-up unlocks SetForegroundWindow
            // and automatically dismisses StartMenu / SearchHost!
            if GetForegroundWindow().0 != hwnd.0 {
                use windows::Win32::UI::Input::KeyboardAndMouse::{
                    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP,
                    VIRTUAL_KEY,
                };
                let unlock = [INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 {
                        ki: KEYBDINPUT {
                            wVk: VIRTUAL_KEY(0xE8),
                            wScan: 0,
                            dwFlags: KEYEVENTF_KEYUP,
                            time: 0,
                            dwExtraInfo: 0x4841_5242,
                        },
                    },
                }];
                let _ = SendInput(&unlock, std::mem::size_of::<INPUT>() as i32);
                let _ = SetForegroundWindow(hwnd);
            }
        }
    }
    let _ = window.set_focus();
    let _ = window.with_webview(|wv| unsafe {
        use webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC;
        let _ = wv
            .controller()
            .MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
    });
}

#[cfg(not(windows))]
pub fn force_focus_overlay(window: &WebviewWindow) {
    let _ = window.set_focus();
}

/// Returns true if the Launcher panel is currently open.
pub fn is_launcher_open() -> bool {
    LAUNCHER_OPEN.load(Ordering::Relaxed)
}

pub fn set_launcher_open_flag(open: bool) {
    LAUNCHER_OPEN.store(open, Ordering::Relaxed);
}

/// Restores foreground focus to the window that was active before the launcher opened
/// (or to the Windows desktop if none), which also cleanly dismisses StartMenu/SearchHost.
pub fn restore_previous_focus() {
    #[cfg(windows)]
    {
        use windows::core::PCWSTR;
        let prev = PREV_FOREGROUND_HWND.load(Ordering::Relaxed);
        unsafe {
            let target = if prev != 0 {
                let h = HWND(prev as *mut _);
                if is_safe_focus_target(h) {
                    h
                } else {
                    HWND::default()
                }
            } else {
                HWND::default()
            };

            let target = if target.0.is_null() {
                let progman = to_wide("Progman");
                FindWindowW(PCWSTR(progman.as_ptr()), PCWSTR::null()).unwrap_or_default()
            } else {
                target
            };

            if !target.0.is_null() {
                let _ = AllowSetForegroundWindow(ASFW_ANY);
                let fg = GetForegroundWindow();
                let fg_thread = if !fg.0.is_null() {
                    GetWindowThreadProcessId(fg, None)
                } else {
                    0
                };
                let cur_thread = GetCurrentThreadId();
                let target_thread = GetWindowThreadProcessId(target, None);

                if fg_thread != 0 && fg_thread != cur_thread {
                    let _ = AttachThreadInput(cur_thread, fg_thread, true);
                }
                if target_thread != 0 && target_thread != cur_thread {
                    let _ = AttachThreadInput(cur_thread, target_thread, true);
                }

                let _ = SetForegroundWindow(target);

                if target_thread != 0 && target_thread != cur_thread {
                    let _ = AttachThreadInput(cur_thread, target_thread, false);
                }
                if fg_thread != 0 && fg_thread != cur_thread {
                    let _ = AttachThreadInput(cur_thread, fg_thread, false);
                }
            }
        }
    }
}

/// Immediately reveals and focuses freeDock on the main UI thread (called by the Win key hook).
pub fn force_reveal_now(app: &AppHandle) {
    FORCE_REVEAL_UNTIL_MS.store(now_epoch_ms() + 900, Ordering::Relaxed);
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(window) = handle.get_webview_window("main") {
            let _ = window.show();
            reinforce_topmost(&window);
            let _ = handle.emit("dock-visibility", true);
            force_focus_overlay(&window);
        }
    });
}

#[cfg(windows)]
fn is_other_app_fullscreen(own_window: &WebviewWindow) -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() {
            return false;
        }
        let Ok(own_hwnd_raw) = own_window.hwnd() else {
            return false;
        };
        let own_hwnd = HWND(own_hwnd_raw.0);
        if fg.0 == own_hwnd.0 {
            return false;
        }

        let own_monitor = MonitorFromWindow(own_hwnd, MONITOR_DEFAULTTONEAREST);
        let fg_monitor = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
        if fg_monitor != own_monitor {
            return false;
        }

        if let Ok(state) = SHQueryUserNotificationState() {
            if state == QUNS_RUNNING_D3D_FULL_SCREEN || state == QUNS_PRESENTATION_MODE {
                return true;
            }
        }

        let mut class_buf = [0u16; 128];
        let len = GetClassNameW(fg, &mut class_buf);
        if len > 0 {
            let class_name = String::from_utf16_lossy(&class_buf[..len as usize]);
            if matches!(
                class_name.as_str(),
                "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
            ) {
                return false;
            }
        }

        if IsZoomed(fg).as_bool() {
            return false;
        }

        let style = GetWindowLongW(fg, GWL_STYLE) as u32;
        if (style & WS_CAPTION.0) == WS_CAPTION.0 {
            return false;
        }

        let mut win_rect = RECT::default();
        if GetWindowRect(fg, &mut win_rect).is_err() {
            return false;
        }

        let mut mon_info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(fg_monitor, &mut mon_info).as_bool() {
            return false;
        }

        let mr = mon_info.rcMonitor;
        win_rect.left <= mr.left
            && win_rect.top <= mr.top
            && win_rect.right >= mr.right
            && win_rect.bottom >= mr.bottom
    }
}

#[cfg(windows)]
struct OverlapCheck {
    own_pid: u32,
    own_monitor: HMONITOR,
    dock_left: i32,
    dock_right: i32,
    dock_top: i32,
    overlaps: bool,
}

#[cfg(windows)]
unsafe extern "system" fn enum_overlap_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
    unsafe {
        let st = &mut *(lparam.0 as *mut OverlapCheck);
        if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            return BOOL(1);
        }

        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 || pid == st.own_pid {
            return BOOL(1);
        }

        let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        let is_tool = (ex_style & WS_EX_TOOLWINDOW.0) != 0;
        let is_app = (ex_style & WS_EX_APPWINDOW.0) != 0;
        if is_tool && !is_app {
            return BOOL(1);
        }

        let mut cloaked: u32 = 0;
        if DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            &mut cloaked as *mut u32 as *mut _,
            std::mem::size_of::<u32>() as u32,
        )
        .is_ok()
            && cloaked != 0
        {
            return BOOL(1);
        }

        let mut class_buf = [0u16; 128];
        let len = GetClassNameW(hwnd, &mut class_buf);
        if len > 0 {
            let class_name = String::from_utf16_lossy(&class_buf[..len as usize]);
            if matches!(
                class_name.as_str(),
                "Progman"
                    | "WorkerW"
                    | "Shell_TrayWnd"
                    | "Shell_SecondaryTrayWnd"
                    | "Windows.UI.Core.CoreWindow"
            ) {
                return BOOL(1);
            }
        }

        let win_mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        if win_mon != st.own_monitor {
            return BOOL(1);
        }

        if IsZoomed(hwnd).as_bool() {
            st.overlaps = true;
            return BOOL(0);
        }

        let mut rect = RECT::default();
        if GetWindowRect(hwnd, &mut rect).is_ok() {
            let w = rect.right - rect.left;
            let h = rect.bottom - rect.top;
            if w > 80 && h > 80 {
                let v_overlap = rect.bottom > st.dock_top;
                let h_overlap = rect.right > st.dock_left && rect.left < st.dock_right;
                if v_overlap && h_overlap {
                    st.overlaps = true;
                    return BOOL(0);
                }
            }
        }

        BOOL(1)
    }
}

#[cfg(windows)]
fn is_dock_overlapped(window: &WebviewWindow, dock_w: f64, dock_h: f64) -> bool {
    let Ok(own_hwnd_raw) = window.hwnd() else {
        return false;
    };
    let own_hwnd = HWND(own_hwnd_raw.0);
    let scale = window.scale_factor().unwrap_or(1.0);

    unsafe {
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
        let half_w = ((dock_w * scale) / 2.0).round() as i32;
        let dock_top = mr.bottom - ((dock_h + 14.0) * scale).round() as i32;

        let mut check = OverlapCheck {
            own_pid: std::process::id(),
            own_monitor,
            dock_left: center_x - half_w,
            dock_right: center_x + half_w,
            dock_top,
            overlaps: false,
        };

        let _ = EnumWindows(
            Some(enum_overlap_cb),
            LPARAM(&mut check as *mut OverlapCheck as isize),
        );
        check.overlaps
    }
}

/// Unified high-frequency watcher for Smart Auto-Hide, Fullscreen Auto-Hide,
/// dynamic click-through hit-testing, and native taskbar suppression.
pub fn start_dock_watcher(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let mut last_visible: Option<bool> = None;
        let mut last_active_hover: Option<Instant> = None;
        let mut hover_outside_since: Option<Instant> = None;
        let mut was_inside_dock = false;
        let mut cached_fullscreen = false;
        let mut cached_overlapped = false;
        let mut near_bottom_zone = false;
        let mut mem_optimizer = crate::mem_opt::IdleMemoryOptimizer::new();
        let mut tick: u32 = 0;

        loop {
            let is_fast = was_inside_dock
                || near_bottom_zone
                || LAUNCHER_OPEN.load(Ordering::Relaxed);
            let sleep_ms = if is_fast {
                33
            } else if last_visible == Some(false) {
                90
            } else {
                80
            };
            tokio::time::sleep(Duration::from_millis(sleep_ms)).await;
            tick = tick.wrapping_add(1);

            let Some(window) = app.get_webview_window("main") else {
                continue;
            };
            if !window.is_visible().unwrap_or(false) {
                enforce_click_through(&window, true);
                continue;
            }

            // Periodically ensure Windows taskbar stays hidden if enabled
            if tick % 30 == 0 {
                crate::taskbar::enforce_hidden_if_enabled();
            }

            let bounds = HIT_BOUNDS.lock().map(|g| *g).unwrap_or_default();
            let scale = window.scale_factor().unwrap_or(1.0);

            let Some((cursor_x, cursor_y, rect_left, rect_top, rect_w, rect_h)) =
                cursor_and_window_rect(&window)
            else {
                // Fail-safe: never leave the transparent canvas capturing Windows clicks
                enforce_click_through(&window, true);
                continue;
            };

            let win_w = rect_w / scale;
            let win_h = rect_h / scale;
            let lx = (cursor_x - rect_left) / scale;
            let ly = (cursor_y - rect_top) / scale;

            let cx = win_w / 2.0;
            let dock_half_w = (bounds.dock_w / 2.0) + 6.0;
            let dock_top_y = (win_h - bounds.dock_h - 12.0).max(0.0);

            let in_dock = lx >= cx - dock_half_w
                && lx <= cx + dock_half_w
                && ly >= dock_top_y
                && ly <= win_h;

            let in_panel = if bounds.panel_open {
                let pcx = cx + bounds.panel_offset_x;
                let phw = (bounds.panel_w / 2.0) + 6.0;
                let panel_bottom = win_h - bounds.dock_h - 10.0;
                let panel_top = (panel_bottom - bounds.panel_h - 8.0).max(0.0);
                lx >= pcx - phw
                    && lx <= pcx + phw
                    && ly >= panel_top
                    && ly <= panel_bottom + 14.0
            } else {
                false
            };

            // Bottom screen edge trigger to wake the dock when auto-hidden
            let at_bottom_edge = if let Ok(Some(mon)) = window.primary_monitor() {
                let mon_pos = mon.position();
                let mon_size = mon.size();
                let mon_bottom = (mon_pos.y + mon_size.height as i32) as f64;
                let mon_left = mon_pos.x as f64;
                let mon_right = (mon_pos.x + mon_size.width as i32) as f64;
                cursor_x >= mon_left
                    && cursor_x <= mon_right
                    && cursor_y >= mon_bottom - (4.0 * scale)
                    && cursor_y <= mon_bottom + 2.0
            } else {
                ly >= win_h - 4.0 && ly <= win_h + 2.0
            };

            let modal_panel_open = bounds.panel_open && !bounds.panel_is_hover;
            let currently_visible = last_visible.unwrap_or(true);
            if at_bottom_edge || (currently_visible && (in_dock || in_panel)) {
                last_active_hover = Some(Instant::now());
            }

            let within_grace = last_active_hover
                .map(|t| t.elapsed() < Duration::from_millis(520))
                .unwrap_or(false)
                || now_epoch_ms() < FORCE_REVEAL_UNTIL_MS.load(Ordering::Relaxed);

            // Actually throttle Win32 fullscreen & EnumWindows overlap checks to every ~200ms
            if tick % 6 == 1 {
                cached_fullscreen = if AUTO_HIDE_FULLSCREEN.load(Ordering::Relaxed) {
                    #[cfg(windows)]
                    {
                        is_other_app_fullscreen(&window)
                    }
                    #[cfg(not(windows))]
                    {
                        false
                    }
                } else {
                    false
                };

                cached_overlapped = if SMART_AUTO_HIDE.load(Ordering::Relaxed)
                    && !cached_fullscreen
                    && !modal_panel_open
                    && !at_bottom_edge
                    && !within_grace
                {
                    #[cfg(windows)]
                    {
                        is_dock_overlapped(&window, bounds.dock_w, bounds.dock_h)
                    }
                    #[cfg(not(windows))]
                    {
                        false
                    }
                } else {
                    false
                };
            }

            let should_show = if cached_fullscreen {
                false
            } else if modal_panel_open || !SMART_AUTO_HIDE.load(Ordering::Relaxed) {
                true
            } else if at_bottom_edge || within_grace {
                true
            } else {
                !cached_overlapped
            };

            if !should_show {
                hover_outside_since = None;
                if bounds.panel_is_hover {
                    if let Ok(mut b) = HIT_BOUNDS.lock() {
                        if b.panel_is_hover {
                            b.panel_open = false;
                            b.panel_is_hover = false;
                        }
                    }
                }
            } else if bounds.panel_open && bounds.panel_is_hover {
                if in_dock || in_panel {
                    hover_outside_since = None;
                } else if hover_outside_since
                    .get_or_insert_with(Instant::now)
                    .elapsed()
                    >= Duration::from_millis(220)
                {
                    if let Ok(mut b) = HIT_BOUNDS.lock() {
                        if b.panel_is_hover {
                            b.panel_open = false;
                            b.panel_is_hover = false;
                        }
                    }
                    let _ = app.emit("dock-clear-hover", ());
                    hover_outside_since = None;
                }
            } else {
                hover_outside_since = None;
            }

            let inside_now = should_show && (in_dock || in_panel);
            near_bottom_zone = ly >= (win_h - bounds.dock_h - 90.0).max(0.0) || bounds.panel_open;
            if was_inside_dock && !inside_now && !modal_panel_open {
                let _ = app.emit("dock-clear-hover", ());
            }
            was_inside_dock = inside_now;

            mem_optimizer.on_tick(
                &window,
                inside_now || bounds.panel_open || within_grace || LAUNCHER_OPEN.load(Ordering::Relaxed),
            );

            if tick % 40 == 0 && !bounds.panel_open && !LAUNCHER_OPEN.load(Ordering::Relaxed) {
                tauri::async_runtime::spawn(crate::antigravity::reap_idle_agy_worker());
            }

            if last_visible != Some(should_show) {
                last_visible = Some(should_show);
                let _ = app.emit("dock-visibility", should_show);
                if should_show {
                    reinforce_topmost(&window);
                }
            } else if should_show && tick % 45 == 0 {
                reinforce_topmost(&window);
            }

            let capture_mouse = inside_now;
            enforce_click_through(&window, !capture_mouse);
        }
    });
}

/// Sets up the system tray icon with safe taskbar restoration controls.
pub fn setup_tray(app: &AppHandle) -> tauri::Result<()> {
    let toggle_i = MenuItem::with_id(app, "toggle", "Mostrar / Ocultar Harbor", true, None::<&str>)?;
    let restore_tb = MenuItem::with_id(
        app,
        "restore_taskbar",
        "Restaurar barra de Windows",
        true,
        None::<&str>,
    )?;
    let hide_tb = MenuItem::with_id(
        app,
        "hide_taskbar",
        "Ocultar barra de Windows",
        true,
        None::<&str>,
    )?;
    let recenter_i = MenuItem::with_id(app, "recenter", "Recolocar abajo", true, None::<&str>)?;
    let quit_i = MenuItem::with_id(app, "quit", "Salir de Harbor", true, None::<&str>)?;

    let menu = Menu::with_items(
        app,
        &[&toggle_i, &restore_tb, &hide_tb, &recenter_i, &quit_i],
    )?;

    let mut builder = TrayIconBuilder::new()
        .menu(&menu)
        .tooltip("Harbor")
        .on_menu_event(|app, event| match event.id.as_ref() {
            "toggle" => {
                if let Some(win) = app.get_webview_window("main") {
                    if win.is_visible().unwrap_or(true) {
                        let _ = win.hide();
                    } else {
                        let _ = win.show();
                        let _ = win.set_focus();
                    }
                }
            }
            "restore_taskbar" => {
                crate::taskbar::restore_native_taskbar();
                let _ = app.emit("native-taskbar-changed", false);
            }
            "hide_taskbar" => {
                crate::taskbar::set_hidden(true);
                let _ = app.emit("native-taskbar-changed", true);
            }
            "recenter" => {
                if let Some(win) = app.get_webview_window("main") {
                    position_bottom_center(&win);
                    let _ = win.show();
                }
            }
            "quit" => {
                crate::watchdog::mark_clean_exit();
                crate::taskbar::restore_native_taskbar();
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

#[tauri::command]
pub fn set_launcher_open(open: bool) {
    LAUNCHER_OPEN.store(open, Ordering::Relaxed);
}

#[tauri::command]
pub fn restore_prev_focus() {
    restore_previous_focus();
}

#[tauri::command]
pub fn update_hit_bounds(
    window: WebviewWindow,
    dock_w: f64,
    dock_h: f64,
    panel_open: bool,
    panel_is_hover: Option<bool>,
    panel_w: f64,
    panel_h: f64,
    panel_offset_x: f64,
    focus_window: bool,
) {
    if let Ok(mut b) = HIT_BOUNDS.lock() {
        b.dock_w = dock_w.max(120.0);
        b.dock_h = dock_h.max(48.0);
        b.panel_open = panel_open;
        b.panel_is_hover = panel_open && panel_is_hover.unwrap_or(false);
        b.panel_w = panel_w;
        b.panel_h = panel_h;
        b.panel_offset_x = panel_offset_x;
    }
    if focus_window {
        force_focus_overlay(&window);
    }
}

#[tauri::command]
pub fn set_smart_auto_hide(enabled: bool) {
    SMART_AUTO_HIDE.store(enabled, Ordering::Relaxed);
}

#[tauri::command]
pub fn set_auto_hide_fullscreen(enabled: bool) {
    AUTO_HIDE_FULLSCREEN.store(enabled, Ordering::Relaxed);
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
        let name = to_wide("Harbor");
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
        let name = to_wide("Harbor");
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
