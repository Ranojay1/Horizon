#[cfg(windows)]
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::Sender;

const PRESET_NONE: u32 = 0;
const PRESET_ALT_SPACE: u32 = 1;
const PRESET_CTRL_SPACE: u32 = 2;
const PRESET_ALT_Q: u32 = 3;

static ACTIVE_PRESET: AtomicU32 = AtomicU32::new(PRESET_ALT_SPACE);
#[cfg(windows)]
static HOTKEY_THREAD_ID: OnceLock<u32> = OnceLock::new();

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyEvent {
    ToggleLauncher,
}

fn parse_preset(preset: &str) -> u32 {
    match preset {
        "none" => PRESET_NONE,
        "ctrl_space" => PRESET_CTRL_SPACE,
        "alt_q" => PRESET_ALT_Q,
        _ => PRESET_ALT_SPACE,
    }
}

#[cfg(windows)]
mod win_impl {
    use super::{
        ACTIVE_PRESET, HOTKEY_THREAD_ID, HotkeyEvent, PRESET_ALT_Q, PRESET_ALT_SPACE,
        PRESET_CTRL_SPACE, PRESET_NONE,
    };
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    use std::sync::mpsc::Sender;
    use std::time::Instant;
    use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Threading::{
        GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_HIGHEST,
    };
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        HOT_KEY_MODIFIERS, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT,
        KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT,
        RegisterHotKey, SendInput, UnregisterHotKey, VIRTUAL_KEY, VK_F23, VK_LCONTROL, VK_LWIN,
        VK_RWIN, VK_SPACE,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, GetMessageW, HHOOK, KBDLLHOOKSTRUCT, LLKHF_EXTENDED, LLKHF_INJECTED, MSG,
        PM_NOREMOVE, PeekMessageW, PostThreadMessageW, SetWindowsHookExW, UnhookWindowsHookEx,
        WH_KEYBOARD_LL, WM_APP, WM_HOTKEY, WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP,
    };

    const HOTKEY_ID_PRESET: i32 = 1;
    const HOTKEY_ID_F23: i32 = 2;
    const WM_RELOAD_HOTKEY: u32 = WM_APP + 1;
    const MAGIC_INJECTED: usize = 0x484F_525A; // "HORZ"

    static WIN_HELD: AtomicBool = AtomicBool::new(false);
    static WIN_FORWARDED: AtomicBool = AtomicBool::new(false);
    static WIN_VK: AtomicU32 = AtomicU32::new(0);
    static WIN_SCAN: AtomicU32 = AtomicU32::new(0);
    static WIN_DOWN_MS: AtomicU32 = AtomicU32::new(0);
    static START_INSTANT: OnceLock<Instant> = OnceLock::new();
    static EVENT_TX: OnceLock<Sender<HotkeyEvent>> = OnceLock::new();

    fn monotonic_ms32() -> u32 {
        let start = START_INSTANT.get_or_init(Instant::now);
        (start.elapsed().as_millis() & 0xFFFF_FFFF) as u32
    }

    fn send_deferred_win_combo(
        win_vk: u16,
        win_scan: u16,
        other_vk: u16,
        other_scan: u16,
        other_extended: bool,
    ) {
        let other_flags = if other_extended {
            KEYEVENTF_EXTENDEDKEY
        } else {
            KEYBD_EVENT_FLAGS(0)
        };
        let inputs = [
            INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VIRTUAL_KEY(win_vk),
                        wScan: win_scan,
                        dwFlags: KEYEVENTF_EXTENDEDKEY,
                        time: 0,
                        dwExtraInfo: MAGIC_INJECTED,
                    },
                },
            },
            INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VIRTUAL_KEY(other_vk),
                        wScan: other_scan,
                        dwFlags: other_flags,
                        time: 0,
                        dwExtraInfo: MAGIC_INJECTED,
                    },
                },
            },
        ];
        unsafe {
            let _ = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
        }
    }

    pub fn disarm_start_menu_with_lctrl() {
        const SCAN_LCONTROL: u16 = 0x1D;
        let inputs = [
            INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VK_LCONTROL,
                        wScan: SCAN_LCONTROL,
                        dwFlags: KEYBD_EVENT_FLAGS(0),
                        time: 0,
                        dwExtraInfo: MAGIC_INJECTED,
                    },
                },
            },
            INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VK_LCONTROL,
                        wScan: SCAN_LCONTROL,
                        dwFlags: KEYEVENTF_KEYUP,
                        time: 0,
                        dwExtraInfo: MAGIC_INJECTED,
                    },
                },
            },
        ];
        unsafe {
            let _ = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
        }
    }

    fn install_ll_hook() -> Option<HHOOK> {
        unsafe {
            let hmod = GetModuleHandleW(None)
                .map(HINSTANCE::from)
                .unwrap_or_default();
            SetWindowsHookExW(WH_KEYBOARD_LL, Some(ll_keyboard_proc), hmod, 0)
                .ok()
                .or_else(|| {
                    SetWindowsHookExW(
                        WH_KEYBOARD_LL,
                        Some(ll_keyboard_proc),
                        HINSTANCE::default(),
                        0,
                    )
                    .ok()
                })
        }
    }

    unsafe extern "system" fn ll_keyboard_proc(
        code: i32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        unsafe {
            if code >= 0 && lparam.0 != 0 {
                let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
                let is_injected =
                    (kb.flags.0 & LLKHF_INJECTED.0) != 0 || kb.dwExtraInfo == MAGIC_INJECTED;

                if !is_injected {
                    let msg = wparam.0 as u32;
                    let vk = kb.vkCode;
                    let is_win = vk == VK_LWIN.0 as u32 || vk == VK_RWIN.0 as u32;
                    let now_ms = monotonic_ms32();

                    if msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN {
                        if is_win {
                            let was_held = WIN_HELD.load(Ordering::Relaxed);
                            let was_forwarded = WIN_FORWARDED.load(Ordering::Relaxed);
                            let prev_ms = WIN_DOWN_MS.load(Ordering::Relaxed);
                            let stale = was_held && now_ms.wrapping_sub(prev_ms) > 3500;

                            if !was_held || was_forwarded || stale {
                                WIN_HELD.store(true, Ordering::SeqCst);
                                WIN_FORWARDED.store(false, Ordering::SeqCst);
                                WIN_VK.store(vk, Ordering::Relaxed);
                                WIN_SCAN.store(kb.scanCode, Ordering::Relaxed);
                                WIN_DOWN_MS.store(now_ms, Ordering::Relaxed);
                                return LRESULT(1);
                            }

                            if !was_forwarded {
                                return LRESULT(1);
                            }
                        } else if WIN_HELD.load(Ordering::Relaxed)
                            && !WIN_FORWARDED.swap(true, Ordering::SeqCst)
                        {
                            let win_vk = WIN_VK.load(Ordering::Relaxed) as u16;
                            let win_scan = WIN_SCAN.load(Ordering::Relaxed) as u16;
                            let other_ext = (kb.flags.0 & LLKHF_EXTENDED.0) != 0;
                            send_deferred_win_combo(
                                win_vk,
                                win_scan,
                                vk as u16,
                                kb.scanCode as u16,
                                other_ext,
                            );
                            return LRESULT(1);
                        }
                    } else if (msg == WM_KEYUP || msg == WM_SYSKEYUP) && is_win {
                        let was_held = WIN_HELD.swap(false, Ordering::SeqCst);
                        let was_forwarded = WIN_FORWARDED.swap(false, Ordering::SeqCst);
                        if was_held && !was_forwarded {
                            if let Some(tx) = EVENT_TX.get() {
                                let _ = tx.send(HotkeyEvent::ToggleLauncher);
                            }
                            return LRESULT(1);
                        }
                    }
                }
            }

            CallNextHookEx(HHOOK::default(), code, wparam, lparam)
        }
    }

    fn apply_preset(preset: u32) {
        unsafe {
            let _ = UnregisterHotKey(HWND::default(), HOTKEY_ID_PRESET);
            let (mods, vk): (HOT_KEY_MODIFIERS, u32) = match preset {
                PRESET_ALT_SPACE => (MOD_ALT | MOD_NOREPEAT, VK_SPACE.0 as u32),
                PRESET_CTRL_SPACE => (MOD_CONTROL | MOD_NOREPEAT, VK_SPACE.0 as u32),
                PRESET_ALT_Q => (MOD_ALT | MOD_NOREPEAT, 0x51),
                PRESET_NONE => return,
                _ => (MOD_ALT | MOD_NOREPEAT, VK_SPACE.0 as u32),
            };
            let _ = RegisterHotKey(HWND::default(), HOTKEY_ID_PRESET, mods, vk);
        }
    }

    pub fn notify_reload() {
        if let Some(&tid) = HOTKEY_THREAD_ID.get() {
            unsafe {
                let _ = PostThreadMessageW(tid, WM_RELOAD_HOTKEY, WPARAM(0), LPARAM(0));
            }
        }
    }

    pub fn spawn_hotkey_thread(tx: Sender<HotkeyEvent>) {
        let _ = EVENT_TX.set(tx.clone());
        let _ = START_INSTANT.get_or_init(Instant::now);

        std::thread::spawn(move || unsafe {
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);

            let mut msg = MSG::default();
            let _ = PeekMessageW(&mut msg, HWND::default(), 0, 0, PM_NOREMOVE);

            let tid = GetCurrentThreadId();
            let _ = HOTKEY_THREAD_ID.set(tid);

            apply_preset(ACTIVE_PRESET.load(Ordering::Relaxed));
            let _ = RegisterHotKey(HWND::default(), HOTKEY_ID_F23, MOD_NOREPEAT, VK_F23.0 as u32);
            let mut hook = install_ll_hook();

            while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
                if msg.message == WM_RELOAD_HOTKEY {
                    WIN_HELD.store(false, Ordering::SeqCst);
                    WIN_FORWARDED.store(false, Ordering::SeqCst);
                    apply_preset(ACTIVE_PRESET.load(Ordering::Relaxed));
                    if let Some(old) = hook.take() {
                        let _ = UnhookWindowsHookEx(old);
                    }
                    hook = install_ll_hook();
                } else if msg.message == WM_HOTKEY {
                    let id = msg.wParam.0 as i32;
                    if id == HOTKEY_ID_PRESET || id == HOTKEY_ID_F23 {
                        let _ = tx.send(HotkeyEvent::ToggleLauncher);
                    }
                }
            }

            if let Some(h) = hook {
                let _ = UnhookWindowsHookEx(h);
            }
            let _ = UnregisterHotKey(HWND::default(), HOTKEY_ID_PRESET);
            let _ = UnregisterHotKey(HWND::default(), HOTKEY_ID_F23);
        });
    }
}

pub fn start_hotkey_listener(tx: Sender<HotkeyEvent>, preset: &str) {
    ACTIVE_PRESET.store(parse_preset(preset), Ordering::Relaxed);
    #[cfg(windows)]
    win_impl::spawn_hotkey_thread(tx);
    #[cfg(not(windows))]
    let _ = tx;
}

pub fn set_launcher_hotkey(preset: &str) {
    ACTIVE_PRESET.store(parse_preset(preset), Ordering::Relaxed);
    #[cfg(windows)]
    win_impl::notify_reload();
}

pub fn reload_hotkey_hook() {
    #[cfg(windows)]
    win_impl::notify_reload();
}

pub fn disarm_start_menu_with_lctrl() {
    #[cfg(windows)]
    win_impl::disarm_start_menu_with_lctrl();
}
