use serde::Serialize;
use tauri::{AppHandle, Emitter};

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct WindowItem {
    pub hwnd: isize,
    pub title: String,
    pub pid: u32,
    pub exe_path: String,
    pub launch_path: String,
    pub app_id: String,
    pub app_name: String,
    pub is_focused: bool,
    pub is_minimized: bool,
    pub is_maximized: bool,
    pub icon: Option<String>,
}

#[cfg(windows)]
mod win_impl {
    use super::WindowItem;
    use crate::icons;
    use std::os::windows::process::CommandExt;
    use windows::core::PWSTR;
    use windows::Win32::Foundation::{CloseHandle, BOOL, HWND, LPARAM, WPARAM};
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
    use windows::Win32::System::Threading::{
        AttachThreadInput, GetCurrentThreadId, OpenProcess, QueryFullProcessImageNameW,
        TerminateProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
        PROCESS_TERMINATE,
    };
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VIRTUAL_KEY,
        VK_LWIN,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        AllowSetForegroundWindow, BringWindowToTop, EnumChildWindows, EnumWindows,
        GetClassNameW, GetForegroundWindow, GetWindow, GetWindowLongW, GetWindowTextLengthW,
        GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible, IsZoomed,
        PostMessageW, SetForegroundWindow, ShowWindow, ASFW_ANY, GWL_EXSTYLE, GW_OWNER,
        SW_MINIMIZE, SW_RESTORE, SW_SHOW, WM_CLOSE, WS_EX_APPWINDOW, WS_EX_NOACTIVATE,
        WS_EX_TOOLWINDOW,
    };

    const DETACHED_FLAGS: u32 = 0x0000_0008 | 0x0000_0200 | 0x0800_0000; // DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW

    pub fn exe_path_for_pid(pid: u32) -> Option<String> {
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
        if lower.ends_with("explorer.exe") {
            return "Explorador".to_string();
        }
        if lower.ends_with("msedge.exe") {
            return "Edge".to_string();
        }
        if lower.ends_with("chrome.exe") {
            return "Chrome".to_string();
        }
        if lower.ends_with("firefox.exe") {
            return "Firefox".to_string();
        }
        if lower.ends_with("brave.exe") {
            return "Brave".to_string();
        }
        if lower.ends_with("code.exe") {
            return "VS Code".to_string();
        }
        if lower.ends_with("windowsterminal.exe") {
            return "Terminal".to_string();
        }
        if lower.ends_with("spotify.exe") {
            return "Spotify".to_string();
        }
        if lower.ends_with("discord.exe") {
            return "Discord".to_string();
        }
        if lower.ends_with("vesktop.exe") {
            return "Vesktop".to_string();
        }
        if lower.ends_with("antigravity.exe") {
            return "Antigravity".to_string();
        }
        if lower.contains("whatsapp") {
            return "WhatsApp".to_string();
        }
        if lower.contains("telegram") {
            return "Telegram".to_string();
        }
        if lower.ends_with("notepad.exe") {
            return "Bloc de notas".to_string();
        }
        if lower.ends_with("applicationframehost.exe") {
            return title.split(" - ").last().unwrap_or(title).to_string();
        }

        let file = exe_path.rsplit(['\\', '/']).next().unwrap_or(exe_path);
        let stem = file
            .strip_suffix(".exe")
            .or_else(|| file.strip_suffix(".EXE"))
            .unwrap_or(file);
        let stem = stem
            .strip_suffix(".Root")
            .or_else(|| stem.strip_suffix(".root"))
            .or_else(|| stem.strip_suffix(".Desktop"))
            .or_else(|| stem.strip_suffix(".desktop"))
            .unwrap_or(stem);
        if stem.is_empty() {
            return title.to_string();
        }
        let mut chars = stem.chars();
        match chars.next() {
            Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
            None => stem.to_string(),
        }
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

            // Skip cloaked UWP / virtual-desktop hidden windows
            let mut cloaked: u32 = 0;
            let cloaked_res = DwmGetWindowAttribute(
                hwnd,
                DWMWA_CLOAKED,
                &mut cloaked as *mut u32 as *mut _,
                std::mem::size_of::<u32>() as u32,
            );
            if cloaked_res.is_ok() && cloaked != 0 {
                return BOOL(1);
            }

            let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
            let is_app_window = (ex_style & WS_EX_APPWINDOW.0) != 0;
            let is_tool_window = (ex_style & WS_EX_TOOLWINDOW.0) != 0;
            let is_no_activate = (ex_style & WS_EX_NOACTIVATE.0) != 0;

            if (is_tool_window || is_no_activate) && !is_app_window {
                return BOOL(1);
            }

            if !is_app_window {
                if let Ok(owner) = GetWindow(hwnd, GW_OWNER) {
                    if !owner.0.is_null() {
                        return BOOL(1);
                    }
                }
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

            // Ignore system desktop/shell/overlay classes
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

            // Ignore our sister HUD Zenith (and legacy freeNusa / freeDock)
            let lower_title = title.to_ascii_lowercase();
            if matches!(lower_title.as_str(), "zenith" | "harbor" | "freenusa" | "freedock") {
                return BOOL(1);
            }

            let mut exe_path = exe_path_for_pid(pid).unwrap_or_default();
            let exe_lower = exe_path.to_ascii_lowercase();
            if exe_lower.ends_with("zenith.exe")
                || exe_lower.ends_with("harbor.exe")
                || exe_lower.ends_with("freenusa.exe")
                || exe_lower.ends_with("freedock.exe")
            {
                return BOOL(1);
            }

            // Resolve real UWP process when hosted inside ApplicationFrameHost.exe
            if exe_lower.ends_with("applicationframehost.exe") {
                if let Some(child_pid) = resolve_uwp_child_pid(hwnd, pid) {
                    if let Some(child_exe) = exe_path_for_pid(child_pid) {
                        pid = child_pid;
                        exe_path = child_exe;
                    }
                }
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
            let icon = icons::get_icon_for_window(hwnd_val, pid, &exe_path, &app_id);

            // Packaged UWP/MSIX apps cannot be launched directly via WindowsApps\*.exe;
            // they must be launched via `shell:AppsFolder\<AUMID>`.
            let launch_path = if let Some(aumid) = icons::get_aumid_for_pid(pid) {
                format!("shell:AppsFolder\\{}", aumid)
            } else if let Some(stable) = resolve_stable_versioned_exe(&exe_path) {
                stable
            } else {
                exe_path.clone()
            };

            ctx.items.push(WindowItem {
                hwnd: hwnd_val,
                title,
                pid,
                exe_path,
                launch_path,
                app_id,
                app_name,
                is_focused: hwnd_val == ctx.fg_hwnd,
                is_minimized: IsIconic(hwnd).as_bool(),
                is_maximized: IsZoomed(hwnd).as_bool(),
                icon,
            });

            BOOL(1)
        }
    }

    static LAST_EXTERNAL_FG: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

    pub fn list_open_windows() -> Vec<WindowItem> {
        unsafe {
            let own_pid = std::process::id();
            let fg = GetForegroundWindow();
            if !fg.0.is_null() {
                let mut fg_pid = 0u32;
                GetWindowThreadProcessId(fg, Some(&mut fg_pid));
                if fg_pid != 0 && fg_pid != own_pid {
                    LAST_EXTERNAL_FG.store(fg.0 as isize, std::sync::atomic::Ordering::Relaxed);
                }
            }
            let mut ctx = EnumContext {
                own_pid,
                fg_hwnd: fg.0 as isize,
                items: Vec::new(),
            };
            let _ = EnumWindows(
                Some(enum_windows_cb),
                LPARAM(&mut ctx as *mut EnumContext as isize),
            );
            ctx.items
        }
    }

    fn force_foreground(hwnd: HWND) {
        unsafe {
            let _ = AllowSetForegroundWindow(ASFW_ANY);
            if IsIconic(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            } else {
                let _ = ShowWindow(hwnd, SW_SHOW);
            }

            let fg = GetForegroundWindow();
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

            let _ = BringWindowToTop(hwnd);
            let _ = SetForegroundWindow(hwnd);

            if target_thread != 0 && target_thread != cur_thread {
                let _ = AttachThreadInput(cur_thread, target_thread, false);
            }
            if fg_thread != 0 && fg_thread != cur_thread {
                let _ = AttachThreadInput(cur_thread, fg_thread, false);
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
            }
        }
    }

    pub fn focus_or_toggle(hwnd_val: isize) {
        let hwnd = HWND(hwnd_val as *mut _);
        unsafe {
            if IsIconic(hwnd).as_bool() {
                force_foreground(hwnd);
                LAST_EXTERNAL_FG.store(hwnd_val, std::sync::atomic::Ordering::Relaxed);
                return;
            }
            let fg = GetForegroundWindow();
            let mut fg_pid = 0u32;
            if !fg.0.is_null() {
                GetWindowThreadProcessId(fg, Some(&mut fg_pid));
            }
            let own_pid = std::process::id();
            let is_active_target = fg.0 as isize == hwnd_val
                || (fg_pid == own_pid
                    && LAST_EXTERNAL_FG.load(std::sync::atomic::Ordering::Relaxed) == hwnd_val);

            if is_active_target {
                let _ = ShowWindow(hwnd, SW_MINIMIZE);
                LAST_EXTERNAL_FG.store(0, std::sync::atomic::Ordering::Relaxed);
            } else {
                force_foreground(hwnd);
                LAST_EXTERNAL_FG.store(hwnd_val, std::sync::atomic::Ordering::Relaxed);
            }
        }
    }

    pub fn focus_only(hwnd_val: isize) {
        let hwnd = HWND(hwnd_val as *mut _);
        force_foreground(hwnd);
        LAST_EXTERNAL_FG.store(hwnd_val, std::sync::atomic::Ordering::Relaxed);
    }

    pub fn close_win(hwnd_val: isize) {
        let hwnd = HWND(hwnd_val as *mut _);
        unsafe {
            let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }

    pub fn kill_pids(pids: &[u32]) {
        let own_pid = std::process::id();
        let mut seen = std::collections::HashSet::new();
        for &pid in pids {
            if pid == 0 || pid == own_pid || !seen.insert(pid) {
                continue;
            }
            let terminated = unsafe {
                if let Ok(handle) = OpenProcess(PROCESS_TERMINATE, false, pid) {
                    let ok = TerminateProcess(handle, 1).is_ok();
                    let _ = CloseHandle(handle);
                    ok
                } else {
                    false
                }
            };
            if !terminated {
                let _ = std::process::Command::new("taskkill")
                    .args(["/F", "/T", "/PID", &pid.to_string()])
                    .creation_flags(DETACHED_FLAGS)
                    .spawn();
            }
        }
    }

    /// Resolves a `C:\Program Files\WindowsApps\<PkgDir>\...` path to `shell:AppsFolder\<AUMID>`
    /// by reading the package family name / Application Id from `AppxManifest.xml` or matching AppsFolder.
    fn resolve_windowsapps_to_shell(exe_path: &str) -> Option<String> {
        let lower = exe_path.to_ascii_lowercase();
        let file_stem = std::path::Path::new(&lower)
            .file_stem()
            .and_then(|s| s.to_str())?
            .trim_end_matches(".root")
            .trim_end_matches(".desktop")
            .to_string();

        // Extract package prefix from WindowsApps\<PackageName>_<Version>_...
        let after_wa = lower.split("\\windowsapps\\").nth(1)?;
        let pkg_folder = after_wa.split('\\').next()?;
        let pkg_prefix = pkg_folder.split('_').next().unwrap_or("");

        let apps = crate::launcher::scan_apps_folder_public();
        // 1. Exact package prefix match in `shell:AppsFolder\<PkgPrefix>_...`
        if !pkg_prefix.is_empty() {
            if let Some(found) = apps
                .iter()
                .find(|a| a.path.to_ascii_lowercase().contains(pkg_prefix))
            {
                return Some(found.path.clone());
            }
        }
        // 2. Fallback: match by app display name / exe stem
        if !file_stem.is_empty() {
            if let Some(found) = apps
                .iter()
                .find(|a| a.name.to_ascii_lowercase().contains(&file_stem))
            {
                return Some(found.path.clone());
            }
        }
        None
    }

    fn is_versioned_app_dir(name: &str) -> bool {
        let lower = name.to_ascii_lowercase();
        for prefix in ["app-", "phoenix-"] {
            if let Some(rest) = lower.strip_prefix(prefix) {
                if rest.as_bytes().first().is_some_and(|b| b.is_ascii_digit()) {
                    return true;
                }
            }
        }
        false
    }

    fn parse_version_key(dir_name: &str) -> Vec<u64> {
        let after_dash = dir_name
            .split_once('-')
            .map(|(_, rest)| rest)
            .unwrap_or(dir_name);
        after_dash
            .split('.')
            .map(|seg| {
                let digits: String = seg.chars().take_while(|c| c.is_ascii_digit()).collect();
                digits.parse::<u64>().unwrap_or(0)
            })
            .collect()
    }

    /// Resolves Squirrel/auto-updating versioned paths (e.g. `...\Discord\app-1.0.9273\Discord.exe`)
    /// to either the stable root launcher (`...\Discord\Discord.exe`) or the newest installed version folder.
    fn resolve_stable_versioned_exe(exe_path: &str) -> Option<String> {
        let path = std::path::Path::new(exe_path);
        let ext_ok = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("exe"));
        if !ext_ok {
            return None;
        }
        let file_name = path.file_name()?;
        let version_dir = path.parent()?;
        let version_dir_name = version_dir.file_name()?.to_str()?;
        let app_root = version_dir.parent()?;

        let has_updater = app_root.join("Update.exe").is_file();
        if !is_versioned_app_dir(version_dir_name) && !has_updater {
            return None;
        }

        let stable_root = app_root.join(file_name);
        if stable_root.is_file() {
            return Some(stable_root.to_string_lossy().to_string());
        }

        if path.exists() {
            return None;
        }

        let desired_prefix = version_dir_name
            .split_once('-')
            .map(|(p, _)| p.to_ascii_lowercase())
            .unwrap_or_default();

        let entries = std::fs::read_dir(app_root).ok()?;
        let mut best: Option<(bool, Vec<u64>, String, std::path::PathBuf)> = None;
        for entry in entries.flatten() {
            let dir_path = entry.path();
            if !dir_path.is_dir() {
                continue;
            }
            let Some(dir_name) = dir_path.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            if !is_versioned_app_dir(dir_name) {
                continue;
            }
            let candidate = dir_path.join(file_name);
            if !candidate.is_file() {
                continue;
            }
            let same_prefix = !desired_prefix.is_empty()
                && dir_name
                    .split_once('-')
                    .is_some_and(|(p, _)| p.eq_ignore_ascii_case(&desired_prefix));
            let ver_key = parse_version_key(dir_name);
            let name_key = dir_name.to_ascii_lowercase();
            let replace = match &best {
                None => true,
                Some((b_pref, b_ver, b_name, _)) => {
                    (same_prefix, &ver_key, &name_key) > (*b_pref, b_ver, b_name)
                }
            };
            if replace {
                best = Some((same_prefix, ver_key, name_key, candidate));
            }
        }

        best.map(|(_, _, _, p)| p.to_string_lossy().to_string())
    }

    fn launch_via_squirrel_update(exe_path: &str, as_admin: bool) -> bool {
        if as_admin {
            return false;
        }
        let path = std::path::Path::new(exe_path);
        let Some(file_name) = path.file_name().and_then(|s| s.to_str()) else {
            return false;
        };
        let Some(version_dir) = path.parent() else {
            return false;
        };
        let Some(version_dir_name) = version_dir.file_name().and_then(|s| s.to_str()) else {
            return false;
        };
        if !is_versioned_app_dir(version_dir_name) {
            return false;
        }
        let Some(app_root) = version_dir.parent() else {
            return false;
        };
        let updater = app_root.join("Update.exe");
        if !updater.is_file() {
            return false;
        }
        if let Some(updater_str) = updater.to_str() {
            let arg_line = format!("--processStart \"{}\"", file_name);
            if crate::mem_opt::explorer_shell_execute(
                "open",
                updater_str,
                Some(&arg_line),
                app_root.to_str(),
            ) {
                return true;
            }
        }
        std::process::Command::new(&updater)
            .args(["--processStart", file_name])
            .current_dir(app_root)
            .creation_flags(DETACHED_FLAGS)
            .spawn()
            .is_ok()
    }

    /// Launches a target via Explorer Desktop COM (`IShellDispatch2::ShellExecute`) so spawned apps
    /// do not inherit Harbor's process group / Task Manager row, falling back to `ShellExecuteW`.
    fn shell_execute(verb: &str, target: &str, work_dir: Option<&str>) -> bool {
        if crate::mem_opt::explorer_shell_execute(verb, target, None, work_dir) {
            return true;
        }
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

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

    /// Detached `explorer.exe` fallback for special `shell:` URIs if ShellExecuteW declines.
    fn launch_via_explorer(arg: &str) -> Result<(), String> {
        std::process::Command::new("explorer.exe")
            .arg(arg)
            .creation_flags(DETACHED_FLAGS)
            .spawn()
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    fn user_home_dir() -> Option<String> {
        std::env::var("USERPROFILE")
            .ok()
            .filter(|p| std::path::Path::new(p).is_dir())
    }

    fn is_terminal_or_shell_target(lower: &str) -> bool {
        lower.ends_with("\\wt.exe")
            || lower == "wt.exe"
            || lower.ends_with("\\powershell.exe")
            || lower.ends_with("\\pwsh.exe")
            || lower.ends_with("\\cmd.exe")
            || lower.contains("windowsterminal")
            || lower.contains("windowspowershell")
    }

    pub fn launch_target(target: &str, as_admin: bool) -> Result<(), String> {
        let trimmed = target.trim();
        if trimmed.is_empty() {
            return Err("Ruta vacía".to_string());
        }

        let lower = trimmed.to_ascii_lowercase();
        let home_dir = user_home_dir();

        // Web URLs & custom protocol URIs (https://, http://, steam://, ms-settings:, etc.)
        if lower.starts_with("http://")
            || lower.starts_with("https://")
            || lower.starts_with("steam://")
            || lower.starts_with("ms-")
        {
            if shell_execute("open", trimmed, home_dir.as_deref()) {
                return Ok(());
            }
            return Err(format!("No se pudo abrir la dirección: {}", trimmed));
        }

        // Launch shell:AppsFolder\<AUMID> natively via ShellExecuteW (supports Admin elevation too!)
        if lower.starts_with("shell:") {
            if as_admin {
                // 1. Expand KnownFolder GUID path (e.g. `{F38BF404-...}\regedit.exe`) to real exe
                if let Some(rel) = trimmed
                    .strip_prefix("shell:AppsFolder\\")
                    .or_else(|| trimmed.strip_prefix("SHELL:APPSFOLDER\\"))
                {
                    if let Some(exe) = crate::launcher::expand_known_folder_parsing_public(rel) {
                        let exe_lower = exe.to_ascii_lowercase();
                        let wd = if is_terminal_or_shell_target(&exe_lower) {
                            home_dir.as_deref()
                        } else {
                            std::path::Path::new(&exe)
                                .parent()
                                .filter(|p| p.is_dir())
                                .and_then(|p| p.to_str())
                                .or(home_dir.as_deref())
                        };
                        if shell_execute("runas", &exe, wd) {
                            return Ok(());
                        }
                        return Err("Elevación cancelada".to_string());
                    }
                    // 2. Windows Terminal MSIX elevates cleanly via `wt.exe`
                    if rel.to_ascii_lowercase().contains("windowsterminal") {
                        if shell_execute("runas", "wt.exe", home_dir.as_deref()) {
                            return Ok(());
                        }
                        return Err("Elevación cancelada".to_string());
                    }
                }
                // 3. Packaged app direct runas attempt
                if shell_execute("runas", trimmed, home_dir.as_deref()) {
                    return Ok(());
                }
                return Err("Esta app de Microsoft Store no admite ejecución como administrador".to_string());
            }

            if shell_execute("open", trimmed, home_dir.as_deref()) {
                return Ok(());
            }
            return launch_via_explorer(trimmed);
        }

        // Auto-repair legacy pinned WindowsApps\*.exe paths (Windows blocks direct execution!)
        if lower.contains("\\windowsapps\\") {
            if let Some(shell_uri) = resolve_windowsapps_to_shell(trimmed) {
                if shell_execute("open", &shell_uri, home_dir.as_deref()) {
                    return Ok(());
                }
                return launch_via_explorer(&shell_uri);
            }
        }

        // Auto-repair stale versioned paths (e.g. Squirrel apps like Discord after an update)
        let mut effective = trimmed.to_string();
        if !std::path::Path::new(&effective).exists() {
            if let Some(repaired) = resolve_stable_versioned_exe(&effective) {
                effective = repaired;
            } else if launch_via_squirrel_update(&effective, as_admin) {
                return Ok(());
            }
        }
        let effective_lower = effective.to_ascii_lowercase();

        // Native ShellExecuteW ("runas" for Admin elevation, "open" for fast direct launch)
        // Terminals/shells default to %USERPROFILE% instead of inheriting C:\Program Files\Harbor.
        let work_dir = if is_terminal_or_shell_target(&effective_lower) {
            home_dir.as_deref()
        } else {
            std::path::Path::new(&effective)
                .parent()
                .filter(|p| p.is_dir())
                .and_then(|p| p.to_str())
                .or(home_dir.as_deref())
        };
        let verb = if as_admin && !effective_lower.ends_with(".url") {
            "runas"
        } else {
            "open"
        };

        if shell_execute(verb, &effective, work_dir) {
            return Ok(());
        }

        // If user cancelled UAC prompt on runas, don't fall back to un-elevated launch
        if as_admin {
            return Err("Elevación cancelada o no disponible".to_string());
        }

        // Never pass a missing path or .exe/.lnk to explorer.exe, which opens File Explorer instead
        if effective_lower.ends_with(".exe")
            || effective_lower.ends_with(".lnk")
            || !std::path::Path::new(&effective).exists()
        {
            return Err(format!("No se encontró o no se pudo abrir la aplicación: {}", effective));
        }

        launch_via_explorer(&effective)
    }

    pub fn reveal_in_explorer(target: &str) -> Result<(), String> {
        let trimmed = target.trim().trim_matches('"');
        if trimmed.is_empty() {
            return Err("Ruta vacía".to_string());
        }

        let lower = trimmed.to_ascii_lowercase();
        let resolved = if let Some(rel) = trimmed
            .strip_prefix("shell:AppsFolder\\")
            .or_else(|| trimmed.strip_prefix("SHELL:APPSFOLDER\\"))
        {
            crate::launcher::expand_known_folder_parsing_public(rel)
                .unwrap_or_else(|| trimmed.to_string())
        } else if lower.ends_with(".lnk") {
            let path = std::path::Path::new(trimmed);
            crate::launcher::resolve_lnk_target_public(path)
                .filter(|p| std::path::Path::new(p).exists())
                .unwrap_or_else(|| trimmed.to_string())
        } else {
            trimmed.to_string()
        };

        let mut normalized = resolved.trim_matches('"').replace('/', "\\");
        if !std::path::Path::new(&normalized).exists() {
            if let Some(repaired) = resolve_stable_versioned_exe(&normalized) {
                normalized = repaired;
            }
        }
        if !std::path::Path::new(&normalized).exists() {
            return Err("Esta app es de Microsoft Store y no tiene carpeta directa".to_string());
        }

        // Must use `raw_arg` on Windows: Rust's `.arg()` wraps `/select,C:\Program Files\...`
        // in outer quotes (`"/select,..."`), which `explorer.exe` ignores whenever a path has spaces!
        std::process::Command::new("explorer.exe")
            .raw_arg(format!("/select,\"{}\"", normalized))
            .creation_flags(DETACHED_FLAGS)
            .spawn()
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn send_win_d() {
        unsafe {
            let key_d = VIRTUAL_KEY(0x44); // 'D'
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

pub fn get_windows_sync() -> Vec<WindowItem> {
    #[cfg(windows)]
    {
        win_impl::list_open_windows()
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

/// Emits `dock-windows` whenever the open window list, focus, minimize state, or titles change.
pub fn start_windows_watcher(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let mut last_sig: Vec<(isize, bool, bool, String)> = Vec::new();
        loop {
            tokio::time::sleep(std::time::Duration::from_millis(550)).await;
            let items = tokio::task::spawn_blocking(get_windows_sync)
                .await
                .unwrap_or_default();

            let sig: Vec<(isize, bool, bool, String)> = items
                .iter()
                .map(|w| (w.hwnd, w.is_focused, w.is_minimized, w.title.clone()))
                .collect();

            if sig != last_sig {
                last_sig = sig;
                let _ = app.emit("dock-windows", &items);
            }
        }
    });
}

#[tauri::command]
pub async fn get_open_windows() -> Vec<WindowItem> {
    tokio::task::spawn_blocking(get_windows_sync)
        .await
        .unwrap_or_default()
}

#[tauri::command]
pub async fn focus_or_toggle_window(hwnd: isize) {
    #[cfg(windows)]
    {
        let _ = tokio::task::spawn_blocking(move || win_impl::focus_or_toggle(hwnd)).await;
    }
}

#[tauri::command]
pub async fn focus_window(hwnd: isize) {
    #[cfg(windows)]
    {
        let _ = tokio::task::spawn_blocking(move || win_impl::focus_only(hwnd)).await;
    }
}

#[tauri::command]
pub async fn close_window(hwnd: isize) {
    #[cfg(windows)]
    {
        let _ = tokio::task::spawn_blocking(move || win_impl::close_win(hwnd)).await;
    }
}

#[tauri::command]
pub async fn kill_process(pids: Vec<u32>) {
    #[cfg(windows)]
    {
        let _ = tokio::task::spawn_blocking(move || win_impl::kill_pids(&pids)).await;
    }
    #[cfg(not(windows))]
    {
        let _ = pids;
    }
}

#[tauri::command]
pub async fn launch_app(path: String, as_admin: Option<bool>) -> Result<(), String> {
    #[cfg(windows)]
    {
        let admin = as_admin.unwrap_or(false);
        tokio::task::spawn_blocking(move || win_impl::launch_target(&path, admin))
            .await
            .map_err(|e| e.to_string())?
    }
    #[cfg(not(windows))]
    {
        let _ = (path, as_admin);
        Ok(())
    }
}

#[tauri::command]
pub async fn open_app_location(path: String) -> Result<(), String> {
    #[cfg(windows)]
    {
        tokio::task::spawn_blocking(move || win_impl::reveal_in_explorer(&path))
            .await
            .map_err(|e| e.to_string())?
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Ok(())
    }
}

#[tauri::command]
pub async fn toggle_show_desktop() {
    #[cfg(windows)]
    {
        let _ = tokio::task::spawn_blocking(win_impl::send_win_d).await;
    }
}
