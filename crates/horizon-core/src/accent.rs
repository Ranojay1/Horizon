use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowsAccent {
    pub accent: String,
    pub accent_light: String,
    pub accent_dark: String,
    pub rgb: [f32; 3],
    pub light_rgb: [f32; 3],
    pub dark_rgb: [f32; 3],
    pub is_light_theme: bool,
}

impl Default for WindowsAccent {
    fn default() -> Self {
        Self {
            accent: "#0078D4".to_string(),
            accent_light: "#4CC2FF".to_string(),
            accent_dark: "#0067C0".to_string(),
            rgb: [0.0, 120.0 / 255.0, 212.0 / 255.0],
            light_rgb: [76.0 / 255.0, 194.0 / 255.0, 1.0],
            dark_rgb: [0.0, 103.0 / 255.0, 192.0 / 255.0],
            is_light_theme: false,
        }
    }
}

#[cfg(windows)]
fn read_accent_windows() -> WindowsAccent {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_READ, REG_BINARY, REG_DWORD, REG_VALUE_TYPE, RegCloseKey,
        RegOpenKeyExW, RegQueryValueExW,
    };
    use windows::core::PCWSTR;

    fn to_wide(s: &str) -> Vec<u16> {
        OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    let mut result = WindowsAccent::default();

    unsafe {
        let theme_key = to_wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
        let mut theme_hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(theme_key.as_ptr()),
            0,
            KEY_READ,
            &mut theme_hkey,
        )
        .is_ok()
        {
            let val_name = to_wide("AppsUseLightTheme");
            let mut dword: u32 = 0;
            let mut buf_len = std::mem::size_of::<u32>() as u32;
            let mut val_type = REG_VALUE_TYPE(0);
            if RegQueryValueExW(
                theme_hkey,
                PCWSTR(val_name.as_ptr()),
                None,
                Some(&mut val_type),
                Some(&mut dword as *mut u32 as *mut u8),
                Some(&mut buf_len),
            )
            .is_ok()
                && val_type == REG_DWORD
            {
                result.is_light_theme = dword == 1;
            }
            let _ = RegCloseKey(theme_hkey);
        }

        let subkey = to_wide(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Accent");
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_READ,
            &mut hkey,
        )
        .is_ok()
        {
            let val_name = to_wide("AccentPalette");
            let mut buf = [0u8; 32];
            let mut buf_len = buf.len() as u32;
            let mut val_type = REG_VALUE_TYPE(0);
            if RegQueryValueExW(
                hkey,
                PCWSTR(val_name.as_ptr()),
                None,
                Some(&mut val_type),
                Some(buf.as_mut_ptr()),
                Some(&mut buf_len),
            )
            .is_ok()
                && val_type == REG_BINARY
                && buf_len >= 20
            {
                let (lr, lg, lb) = (buf[4], buf[5], buf[6]);
                let (br, bg, bb) = (buf[12], buf[13], buf[14]);
                let (dr, dg, db) = (buf[16], buf[17], buf[18]);

                result.accent = format!("#{:02X}{:02X}{:02X}", br, bg, bb);
                result.accent_light = format!("#{:02X}{:02X}{:02X}", lr, lg, lb);
                result.accent_dark = format!("#{:02X}{:02X}{:02X}", dr, dg, db);
                result.rgb = [br as f32 / 255.0, bg as f32 / 255.0, bb as f32 / 255.0];
                result.light_rgb = [lr as f32 / 255.0, lg as f32 / 255.0, lb as f32 / 255.0];
                result.dark_rgb = [dr as f32 / 255.0, dg as f32 / 255.0, db as f32 / 255.0];
                let _ = RegCloseKey(hkey);
                return result;
            }
            let _ = RegCloseKey(hkey);
        }

        let dwm_key = to_wide(r"Software\Microsoft\Windows\DWM");
        let mut dwm_hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(dwm_key.as_ptr()),
            0,
            KEY_READ,
            &mut dwm_hkey,
        )
        .is_ok()
        {
            let val_name = to_wide("AccentColor");
            let mut dword: u32 = 0;
            let mut buf_len = std::mem::size_of::<u32>() as u32;
            let mut val_type = REG_VALUE_TYPE(0);
            if RegQueryValueExW(
                dwm_hkey,
                PCWSTR(val_name.as_ptr()),
                None,
                Some(&mut val_type),
                Some(&mut dword as *mut u32 as *mut u8),
                Some(&mut buf_len),
            )
            .is_ok()
                && val_type == REG_DWORD
            {
                let r = (dword & 0xFF) as u8;
                let g = ((dword >> 8) & 0xFF) as u8;
                let b = ((dword >> 16) & 0xFF) as u8;
                let lr = r.saturating_add(((255 - r) as f32 * 0.35) as u8);
                let lg = g.saturating_add(((255 - g) as f32 * 0.35) as u8);
                let lb = b.saturating_add(((255 - b) as f32 * 0.35) as u8);
                let dr = (r as f32 * 0.8) as u8;
                let dg = (g as f32 * 0.8) as u8;
                let db = (b as f32 * 0.8) as u8;
                result.accent = format!("#{:02X}{:02X}{:02X}", r, g, b);
                result.accent_light = format!("#{:02X}{:02X}{:02X}", lr, lg, lb);
                result.accent_dark = format!("#{:02X}{:02X}{:02X}", dr, dg, db);
                result.rgb = [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0];
                result.light_rgb = [lr as f32 / 255.0, lg as f32 / 255.0, lb as f32 / 255.0];
                result.dark_rgb = [dr as f32 / 255.0, dg as f32 / 255.0, db as f32 / 255.0];
            }
            let _ = RegCloseKey(dwm_hkey);
        }
    }

    result
}

pub fn get_windows_accent() -> WindowsAccent {
    #[cfg(windows)]
    {
        read_accent_windows()
    }
    #[cfg(not(windows))]
    {
        WindowsAccent::default()
    }
}
