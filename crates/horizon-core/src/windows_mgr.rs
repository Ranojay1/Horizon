use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HideMode {
    #[default]
    None,
    Maximized,
    Fullscreen,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct WindowItem {
    pub hwnd: isize,
    pub title: String,
    pub pid: u32,
    pub exe_path: String,
    pub launch_path: String,
    pub app_id: String,
    pub app_name: String,
    pub icon_key: String,
    pub is_focused: bool,
    pub is_minimized: bool,
    pub is_maximized: bool,
}

#[cfg(windows)]
mod win_impl {
    use super::{HideMode, WindowItem};
    use crate::icons;
    use std::os::windows::process::CommandExt;
    use windows::Win32::Foundation::{BOOL, CloseHandle, HWND, LPARAM, RECT, WPARAM};
    use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
    };
    use windows::Win32::System::Threading::{
        AttachThreadInput, GetCurrentThreadId, OpenProcess, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE, QueryFullProcessImageNameW,
        TerminateProcess,
    };
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput, VIRTUAL_KEY,
        VK_LWIN,
    };
    use windows::Win32::UI::Shell::{
        QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        ASFW_ANY, AllowSetForegroundWindow, BringWindowToTop, EnumChildWindows, EnumWindows,
        GW_OWNER, GWL_EXSTYLE, GWL_STYLE, GetClassNameW, GetForegroundWindow, GetWindow,
        GetWindowLongW, GetWindowRect, GetWindowTextLengthW, GetWindowTextW,
        GetWindowThreadProcessId, IsHungAppWindow, IsIconic, IsWindowVisible, IsZoomed,
        PostMessageW, SW_MINIMIZE, SW_RESTORE, SW_SHOW, SetForegroundWindow, ShowWindowAsync,
        SwitchToThisWindow, WM_CLOSE, WS_CAPTION, WS_EX_APPWINDOW, WS_EX_NOACTIVATE,
        WS_EX_TOOLWINDOW, WS_THICKFRAME,
    };
    use windows::core::PWSTR;

    const DETACHED_FLAGS: u32 = 0x0000_0008 | 0x0000_0200 | 0x0800_0000;

    fn exe_path_for_pid(pid: u32) -> Option<String> {
        if pid == 0 {
            return None;
        }
        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
            let mut buf = [0u16; 1024];
            let mut size = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(
                handle,
                PROCESS_NAME_WIN32,
                PWSTR(buf.as_mut_ptr()),
                &mut size,
            )
            .is_ok();
            let _ = CloseHandle(handle);
            if ok && size > 0 {
                Some(String::from_utf16_lossy(&buf[..size as usize]))
            } else {
                None
            }
        }
    }

    fn pretty_app_name(exe_path: &str, title: &str) -> String {
        let lower = exe_path.to_ascii_lowercase();
        for (suffix, label) in [
            ("explorer.exe", "Explorador"),
            ("msedge.exe", "Edge"),
            ("chrome.exe", "Chrome"),
            ("firefox.exe", "Firefox"),
            ("brave.exe", "Brave"),
            ("code.exe", "VS Code"),
            ("windowsterminal.exe", "Terminal"),
            ("spotify.exe", "Spotify"),
            ("discord.exe", "Discord"),
            ("vesktop.exe", "Vesktop"),
            ("notepad.exe", "Bloc de notas"),
            ("calc.exe", "Calculadora"),
            ("calculatorapp.exe", "Calculadora"),
            ("steam.exe", "Steam"),
        ] {
            if lower.ends_with(suffix) {
                return label.to_string();
            }
        }
        if let Some(stem) = std::path::Path::new(exe_path)
            .file_stem()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
        {
            let mut chars = stem.chars();
            return match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => stem.to_string(),
            };
        }
        title.chars().take(24).collect()
    }

    struct UwpChildSearch {
        host_pid: u32,
        real_pid: Option<u32>,
    }

    unsafe extern "system" fn enum_uwp_child_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        unsafe {
            let state = &mut *(lparam.0 as *mut UwpChildSearch);
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid != 0 && pid != state.host_pid {
                state.real_pid = Some(pid);
                return BOOL(0);
            }
            BOOL(1)
        }
    }

    fn resolve_uwp_child_pid(hwnd: HWND, host_pid: u32) -> Option<u32> {
        let mut search = UwpChildSearch {
            host_pid,
            real_pid: None,
        };
        unsafe {
            let _ = EnumChildWindows(
                hwnd,
                Some(enum_uwp_child_cb),
                LPARAM(&mut search as *mut UwpChildSearch as isize),
            );
        }
        search.real_pid
    }

    struct EnumContext {
        own_pid: u32,
        fg_hwnd: isize,
        items: Vec<WindowItem>,
    }

    unsafe extern "system" fn enum_windows_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        unsafe {
            let ctx = &mut *(lparam.0 as *mut EnumContext);
            if !IsWindowVisible(hwnd).as_bool() {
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

            let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
            let is_app_window = (ex_style & WS_EX_APPWINDOW.0) != 0;
            let is_tool_window = (ex_style & WS_EX_TOOLWINDOW.0) != 0;
            let is_no_activate = (ex_style & WS_EX_NOACTIVATE.0) != 0;
            if (is_tool_window || is_no_activate) && !is_app_window {
                return BOOL(1);
            }
            if !is_app_window
                && let Ok(owner) = GetWindow(hwnd, GW_OWNER)
                && !owner.0.is_null()
            {
                return BOOL(1);
            }

            let title_len = GetWindowTextLengthW(hwnd);
            if title_len <= 0 {
                return BOOL(1);
            }
            let mut title_buf = vec![0u16; (title_len + 1) as usize];
            let copied = GetWindowTextW(hwnd, &mut title_buf);
            if copied <= 0 {
                return BOOL(1);
            }
            let title = String::from_utf16_lossy(&title_buf[..copied as usize])
                .trim()
                .to_string();
            if title.is_empty() {
                return BOOL(1);
            }

            let mut class_buf = [0u16; 128];
            let class_len = GetClassNameW(hwnd, &mut class_buf);
            if class_len > 0 {
                let class_name = String::from_utf16_lossy(&class_buf[..class_len as usize]);
                if matches!(
                    class_name.as_str(),
                    "Progman"
                        | "WorkerW"
                        | "Shell_TrayWnd"
                        | "Shell_SecondaryTrayWnd"
                        | "Windows.UI.Core.CoreWindow"
                        | "ApplicationManager_ImmersiveShellWindow"
                        | "MultitaskingViewFrame"
                        | "ForegroundStaging"
                        | "TaskListThumbnailWnd"
                ) {
                    return BOOL(1);
                }
            }

            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == 0 || pid == ctx.own_pid {
                return BOOL(1);
            }

            let mut exe_path = exe_path_for_pid(pid).unwrap_or_default();
            let exe_lower = exe_path.to_ascii_lowercase();
            if exe_lower.ends_with("horizon.exe")
                || exe_lower.ends_with("zenith.exe")
                || exe_lower.ends_with("harbor.exe")
            {
                return BOOL(1);
            }

            if exe_lower.ends_with("applicationframehost.exe")
                && let Some(child_pid) = resolve_uwp_child_pid(hwnd, pid)
                && let Some(child_exe) = exe_path_for_pid(child_pid)
            {
                pid = child_pid;
                exe_path = child_exe;
            }

            let app_name = pretty_app_name(&exe_path, &title);
            let app_id = if !exe_path.is_empty()
                && !exe_path
                    .to_ascii_lowercase()
                    .ends_with("applicationframehost.exe")
            {
                exe_path.to_ascii_lowercase()
            } else {
                format!("uwp:{}", app_name.to_ascii_lowercase())
            };

            let hwnd_val = hwnd.0 as isize;
            // Warm native GPU-ready BGRA bitmap cache (zero PNG/base64)
            let _ = icons::get_icon_for_window(hwnd_val, pid, &exe_path, &app_id);

            let launch_path = if let Some(aumid) = icons::get_aumid_for_pid(pid) {
                format!("shell:AppsFolder\\{}", aumid)
            } else {
                exe_path.clone()
            };

            ctx.items.push(WindowItem {
                hwnd: hwnd_val,
                title,
                pid,
                exe_path,
                launch_path,
                icon_key: app_id.clone(),
                app_id,
                app_name,
                is_focused: hwnd_val == ctx.fg_hwnd,
                is_minimized: IsIconic(hwnd).as_bool(),
                is_maximized: IsZoomed(hwnd).as_bool(),
            });
            BOOL(1)
        }
    }

    pub fn list_open_windows() -> Vec<WindowItem> {
        let fg_hwnd = unsafe { GetForegroundWindow().0 as isize };
        let mut ctx = EnumContext {
            own_pid: std::process::id(),
            fg_hwnd,
            items: Vec::new(),
        };
        unsafe {
            let _ = EnumWindows(
                Some(enum_windows_cb),
                LPARAM(&mut ctx as *mut EnumContext as isize),
            );
        }
        ctx.items
    }

    struct OverlapCheck {
        own_pid: u32,
        own_monitor: windows::Win32::Graphics::Gdi::HMONITOR,
        dock_left: i32,
        dock_right: i32,
        dock_top: i32,
        overlaps: bool,
    }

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
                if w > 80
                    && h > 80
                    && rect.bottom > st.dock_top
                    && rect.right > st.dock_left
                    && rect.left < st.dock_right
                {
                    st.overlaps = true;
                    return BOOL(0);
                }
            }

            BOOL(1)
        }
    }

    pub fn detect_hide_mode_on_monitor(own_hwnd_val: isize) -> HideMode {
        let own_hwnd = HWND(own_hwnd_val as *mut core::ffi::c_void);
        let own_pid = std::process::id();
        unsafe {
            if let Ok(state) = SHQueryUserNotificationState()
                && (state == QUNS_RUNNING_D3D_FULL_SCREEN || state == QUNS_PRESENTATION_MODE)
            {
                return HideMode::Fullscreen;
            }

            let fg = GetForegroundWindow();
            if fg.0.is_null() || fg == own_hwnd {
                return HideMode::None;
            }

            let mut fg_pid = 0u32;
            GetWindowThreadProcessId(fg, Some(&mut fg_pid));
            if fg_pid == 0 || fg_pid == own_pid {
                return HideMode::None;
            }

            let mut class_buf = [0u16; 64];
            let len = GetClassNameW(fg, &mut class_buf);
            if len > 0 {
                let class = String::from_utf16_lossy(&class_buf[..len as usize]);
                if matches!(
                    class.as_str(),
                    "Progman"
                        | "WorkerW"
                        | "Shell_TrayWnd"
                        | "Shell_SecondaryTrayWnd"
                        | "Windows.UI.Core.CoreWindow"
                ) {
                    return HideMode::None;
                }
            }

            let own_mon = MonitorFromWindow(own_hwnd, MONITOR_DEFAULTTONEAREST);
            let fg_mon = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
            if own_mon != fg_mon {
                return HideMode::None;
            }

            let mut wr = RECT::default();
            if GetWindowRect(fg, &mut wr).is_err() {
                return HideMode::None;
            }
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if !GetMonitorInfoW(own_mon, &mut mi).as_bool() {
                return HideMode::None;
            }
            let mr = mi.rcMonitor;
            let zoomed = IsZoomed(fg).as_bool();
            let style = GetWindowLongW(fg, GWL_STYLE) as u32;
            let borderless = (style & WS_CAPTION.0) == 0 && (style & WS_THICKFRAME.0) == 0;
            let covers_monitor = wr.left <= mr.left
                && wr.top <= mr.top
                && wr.right >= mr.right
                && wr.bottom >= mr.bottom;

            if covers_monitor && (borderless || !zoomed) {
                HideMode::Fullscreen
            } else if zoomed {
                HideMode::Maximized
            } else {
                HideMode::None
            }
        }
    }

    pub fn check_dock_overlapped(
        own_hwnd_val: isize,
        dock_w_logical: f32,
        dock_h_logical: f32,
        dpi_scale: f32,
    ) -> bool {
        let own_hwnd = HWND(own_hwnd_val as *mut core::ffi::c_void);
        let scale = dpi_scale.clamp(0.5, 4.0);
        unsafe {
            let own_mon = MonitorFromWindow(own_hwnd, MONITOR_DEFAULTTONEAREST);
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if !GetMonitorInfoW(own_mon, &mut mi).as_bool() {
                return false;
            }
            let mr = mi.rcMonitor;
            let center_x = (mr.left + mr.right) / 2;
            let half_w = ((dock_w_logical.max(200.0) * scale) * 0.5).round() as i32;
            let dock_top = mr.bottom - ((dock_h_logical.max(56.0) + 16.0) * scale).round() as i32;

            let mut check = OverlapCheck {
                own_pid: std::process::id(),
                own_monitor: own_mon,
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

    fn force_foreground(hwnd: HWND) {
        unsafe {
            let _ = AllowSetForegroundWindow(ASFW_ANY);
            let fg = GetForegroundWindow();
            let cur_tid = GetCurrentThreadId();
            let fg_tid = if !fg.0.is_null() {
                GetWindowThreadProcessId(fg, None)
            } else {
                0
            };
            let target_tid = GetWindowThreadProcessId(hwnd, None);
            let fg_safe = fg.0.is_null() || !IsHungAppWindow(fg).as_bool();
            let target_safe = !IsHungAppWindow(hwnd).as_bool();
            let a1 = fg_safe && fg_tid != 0 && fg_tid != cur_tid;
            let a2 = target_safe && target_tid != 0 && target_tid != cur_tid && target_tid != fg_tid;
            if a1 {
                let _ = AttachThreadInput(cur_tid, fg_tid, true);
            }
            if a2 {
                let _ = AttachThreadInput(cur_tid, target_tid, true);
            }
            let _ = BringWindowToTop(hwnd);
            let _ = SetForegroundWindow(hwnd);
            if a2 {
                let _ = AttachThreadInput(cur_tid, target_tid, false);
            }
            if a1 {
                let _ = AttachThreadInput(cur_tid, fg_tid, false);
            }
            if GetForegroundWindow().0 != hwnd.0 {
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
                SwitchToThisWindow(hwnd, true);
            }
        }
    }

    fn window_class_name(hwnd: HWND) -> String {
        let mut buf = [0u16; 128];
        let len = unsafe { GetClassNameW(hwnd, &mut buf) };
        if len > 0 {
            String::from_utf16_lossy(&buf[..len as usize])
        } else {
            String::new()
        }
    }

    fn try_shell_reopen_elevated(hwnd: HWND) {
        let class = window_class_name(hwnd);
        if class == "TaskManagerWindow" {
            let _ = shell_execute("open", "taskmgr.exe", None);
            return;
        }
        let mut pid = 0u32;
        unsafe {
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
        }
        if let Some(exe) = exe_path_for_pid(pid) {
            let _ = shell_execute("open", &exe, None);
        }
    }

    fn restore_and_focus_window(hwnd: HWND) {
        unsafe {
            let was_iconic = IsIconic(hwnd).as_bool();
            if was_iconic {
                let _ = ShowWindowAsync(hwnd, SW_RESTORE);
                SwitchToThisWindow(hwnd, true);
                force_foreground(hwnd);
                if IsIconic(hwnd).as_bool() {
                    try_shell_reopen_elevated(hwnd);
                }
            } else {
                let _ = ShowWindowAsync(hwnd, SW_SHOW);
                force_foreground(hwnd);
                if GetForegroundWindow().0 != hwnd.0
                    && window_class_name(hwnd) == "TaskManagerWindow"
                {
                    let _ = shell_execute("open", "taskmgr.exe", None);
                }
            }
        }
    }

    pub fn focus_or_toggle(hwnd_val: isize) {
        let hwnd = HWND(hwnd_val as *mut core::ffi::c_void);
        unsafe {
            let fg = GetForegroundWindow();
            if fg == hwnd && !IsIconic(hwnd).as_bool() {
                let _ = ShowWindowAsync(hwnd, SW_MINIMIZE);
            } else {
                restore_and_focus_window(hwnd);
            }
        }
    }

    pub fn focus_only(hwnd_val: isize) {
        let hwnd = HWND(hwnd_val as *mut core::ffi::c_void);
        restore_and_focus_window(hwnd);
    }

    pub fn close_win(hwnd_val: isize) {
        let hwnd = HWND(hwnd_val as *mut core::ffi::c_void);
        unsafe {
            let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }

    pub fn kill_pids(pids: &[u32]) {
        let own = std::process::id();
        for &pid in pids {
            if pid == 0 || pid == own {
                continue;
            }
            unsafe {
                if let Ok(handle) = OpenProcess(PROCESS_TERMINATE, false, pid) {
                    let _ = TerminateProcess(handle, 1);
                    let _ = CloseHandle(handle);
                }
            }
        }
    }

    fn shell_execute(verb: &str, target: &str, work_dir: Option<&str>) -> bool {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        use windows::core::PCWSTR;

        let op_w: Vec<u16> = OsStr::new(verb)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let target_w: Vec<u16> = OsStr::new(target)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let dir_w: Option<Vec<u16>> = work_dir.map(|d| {
            OsStr::new(d)
                .encode_wide()
                .chain(std::iter::once(0))
                .collect()
        });
        unsafe {
            let res = ShellExecuteW(
                HWND::default(),
                PCWSTR(op_w.as_ptr()),
                PCWSTR(target_w.as_ptr()),
                PCWSTR::null(),
                dir_w
                    .as_ref()
                    .map(|v| PCWSTR(v.as_ptr()))
                    .unwrap_or(PCWSTR::null()),
                SW_SHOWNORMAL,
            );
            (res.0 as isize) > 32
        }
    }

    pub fn launch_target(target: &str, as_admin: bool) -> Result<(), String> {
        let trimmed = target.trim();
        if trimmed.is_empty() {
            return Err("Ruta vacía".to_string());
        }
        let lower = trimmed.to_ascii_lowercase();
        let home_dir = std::env::var("USERPROFILE")
            .ok()
            .filter(|p| std::path::Path::new(p).is_dir());
        let verb = if as_admin
            && !lower.starts_with("http://")
            && !lower.starts_with("https://")
            && !lower.ends_with(".url")
        {
            "runas"
        } else {
            "open"
        };
        if shell_execute(verb, trimmed, home_dir.as_deref()) {
            return Ok(());
        }
        if !as_admin && lower.starts_with("shell:") {
            std::process::Command::new("explorer.exe")
                .arg(trimmed)
                .creation_flags(DETACHED_FLAGS)
                .spawn()
                .map_err(|e| e.to_string())?;
            return Ok(());
        }
        Err(format!("No se pudo abrir: {}", trimmed))
    }

    pub fn send_win_d() {
        unsafe {
            let key_d = VIRTUAL_KEY(0x44);
            let inputs = [
                INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 {
                        ki: KEYBDINPUT {
                            wVk: VK_LWIN,
                            ..Default::default()
                        },
                    },
                },
                INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 {
                        ki: KEYBDINPUT {
                            wVk: key_d,
                            ..Default::default()
                        },
                    },
                },
                INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 {
                        ki: KEYBDINPUT {
                            wVk: key_d,
                            dwFlags: KEYEVENTF_KEYUP,
                            ..Default::default()
                        },
                    },
                },
                INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 {
                        ki: KEYBDINPUT {
                            wVk: VK_LWIN,
                            dwFlags: KEYEVENTF_KEYUP,
                            ..Default::default()
                        },
                    },
                },
            ];
            let _ = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
        }
    }
}

pub fn get_open_windows() -> Vec<WindowItem> {
    #[cfg(windows)]
    {
        win_impl::list_open_windows()
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

pub fn detect_hide_mode(own_hwnd: isize) -> HideMode {
    #[cfg(windows)]
    {
        win_impl::detect_hide_mode_on_monitor(own_hwnd)
    }
    #[cfg(not(windows))]
    {
        let _ = own_hwnd;
        HideMode::None
    }
}

pub fn is_dock_overlapped(
    own_hwnd: isize,
    dock_w_logical: f32,
    dock_h_logical: f32,
    dpi_scale: f32,
) -> bool {
    #[cfg(windows)]
    {
        win_impl::check_dock_overlapped(own_hwnd, dock_w_logical, dock_h_logical, dpi_scale)
    }
    #[cfg(not(windows))]
    {
        let _ = (own_hwnd, dock_w_logical, dock_h_logical, dpi_scale);
        false
    }
}

pub fn is_foreground_fullscreen(own_hwnd: isize) -> bool {
    detect_hide_mode(own_hwnd) == HideMode::Fullscreen
}

pub fn focus_or_toggle_window(hwnd: isize) {
    #[cfg(windows)]
    win_impl::focus_or_toggle(hwnd);
    #[cfg(not(windows))]
    let _ = hwnd;
}

pub fn focus_window(hwnd: isize) {
    #[cfg(windows)]
    win_impl::focus_only(hwnd);
    #[cfg(not(windows))]
    let _ = hwnd;
}

pub fn close_window(hwnd: isize) {
    #[cfg(windows)]
    win_impl::close_win(hwnd);
    #[cfg(not(windows))]
    let _ = hwnd;
}

pub fn kill_processes(pids: &[u32]) {
    #[cfg(windows)]
    win_impl::kill_pids(pids);
    #[cfg(not(windows))]
    let _ = pids;
}

pub fn launch_app(path: &str, as_admin: bool) -> Result<(), String> {
    #[cfg(windows)]
    {
        win_impl::launch_target(path, as_admin)
    }
    #[cfg(not(windows))]
    {
        let _ = (path, as_admin);
        Ok(())
    }
}

pub fn toggle_show_desktop() {
    #[cfg(windows)]
    win_impl::send_win_d();
}

pub fn minimize_window(hwnd_val: isize) {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{SW_MINIMIZE, ShowWindowAsync};
        let _ = ShowWindowAsync(HWND(hwnd_val as *mut core::ffi::c_void), SW_MINIMIZE);
    }
    #[cfg(not(windows))]
    let _ = hwnd_val;
}

pub fn open_file_location(path: &str) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use std::path::Path;
        const DETACHED: u32 = 0x0000_0008 | 0x0000_0200 | 0x0800_0000;
        let raw = path.trim().trim_matches('"').trim();
        if raw.is_empty() || raw.to_ascii_lowercase().starts_with("shell:") {
            return;
        }
        let stripped = raw.strip_prefix(r"\\?\").unwrap_or(raw);
        let clean = stripped.replace('/', "\\");
        let p = Path::new(&clean);
        if p.exists() {
            let _ = std::process::Command::new("explorer.exe")
                .raw_arg(format!("/select,\"{}\"", clean))
                .creation_flags(DETACHED)
                .spawn();
        } else if let Some(parent) = p.parent()
            && parent.exists()
            && let Some(parent_str) = parent.to_str()
        {
            let _ = win_impl::launch_target(parent_str, false);
        }
    }
    #[cfg(not(windows))]
    let _ = path;
}
