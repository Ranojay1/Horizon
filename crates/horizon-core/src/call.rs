use serde::Serialize;

#[derive(Debug, Clone, Serialize, Default, PartialEq, Eq)]
pub struct CallState {
    pub active: bool,
    pub app: String,
    pub started_at_ms: i64,
    pub camera_active: bool,
    pub mic_muted: bool,
    pub speaker_muted: bool,
}

#[cfg(windows)]
mod win_impl {
    use super::CallState;
    use std::sync::Mutex;
    use windows::Win32::Foundation::{BOOL, CloseHandle, HWND, LPARAM};
    use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
    use windows::Win32::Media::Audio::{
        AudioSessionStateActive, DEVICE_STATE_ACTIVE, EDataFlow, IAudioSessionControl2,
        IAudioSessionManager2, IMMDeviceEnumerator, MMDeviceEnumerator, eCapture,
        eCommunications, eConsole, eRender,
    };
    use windows::Win32::System::Com::{
        CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
    };
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_READ, REG_QWORD, REG_VALUE_TYPE, RegCloseKey, RegEnumKeyExW,
        RegOpenKeyExW, RegQueryValueExW,
    };
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
        QueryFullProcessImageNameW,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowTextLengthW, GetWindowTextW, IsWindowVisible, SW_RESTORE,
        SetForegroundWindow, ShowWindow,
    };
    use windows::core::{Interface, PCWSTR, PWSTR};

    const FILETIME_UNIX_EPOCH_DIFF: i64 = 116_444_736_000_000_000;
    static ACTIVE_SESSION: Mutex<Option<(String, i64)>> = Mutex::new(None);

    fn now_unix_ms() -> i64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0)
    }

    fn to_wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn query_qword(hkey: HKEY, name: &str) -> Option<i64> {
        let wname = to_wide(name);
        let mut val: u64 = 0;
        let mut size = std::mem::size_of::<u64>() as u32;
        let mut reg_type = REG_VALUE_TYPE(0);
        unsafe {
            let status = RegQueryValueExW(
                hkey,
                PCWSTR(wname.as_ptr()),
                None,
                Some(&mut reg_type),
                Some(&mut val as *mut u64 as *mut u8),
                Some(&mut size),
            );
            (status.is_ok() && reg_type == REG_QWORD).then_some(val as i64)
        }
    }

    fn is_discord_app(raw: &str) -> bool {
        let lower = raw.to_ascii_lowercase();
        lower.contains("discord") || lower.contains("vesktop")
    }

    fn is_call_app(raw: &str, include_general: bool, include_discord: bool) -> bool {
        if is_discord_app(raw) {
            return include_discord;
        }
        if !include_general {
            return false;
        }
        let lower = raw.to_ascii_lowercase();
        const ALLOWED: &[&str] = &[
            "whatsapp",
            "telegram",
            "teams",
            "zoom",
            "slack",
            "skype",
            "webex",
            "signal",
            "viber",
            "teamspeak",
            "mumble",
            "chrome",
            "msedge",
            "edge",
            "firefox",
            "brave",
            "opera",
            "arc",
        ];
        ALLOWED.iter().any(|k| lower.contains(k))
    }

    fn format_app_name(raw_key: &str) -> String {
        let lower = raw_key.to_ascii_lowercase();
        for (needle, label) in [
            ("vesktop", "Vesktop"),
            ("discord", "Discord"),
            ("whatsapp", "WhatsApp"),
            ("telegram", "Telegram"),
            ("teams", "Teams"),
            ("zoom", "Zoom"),
            ("chrome", "Chrome"),
            ("msedge", "Edge"),
            ("edge", "Edge"),
            ("firefox", "Firefox"),
            ("brave", "Brave"),
            ("slack", "Slack"),
            ("obs", "OBS"),
        ] {
            if lower.contains(needle) {
                return label.to_string();
            }
        }
        let cleaned = raw_key.replace('#', "\\");
        let last = cleaned
            .rsplit(['\\', '/'])
            .next()
            .unwrap_or(&cleaned)
            .split('_')
            .next()
            .unwrap_or(&cleaned);
        let no_ext = last.strip_suffix(".exe").unwrap_or(last);
        if no_ext.is_empty() {
            "Llamada".to_string()
        } else {
            no_ext.to_string()
        }
    }

    fn process_name_from_pid(pid: u32) -> Option<String> {
        if pid == 0 {
            return None;
        }
        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
            let mut buf = [0u16; 512];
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
                let path = String::from_utf16_lossy(&buf[..size as usize]);
                Some(format_app_name(&path))
            } else {
                None
            }
        }
    }

    fn find_active_wasapi_capture_app(include_general: bool, include_discord: bool) -> Option<String> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
            let collection = enumerator
                .EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE)
                .ok()?;
            let count = collection.GetCount().ok()?;
            for dev_idx in 0..count {
                let Ok(device) = collection.Item(dev_idx) else {
                    continue;
                };
                let Ok(mgr) = device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else {
                    continue;
                };
                let Ok(se) = mgr.GetSessionEnumerator() else {
                    continue;
                };
                let Ok(scount) = se.GetCount() else {
                    continue;
                };
                for s_idx in 0..scount {
                    let Ok(ctrl) = se.GetSession(s_idx) else {
                        continue;
                    };
                    if ctrl.GetState().ok() != Some(AudioSessionStateActive) {
                        continue;
                    }
                    let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() else {
                        continue;
                    };
                    let pid = ctrl2.GetProcessId().unwrap_or(0);
                    if let Some(app) = process_name_from_pid(pid)
                        && is_call_app(&app, include_general, include_discord)
                    {
                        return Some(app);
                    }
                }
            }
        }
        None
    }

    fn scan_consent_subkeys(
        base_path: &str,
        include_general: bool,
        include_discord: bool,
    ) -> Option<(String, i64)> {
        let wbase = to_wide(base_path);
        let mut hkey = HKEY::default();
        unsafe {
            if RegOpenKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(wbase.as_ptr()),
                0,
                KEY_READ,
                &mut hkey,
            )
            .is_err()
            {
                return None;
            }
        }
        let mut best: Option<(String, i64)> = None;
        let mut idx = 0u32;
        loop {
            let mut name_buf = [0u16; 512];
            let mut name_len = name_buf.len() as u32;
            let status = unsafe {
                RegEnumKeyExW(
                    hkey,
                    idx,
                    PWSTR(name_buf.as_mut_ptr()),
                    &mut name_len,
                    None,
                    PWSTR::null(),
                    None,
                    None,
                )
            };
            if status.is_err() {
                break;
            }
            idx += 1;
            let sub_name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
            if sub_name.eq_ignore_ascii_case("NonPackaged") {
                continue;
            }
            let full_sub = format!("{}\\{}", base_path, sub_name);
            let wsub = to_wide(&full_sub);
            let mut sub_hkey = HKEY::default();
            unsafe {
                if RegOpenKeyExW(
                    HKEY_CURRENT_USER,
                    PCWSTR(wsub.as_ptr()),
                    0,
                    KEY_READ,
                    &mut sub_hkey,
                )
                .is_ok()
                {
                    let start = query_qword(sub_hkey, "LastUsedTimeStart").unwrap_or(0);
                    let stop = query_qword(sub_hkey, "LastUsedTimeStop").unwrap_or(-1);
                    let _ = RegCloseKey(sub_hkey);
                    if stop == 0 && start > FILETIME_UNIX_EPOCH_DIFF {
                        let app_name = format_app_name(&sub_name);
                        if !is_call_app(&app_name, include_general, include_discord) {
                            continue;
                        }
                        let started_ms = (start - FILETIME_UNIX_EPOCH_DIFF) / 10_000;
                        if best.as_ref().map(|(_, t)| started_ms > *t).unwrap_or(true) {
                            best = Some((app_name, started_ms));
                        }
                    }
                }
            }
        }
        unsafe {
            let _ = RegCloseKey(hkey);
        }
        best
    }

    fn find_active_device_user(
        capability: &str,
        include_general: bool,
        include_discord: bool,
    ) -> Option<(String, i64)> {
        let base = format!(
            "Software\\Microsoft\\Windows\\CurrentVersion\\CapabilityAccessManager\\ConsentStore\\{}",
            capability
        );
        let non_packaged = format!("{}\\NonPackaged", base);
        let a = scan_consent_subkeys(&base, include_general, include_discord);
        let b = scan_consent_subkeys(&non_packaged, include_general, include_discord);
        match (a, b) {
            (Some(x), Some(y)) => {
                if y.1 > x.1 {
                    Some(y)
                } else {
                    Some(x)
                }
            }
            (Some(x), None) => Some(x),
            (None, Some(y)) => Some(y),
            (None, None) => None,
        }
    }

    fn get_mute(flow: EDataFlow) -> bool {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let Ok(enumerator): Result<IMMDeviceEnumerator, _> =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
            else {
                return false;
            };
            for role in [eConsole, eCommunications] {
                if let Ok(dev) = enumerator.GetDefaultAudioEndpoint(flow, role)
                    && let Ok(ep) = dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None)
                    && ep.GetMute().map(|b| b.as_bool()).unwrap_or(false)
                {
                    return true;
                }
            }
            false
        }
    }

    fn set_mute(flow: EDataFlow, muted: bool) -> Result<(), String> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
                    .map_err(|e| e.to_string())?;
            let mut applied = false;
            for role in [eConsole, eCommunications] {
                if let Ok(dev) = enumerator.GetDefaultAudioEndpoint(flow, role)
                    && let Ok(ep) = dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None)
                    && ep.SetMute(muted, std::ptr::null()).is_ok()
                {
                    applied = true;
                }
            }
            if applied {
                Ok(())
            } else {
                Err("No se encontró el dispositivo de audio".to_string())
            }
        }
    }

    pub fn read_call_state(include_general: bool, include_discord: bool) -> CallState {
        if !include_general && !include_discord {
            if let Ok(mut g) = ACTIVE_SESSION.lock() {
                *g = None;
            }
            return CallState::default();
        }
        let consent_mic = find_active_device_user("microphone", include_general, include_discord);
        let wasapi_mic = find_active_wasapi_capture_app(include_general, include_discord);
        let cam_active = find_active_device_user("webcam", include_general, include_discord);

        let detected = match (consent_mic, wasapi_mic) {
            (Some((app, ts)), _) => Some((app, Some(ts))),
            (None, Some(app)) => Some((app, None)),
            (None, None) => cam_active.as_ref().map(|(a, ts)| (a.clone(), Some(*ts))),
        };
        let Some((app, consent_ts)) = detected else {
            if let Ok(mut g) = ACTIVE_SESSION.lock() {
                *g = None;
            }
            return CallState::default();
        };

        let started_at_ms = if let Some(ts) = consent_ts {
            if let Ok(mut g) = ACTIVE_SESSION.lock() {
                *g = Some((app.clone(), ts));
            }
            ts
        } else if let Ok(mut g) = ACTIVE_SESSION.lock() {
            match &*g {
                Some((prev_app, prev_ts)) if prev_app == &app => *prev_ts,
                _ => {
                    let now = now_unix_ms();
                    *g = Some((app.clone(), now));
                    now
                }
            }
        } else {
            now_unix_ms()
        };

        CallState {
            active: true,
            app,
            started_at_ms,
            camera_active: cam_active.is_some(),
            mic_muted: get_mute(eCapture),
            speaker_muted: get_mute(eRender),
        }
    }

    pub fn toggle_mic() -> Result<bool, String> {
        let next = !get_mute(eCapture);
        set_mute(eCapture, next)?;
        Ok(next)
    }

    pub fn toggle_deafen() -> Result<(bool, bool), String> {
        let next = !get_mute(eRender);
        set_mute(eRender, next)?;
        let _ = set_mute(eCapture, next);
        Ok((next, next))
    }

    struct FocusSearch {
        needle: String,
        found: Option<HWND>,
    }

    unsafe extern "system" fn enum_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        unsafe {
            let st = &mut *(lparam.0 as *mut FocusSearch);
            if !IsWindowVisible(hwnd).as_bool() {
                return BOOL(1);
            }
            let len = GetWindowTextLengthW(hwnd);
            if len <= 0 {
                return BOOL(1);
            }
            let mut buf = vec![0u16; (len + 1) as usize];
            let copied = GetWindowTextW(hwnd, &mut buf);
            if copied > 0 {
                let title = String::from_utf16_lossy(&buf[..copied as usize]).to_ascii_lowercase();
                if title.contains(&st.needle) && !title.contains("horizon") {
                    st.found = Some(hwnd);
                    return BOOL(0);
                }
            }
            BOOL(1)
        }
    }

    pub fn focus_app_window(app_name: &str) {
        let needle = app_name.trim().to_ascii_lowercase();
        if needle.is_empty() {
            return;
        }
        let mut st = FocusSearch {
            needle,
            found: None,
        };
        unsafe {
            let _ = EnumWindows(Some(enum_cb), LPARAM(&mut st as *mut FocusSearch as isize));
            if let Some(hwnd) = st.found {
                let _ = ShowWindow(hwnd, SW_RESTORE);
                let _ = SetForegroundWindow(hwnd);
            }
        }
    }
}

pub fn get_call_state(include_general: bool, include_discord: bool) -> CallState {
    #[cfg(windows)]
    {
        win_impl::read_call_state(include_general, include_discord)
    }
    #[cfg(not(windows))]
    {
        let _ = (include_general, include_discord);
        CallState::default()
    }
}

pub fn toggle_mic_mute() -> Result<bool, String> {
    #[cfg(windows)]
    {
        win_impl::toggle_mic()
    }
    #[cfg(not(windows))]
    {
        Ok(false)
    }
}

pub fn toggle_deafen() -> Result<(bool, bool), String> {
    #[cfg(windows)]
    {
        win_impl::toggle_deafen()
    }
    #[cfg(not(windows))]
    {
        Ok((false, false))
    }
}

pub fn focus_call_window(app_name: &str) {
    #[cfg(windows)]
    win_impl::focus_app_window(app_name);
    #[cfg(not(windows))]
    let _ = app_name;
}
