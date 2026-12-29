use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

#[cfg(windows)]
const MAX_RESTARTS_IN_WINDOW: usize = 5;
#[cfg(windows)]
const RESTART_WINDOW_SECS: u64 = 60;

fn state_dir() -> Option<PathBuf> {
    let local = std::env::var("LOCALAPPDATA").ok()?;
    let dir = PathBuf::from(local).join("com.horizon.native");
    let _ = std::fs::create_dir_all(&dir);
    Some(dir)
}

fn clean_exit_flag_path() -> Option<PathBuf> {
    Some(state_dir()?.join("clean_exit.flag"))
}

#[cfg(windows)]
fn restarts_log_path() -> Option<PathBuf> {
    Some(state_dir()?.join("watchdog_restarts.txt"))
}

#[cfg(windows)]
fn now_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn mark_clean_exit() {
    if let Some(path) = clean_exit_flag_path() {
        let _ = std::fs::write(path, std::process::id().to_string());
    }
}

#[cfg(windows)]
fn clear_clean_exit_flag() {
    if let Some(path) = clean_exit_flag_path() {
        let _ = std::fs::remove_file(path);
    }
}

#[cfg(windows)]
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

#[cfg(windows)]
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

#[cfg(windows)]
pub fn acquire_single_instance() -> bool {
    use std::sync::OnceLock;
    use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
    use windows::Win32::System::Threading::CreateMutexW;
    use windows::core::PCWSTR;

    static MUTEX_HOLD: OnceLock<isize> = OnceLock::new();

    let name: Vec<u16> = "Local\\Horizon_Native_v1\0".encode_utf16().collect();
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

pub fn spawn_self_watchdog() {
    #[cfg(windows)]
    {
        if cfg!(debug_assertions) {
            return;
        }
        clear_clean_exit_flag();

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
    let _ = (SystemTime::now().duration_since(UNIX_EPOCH),);
}

#[cfg(windows)]
pub fn trim_process_working_set() {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> isize;
        fn SetProcessWorkingSetSize(
            hprocess: isize,
            dwminimumworkingsetsize: usize,
            dwmaximumworkingsetsize: usize,
        ) -> i32;
    }
    unsafe {
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

#[cfg(not(windows))]
pub fn trim_process_working_set() {}

const MAX_CRASH_LOG_BYTES: u64 = 256 * 1024;

fn crash_log_path() -> Option<PathBuf> {
    let dir = crate::storage::horizon_data_dir()?;
    let _ = std::fs::create_dir_all(&dir);
    Some(dir.join("crash.log"))
}

fn format_crash_entry(ts_secs: u64, kind: &str, detail: &str) -> String {
    format!("[{} | {}] {}\n", ts_secs, kind, detail.trim_end())
}

pub fn log_crash(kind: &str, detail: &str) {
    use std::io::Write;
    let Some(path) = crash_log_path() else {
        return;
    };
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let entry = format_crash_entry(ts, kind, detail);
    if let Ok(meta) = std::fs::metadata(&path)
        && meta.len() > MAX_CRASH_LOG_BYTES
    {
        let _ = std::fs::write(&path, &entry);
        return;
    }
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        let _ = file.write_all(entry.as_bytes());
    }
}

#[cfg(windows)]
pub fn install_exception_handler() {
    #[repr(C)]
    struct ExceptionRecord {
        exception_code: u32,
        exception_flags: u32,
        exception_record: *const ExceptionRecord,
        exception_address: *const core::ffi::c_void,
        number_parameters: u32,
        exception_information: [usize; 15],
    }
    #[repr(C)]
    struct ExceptionPointers {
        exception_record: *const ExceptionRecord,
        context_record: *const core::ffi::c_void,
    }
    type ExceptionFilter =
        Option<unsafe extern "system" fn(*const ExceptionPointers) -> i32>;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetUnhandledExceptionFilter(filter: ExceptionFilter) -> ExceptionFilter;
    }

    unsafe extern "system" fn handler(info: *const ExceptionPointers) -> i32 {
        unsafe {
            if !info.is_null() && !(*info).exception_record.is_null() {
                let rec = &*(*info).exception_record;
                log_crash(
                    "SEH_EXCEPTION",
                    &format!(
                        "code=0x{:08X} addr={:p} flags=0x{:X}",
                        rec.exception_code, rec.exception_address, rec.exception_flags
                    ),
                );
            } else {
                log_crash("SEH_EXCEPTION", "unknown exception pointers");
            }
            crate::taskbar::restore_native_taskbar();
            0 // EXCEPTION_CONTINUE_SEARCH
        }
    }

    unsafe {
        let _ = SetUnhandledExceptionFilter(Some(handler));
    }
}

#[cfg(not(windows))]
pub fn install_exception_handler() {}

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

    let Some(_pid) = target_pid else {
        return false;
    };

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use std::time::Duration;
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::System::Threading::{
            INFINITE, OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject,
        };

        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;

        trim_process_working_set();

        unsafe {
            if let Ok(handle) = OpenProcess(PROCESS_SYNCHRONIZE, false, _pid) {
                let _ = WaitForSingleObject(handle, INFINITE);
                let _ = CloseHandle(handle);
            }
        }

        if consume_clean_exit_for(_pid) {
            return true;
        }

        if !record_restart_and_allow() {
            crate::taskbar::restore_native_taskbar();
            return true;
        }

        std::thread::sleep(Duration::from_millis(800));

        if let Ok(exe) = std::env::current_exe() {
            let _ = std::process::Command::new(exe)
                .creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW)
                .spawn();
        }
    }

    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_crash_log_entry_cleanly() {
        let line = format_crash_entry(1234, "UI_STALL", "blocked 4500ms\n");
        assert_eq!(line, "[1234 | UI_STALL] blocked 4500ms\n");
    }
}
