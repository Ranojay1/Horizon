use crate::geom::Point;
use std::collections::VecDeque;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput, TME_LEAVE,
    TRACKMOUSEEVENT, TrackMouseEvent, VIRTUAL_KEY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    ASFW_ANY, AllowSetForegroundWindow, BringWindowToTop, CreateWindowExW, DefWindowProcW,
    DispatchMessageW, GWL_EXSTYLE, GetCursorPos, GetForegroundWindow, GetWindowLongW,
    GetWindowThreadProcessId, HWND_TOPMOST, IDC_ARROW, LoadCursorW, MSG, PM_REMOVE, PeekMessageW,
    RegisterClassW, SW_HIDE, SW_SHOWNOACTIVATE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SWP_NOZORDER, SetForegroundWindow, SetWindowLongW, SetWindowPos, ShowWindow,
    TranslateMessage, WM_ACTIVATE, WM_CHAR, WM_COMMAND, WM_DISPLAYCHANGE, WM_DPICHANGED,
    WM_DROPFILES, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONUP, WM_MOUSEMOVE,
    WM_MOUSEWHEEL, WM_RBUTTONUP, WNDCLASSW, WS_EX_APPWINDOW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::PCWSTR;

const WM_MOUSELEAVE: u32 = 0x02A3;
pub const WM_TRAY_CALLBACK: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 42;

#[derive(Debug, Clone)]
pub enum WindowEvent {
    MouseMove(Point),
    MouseLeave,
    MouseDown(Point),
    MouseUp(Point),
    RightUp(Point),
    MiddleUp(Point),
    MouseWheel(f32),
    DropFiles(Vec<String>),
    Char(char),
    KeyDown(u32),
    FocusLost,
    DpiChanged(f32),
    DisplayChanged,
    TrayCallback(u32),
    TrayCommand(u16),
}

static EVENT_QUEUE: OnceLock<Mutex<VecDeque<(isize, WindowEvent)>>> = OnceLock::new();

fn event_queue() -> &'static Mutex<VecDeque<(isize, WindowEvent)>> {
    EVENT_QUEUE.get_or_init(|| Mutex::new(VecDeque::new()))
}

fn push_event(hwnd: HWND, ev: WindowEvent) {
    event_queue()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push_back((hwnd.0 as isize, ev));
}

pub fn drain_events() -> Vec<(isize, WindowEvent)> {
    let mut q = event_queue().lock().unwrap_or_else(|e| e.into_inner());
    q.drain(..).collect()
}

pub fn enable_per_monitor_dpi_v2() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

fn unpack_point(lparam: LPARAM, dpi_scale: f32) -> Point {
    let x = (lparam.0 & 0xFFFF) as i16 as f32;
    let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
    let s = dpi_scale.max(0.5);
    Point { x: x / s, y: y / s }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let dpi_scale = unsafe {
        let dpi = GetDpiForWindow(hwnd);
        if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 }
    };

    match msg {
        WM_MOUSEMOVE => {
            let mut tme = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            unsafe {
                let _ = TrackMouseEvent(&mut tme);
            }
            push_event(hwnd, WindowEvent::MouseMove(unpack_point(lparam, dpi_scale)));
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            push_event(hwnd, WindowEvent::MouseLeave);
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            push_event(hwnd, WindowEvent::MouseDown(unpack_point(lparam, dpi_scale)));
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            push_event(hwnd, WindowEvent::MouseUp(unpack_point(lparam, dpi_scale)));
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            push_event(hwnd, WindowEvent::RightUp(unpack_point(lparam, dpi_scale)));
            LRESULT(0)
        }
        WM_MBUTTONUP => {
            push_event(hwnd, WindowEvent::MiddleUp(unpack_point(lparam, dpi_scale)));
            LRESULT(0)
        }
        WM_DROPFILES => {
            use windows::Win32::UI::Shell::{DragFinish, DragQueryFileW, HDROP};
            let hdrop = HDROP(wparam.0 as *mut core::ffi::c_void);
            let mut paths = Vec::new();
            unsafe {
                let count = DragQueryFileW(hdrop, 0xFFFF_FFFF, None);
                for i in 0..count.min(64) {
                    let len = DragQueryFileW(hdrop, i, None);
                    if len == 0 {
                        continue;
                    }
                    let mut buf = vec![0u16; (len + 1) as usize];
                    let copied = DragQueryFileW(hdrop, i, Some(&mut buf));
                    if copied > 0 {
                        paths.push(String::from_utf16_lossy(&buf[..copied as usize]));
                    }
                }
                DragFinish(hdrop);
            }
            if !paths.is_empty() {
                push_event(hwnd, WindowEvent::DropFiles(paths));
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16 as f32 / 120.0;
            push_event(hwnd, WindowEvent::MouseWheel(delta));
            LRESULT(0)
        }
        WM_CHAR => {
            if let Some(ch) = char::from_u32(wparam.0 as u32) {
                push_event(hwnd, WindowEvent::Char(ch));
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            push_event(hwnd, WindowEvent::KeyDown(wparam.0 as u32));
            LRESULT(0)
        }
        WM_ACTIVATE => {
            if (wparam.0 & 0xFFFF) == 0 {
                push_event(hwnd, WindowEvent::FocusLost);
            }
            LRESULT(0)
        }
        WM_DPICHANGED => {
            let new_dpi = (wparam.0 & 0xFFFF) as u16;
            let scale = if new_dpi == 0 {
                1.0
            } else {
                new_dpi as f32 / 96.0
            };
            push_event(hwnd, WindowEvent::DpiChanged(scale));
            LRESULT(0)
        }
        WM_DISPLAYCHANGE => {
            push_event(hwnd, WindowEvent::DisplayChanged);
            LRESULT(0)
        }
        WM_TRAY_CALLBACK => {
            push_event(hwnd, WindowEvent::TrayCallback(lparam.0 as u32));
            LRESULT(0)
        }
        WM_COMMAND => {
            let id = (wparam.0 & 0xFFFF) as u16;
            push_event(hwnd, WindowEvent::TrayCommand(id));
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

pub fn register_overlay_class(class_name: &str) -> Result<(), String> {
    let class_w = to_wide(class_name);
    unsafe {
        let hinstance = GetModuleHandleW(None).map_err(|e| e.to_string())?;
        let cursor = LoadCursorW(None, IDC_ARROW).ok();
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wnd_proc),
            hInstance: hinstance.into(),
            lpszClassName: PCWSTR(class_w.as_ptr()),
            hCursor: cursor.unwrap_or_default(),
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);
    }
    Ok(())
}

pub struct OverlayWindow {
    pub hwnd: HWND,
    pub width_px: u32,
    pub height_px: u32,
    pub dpi_scale: f32,
    click_through: bool,
    activatable: bool,
}

impl OverlayWindow {
    pub fn create(
        class_name: &str,
        title: &str,
        x_px: i32,
        y_px: i32,
        width_px: u32,
        height_px: u32,
    ) -> Result<Self, String> {
        let class_w = to_wide(class_name);
        let title_w = to_wide(title);
        unsafe {
            let hinstance = GetModuleHandleW(None).map_err(|e| e.to_string())?;
            let ex_style = WS_EX_NOREDIRECTIONBITMAP
                | WS_EX_TOOLWINDOW
                | WS_EX_TOPMOST
                | WS_EX_NOACTIVATE;
            let hwnd = CreateWindowExW(
                ex_style,
                PCWSTR(class_w.as_ptr()),
                PCWSTR(title_w.as_ptr()),
                WS_POPUP,
                x_px,
                y_px,
                width_px as i32,
                height_px as i32,
                None,
                None,
                hinstance,
                None,
            )
            .map_err(|e| format!("CreateWindowExW failed: {}", e))?;

            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            let dpi = GetDpiForWindow(hwnd);
            let scale = if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 };

            let mut win = Self {
                hwnd,
                width_px,
                height_px,
                dpi_scale: scale,
                click_through: false,
                activatable: false,
            };
            win.set_click_through(true);
            Ok(win)
        }
    }

    pub fn set_visible(&self, visible: bool) {
        unsafe {
            let _ = ShowWindow(self.hwnd, if visible { SW_SHOWNOACTIVATE } else { SW_HIDE });
        }
    }

    pub fn enable_drop_files(&self) {
        unsafe {
            windows::Win32::UI::Shell::DragAcceptFiles(self.hwnd, true);
        }
    }

    pub fn set_bounds(&mut self, x_px: i32, y_px: i32, width_px: u32, height_px: u32) {
        self.width_px = width_px.max(1);
        self.height_px = height_px.max(1);
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                HWND::default(),
                x_px,
                y_px,
                self.width_px as i32,
                self.height_px as i32,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            let dpi = GetDpiForWindow(self.hwnd);
            if dpi != 0 {
                self.dpi_scale = dpi as f32 / 96.0;
            }
        }
    }

    pub fn refresh_dpi(&mut self) {
        unsafe {
            let dpi = GetDpiForWindow(self.hwnd);
            if dpi != 0 {
                self.dpi_scale = dpi as f32 / 96.0;
            }
        }
    }

    pub fn reinforce_topmost(&self) {
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }

    /// Synchronizes Win32 `WS_EX_LAYERED | WS_EX_TRANSPARENT` click-through against the real OS
    /// `GWL_EXSTYLE` (never calling `SetLayeredWindowAttributes` so DirectComposition premultiplied
    /// alpha remains intact). In Win32, `WS_EX_TRANSPARENT` alone does NOT pass clicks through to
    /// other processes — `WS_EX_LAYERED` is required alongside it.
    pub fn set_click_through(&mut self, enable: bool) {
        self.click_through = enable;
        unsafe {
            let ex = GetWindowLongW(self.hwnd, GWL_EXSTYLE) as u32;
            let desired = if enable {
                (ex | WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0 | WS_EX_TOOLWINDOW.0)
                    & !WS_EX_APPWINDOW.0
            } else {
                ((ex & !(WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0)) | WS_EX_TOOLWINDOW.0)
                    & !WS_EX_APPWINDOW.0
            };
            if desired != ex {
                let _ = SetWindowLongW(self.hwnd, GWL_EXSTYLE, desired as i32);
                let _ = SetWindowPos(
                    self.hwnd,
                    HWND::default(),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
            }
        }
    }

    pub fn set_activatable(&mut self, activatable: bool) {
        if self.activatable == activatable {
            if activatable {
                self.force_focus();
            }
            return;
        }
        self.activatable = activatable;
        unsafe {
            let mut ex = GetWindowLongW(self.hwnd, GWL_EXSTYLE) as u32;
            if activatable {
                ex &= !WS_EX_NOACTIVATE.0;
            } else {
                ex |= WS_EX_NOACTIVATE.0;
            }
            let _ = SetWindowLongW(self.hwnd, GWL_EXSTYLE, ex as i32);
        }
        if activatable {
            self.force_focus();
        }
    }

    pub fn force_focus(&self) {
        unsafe {
            let _ = AllowSetForegroundWindow(ASFW_ANY);
            let fg = GetForegroundWindow();
            let cur_tid = GetCurrentThreadId();
            let fg_tid = if !fg.0.is_null() {
                GetWindowThreadProcessId(fg, None)
            } else {
                0
            };
            let attached = fg_tid != 0 && fg_tid != cur_tid;
            if attached {
                let _ = AttachThreadInput(cur_tid, fg_tid, true);
            }
            let _ = BringWindowToTop(self.hwnd);
            let _ = SetForegroundWindow(self.hwnd);
            if attached {
                let _ = AttachThreadInput(cur_tid, fg_tid, false);
            }
            if GetForegroundWindow().0 != self.hwnd.0 {
                let unlock = [INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 {
                        ki: KEYBDINPUT {
                            wVk: VIRTUAL_KEY(0xE8),
                            wScan: 0,
                            dwFlags: KEYEVENTF_KEYUP,
                            time: 0,
                            dwExtraInfo: 0x484F_525A,
                        },
                    },
                }];
                let _ = SendInput(&unlock, std::mem::size_of::<INPUT>() as i32);
                let _ = SetForegroundWindow(self.hwnd);
            }
        }
    }

    pub fn cursor_pos_logical(&self) -> Option<Point> {
        let mut pt = POINT::default();
        unsafe {
            GetCursorPos(&mut pt).ok()?;
            let mut origin = POINT::default();
            let _ = windows::Win32::Graphics::Gdi::ClientToScreen(self.hwnd, &mut origin);
            let s = self.dpi_scale.max(0.5);
            Some(Point {
                x: (pt.x - origin.x) as f32 / s,
                y: (pt.y - origin.y) as f32 / s,
            })
        }
    }
}

/// Returns `(x, y, width, height)` in physical pixels of the primary monitor.
pub fn primary_monitor_rect() -> (i32, i32, u32, u32) {
    unsafe {
        let mon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(mon, &mut info).as_bool() {
            let r = info.rcMonitor;
            (
                r.left,
                r.top,
                (r.right - r.left).max(640) as u32,
                (r.bottom - r.top).max(480) as u32,
            )
        } else {
            (0, 0, 1920, 1080)
        }
    }
}

pub fn is_ctrl_down() -> bool {
    unsafe {
        use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_CONTROL};
        (GetAsyncKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0
    }
}

pub fn is_ctrl_shift_down() -> bool {
    unsafe {
        use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_CONTROL, VK_SHIFT};
        (GetAsyncKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0
            && (GetAsyncKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0
    }
}

pub fn is_left_mouse_down() -> bool {
    unsafe {
        use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
        (GetAsyncKeyState(VK_LBUTTON.0 as i32) as u16 & 0x8000) != 0
    }
}

pub fn pump_messages() {
    let mut msg = MSG::default();
    unsafe {
        while PeekMessageW(&mut msg, HWND::default(), 0, 0, PM_REMOVE).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
