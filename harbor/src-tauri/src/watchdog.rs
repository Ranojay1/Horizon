use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const MAX_RESTARTS_IN_WINDOW: usize = 5;
const RESTART_WINDOW_SECS: u64 = 60;

fn state_dir() -> Option<PathBuf> {
    let local = std::env::var("LOCALAPPDATA").ok()?;
    let dir = PathBuf::from(local).join("com.horizon.harbor");
    let _ = std::fs::create_dir_all(&dir);
    Some(dir)
}

fn clean_exit_flag_path() -> Option<PathBuf> {
    Some(state_dir()?.join("clean_exit.flag"))
}

fn restarts_log_path() -> Option<PathBuf> {
    Some(state_dir()?.join("watchdog_restarts.txt"))
}

fn now_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Marks an intentional user-initiated exit (e.g. "Salir de freeDock" in tray)
/// so the watchdog will not auto-restart this PID.
pub fn mark_clean_exit() {
    if let Some(path) = clean_exit_flag_path() {
        let _ = std::fs::write(path, std::process::id().to_string());
    }
}

fn clear_clean_exit_flag() {
    if let Some(path) = clean_exit_flag_path() {
        let _ = std::fs::remove_file(path);
    }
}

fn consume_clean_exit_for(target_pid: u32) -> bool {
    let Some(path) = clean_exit_flag_path() else {
        return false;
    };
    let Ok(content) = std::fs::read_to_string(&path) else {
        return false;
    };
    if content.trim() == target_pid.to_string() {
        let _ = std::fs::remove_file(&path);
        return true;
    }
    false
}

/// Records an unexpected restart and returns `false` if we exceeded the crash-loop budget.
fn record_restart_and_allow() -> bool {
    let now = now_epoch_secs();
    let Some(path) = restarts_log_path() else {
        return true;
    };

    let mut timestamps: Vec<u64> = std::fs::read_to_string(&path)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.trim().parse::<u64>().ok())
        .filter(|&ts| now.saturating_sub(ts) <= RESTART_WINDOW_SECS)
        .collect();

    if timestamps.len() >= MAX_RESTARTS_IN_WINDOW {
        return false;
    }

    timestamps.push(now);
    let body = timestamps
        .iter()
        .map(|t| t.to_string())
        .collect::<Vec<_>>()
        .join("\n");
    let _ = std::fs::write(&path, body);
    true
}

/// Prevents duplicate main freeDock instances when double-clicking shortcuts.
#[cfg(windows)]
pub fn acquire_single_instance() -> bool {
    use std::sync::OnceLock;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
    use windows::Win32::System::Threading::CreateMutexW;

    static MUTEX_HOLD: OnceLock<isize> = OnceLock::new();

    let name: Vec<u16> = "Local\\Harbor_MainInstance_v1\0"
        .encode_utf16()
        .collect();
    unsafe {
        let Ok(handle) = CreateMutexW(None, false, PCWSTR(name.as_ptr())) else {
            return true;
        };
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = windows::Win32::Foundation::CloseHandle(handle);
            return false;
        }
        let _ = MUTEX_HOLD.set(handle.0 as isize);
        true
    }
}

#[cfg(not(windows))]
pub fn acquire_single_instance() -> bool {
    true
}

/// Spawns a zero-CPU kernel-blocking companion watchdog (`freedock.exe --watchdog <pid>`)
/// in release builds so any unexpected crash or forced kill automatically relaunches freeDock.
pub fn spawn_self_watchdog() {
    if cfg!(debug_assertions) {
        return;
    }

    clear_clean_exit_flag();

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;

        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        let pid = std::process::id().to_string();
        let _ = std::process::Command::new(exe)
            .args(["--watchdog", &pid])
            .creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW)
            .spawn();
    }
}

/// If launched with `--watchdog <pid>`, blocks in the Windows kernel until `<pid>` exits
/// and relaunches freeDock unless it exited cleanly via the tray menu.
/// Returns `true` if this process ran as a watchdog (caller should exit immediately).
pub fn run_if_watchdog_mode() -> bool {
    let mut args = std::env::args().skip(1);
    let mut target_pid: Option<u32> = None;
    while let Some(arg) = args.next() {
        if arg == "--watchdog" {
            if let Some(pid_str) = args.next() {
                target_pid = pid_str.parse::<u32>().ok();
            }
            break;
        }
    }

    let Some(pid) = target_pid else {
        return false;
    };

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::System::Threading::{
            OpenProcess, WaitForSingleObject, INFINITE, PROCESS_SYNCHRONIZE,
        };

        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;

        unsafe {
            if let Ok(handle) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
                let _ = windows::Win32::System::ProcessStatus::K32EmptyWorkingSet(
                    windows::Win32::System::Threading::GetCurrentProcess(),
                );
                let _ = WaitForSingleObject(handle, INFINITE);
                let _ = CloseHandle(handle);
            }
        }

        // Intentional exit via tray "Salir de freeDock": stay closed cleanly.
        if consume_clean_exit_for(pid) {
            return true;
        }

        // Guard against tight crash loops: if freeDock crashes repeatedly, restore Windows taskbar and stop.
        if !record_restart_and_allow() {
            crate::taskbar::restore_native_taskbar();
            return true;
        }

        // Give DWM / WebView2 / hotkeys a brief moment to settle, then relaunch freeDock.
        std::thread::sleep(Duration::from_millis(800));

        if let Ok(exe) = std::env::current_exe() {
            let _ = std::process::Command::new(exe)
                .creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW)
                .spawn();
        }
    }

    true
}
