use crate::window::WM_TRAY_CALLBACK;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, IDI_APPLICATION, LoadIconW,
    MF_CHECKED, MF_SEPARATOR, MF_STRING, MF_UNCHECKED, SetForegroundWindow, TPM_BOTTOMALIGN,
    TPM_LEFTALIGN, TrackPopupMenu,
};
use windows::core::PCWSTR;

pub const CMD_OPEN_LAUNCHER: u16 = 1001;
pub const CMD_TOGGLE_ZENITH: u16 = 1002;
pub const CMD_TOGGLE_HARBOR: u16 = 1003;
pub const CMD_TOGGLE_TASKBAR: u16 = 1004;
pub const CMD_RESTORE_TASKBAR: u16 = 1005;
pub const CMD_QUIT: u16 = 1006;
pub const CMD_TOGGLE_SMART_AUTOHIDE: u16 = 1007;
pub const CMD_OPEN_SETTINGS: u16 = 1008;

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

pub struct TrayIcon {
    hwnd: HWND,
    uid: u32,
}

impl TrayIcon {
    pub fn add(hwnd: HWND, tooltip: &str) -> Result<Self, String> {
        let uid = 1;
        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: uid,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: WM_TRAY_CALLBACK,
            ..Default::default()
        };
        unsafe {
            nid.hIcon = LoadIconW(None, IDI_APPLICATION).unwrap_or_default();
        }
        let tip: Vec<u16> = tooltip.encode_utf16().take(127).collect();
        for (i, ch) in tip.iter().enumerate() {
            nid.szTip[i] = *ch;
        }
        unsafe {
            if !Shell_NotifyIconW(NIM_ADD, &nid).as_bool() {
                return Err("No se pudo crear el icono de bandeja".to_string());
            }
        }
        Ok(Self { hwnd, uid })
    }

    pub fn show_menu(&self, hide_taskbar_enabled: bool, smart_auto_hide_enabled: bool) {
        unsafe {
            let Ok(menu) = CreatePopupMenu() else {
                return;
            };
            let append = |id: u16, label: &str| {
                let w = to_wide(label);
                let _ = AppendMenuW(menu, MF_STRING, id as usize, PCWSTR(w.as_ptr()));
            };
            let append_check = |id: u16, label: &str, checked: bool| {
                let w = to_wide(label);
                let flags = MF_STRING | if checked { MF_CHECKED } else { MF_UNCHECKED };
                let _ = AppendMenuW(menu, flags, id as usize, PCWSTR(w.as_ptr()));
            };
            append(CMD_OPEN_LAUNCHER, "Abrir Launcher (Alt+Espacio)");
            append(CMD_OPEN_SETTINGS, "Ajustes de Horizon");
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            append(CMD_TOGGLE_ZENITH, "Mostrar / Ocultar Zenith");
            append(CMD_TOGGLE_HARBOR, "Mostrar / Ocultar Harbor");
            append_check(
                CMD_TOGGLE_SMART_AUTOHIDE,
                "Ocultar automáticamente (Smart)",
                smart_auto_hide_enabled,
            );
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            append(
                CMD_TOGGLE_TASKBAR,
                if hide_taskbar_enabled {
                    "Mostrar barra nativa de Windows"
                } else {
                    "Ocultar barra nativa de Windows"
                },
            );
            append(CMD_RESTORE_TASKBAR, "Restaurar barra de Windows ahora");
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            append(CMD_QUIT, "Salir de Horizon");

            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let _ = SetForegroundWindow(self.hwnd);
            let _ = TrackPopupMenu(
                menu,
                TPM_LEFTALIGN | TPM_BOTTOMALIGN,
                pt.x,
                pt.y,
                0,
                self.hwnd,
                None,
            );
            let _ = DestroyMenu(menu);
        }
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        let nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: self.uid,
            ..Default::default()
        };
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
        }
    }
}
