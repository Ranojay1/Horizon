use std::time::{Duration, Instant};
use tauri::WebviewWindow;

/// Initializes a compact Tokio runtime (2 worker threads, 512 KB stacks) before Tauri starts,
/// avoiding spawning 12-24 idle 2 MB worker threads on high-core CPUs.
pub fn init_compact_async_runtime() {
    if let Ok(rt) = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .max_blocking_threads(4)
        .thread_stack_size(512 * 1024)
        .enable_all()
        .build()
    {
        tauri::async_runtime::set(rt.handle().clone());
        std::mem::forget(rt);
    }
}

const ACTIVE_WS_BUDGET_BYTES: usize = 23 * 1024 * 1024;
const IDLE_WS_BUDGET_BYTES: usize = 17 * 1024 * 1024;

pub struct IdleMemoryOptimizer {
    boot_at: Instant,
    initial_trim_done: bool,
    was_busy: bool,
    busy_ended_at: Option<Instant>,
    pending_post_close_trim: bool,
    last_periodic_trim: Instant,
    last_active_check: Instant,
    eco_qos_enabled: bool,
}

impl IdleMemoryOptimizer {
    pub fn new() -> Self {
        let now = Instant::now();
        Self {
            boot_at: now,
            initial_trim_done: false,
            was_busy: false,
            busy_ended_at: None,
            pending_post_close_trim: false,
            last_periodic_trim: now,
            last_active_check: now,
            eco_qos_enabled: false,
        }
    }

    pub fn on_tick(&mut self, window: &WebviewWindow, is_busy: bool) {
        let now = Instant::now();

        if is_busy {
            if self.eco_qos_enabled {
                self.eco_qos_enabled = false;
                set_webview_tree_eco_qos(false);
            }
            self.was_busy = true;
            self.busy_ended_at = None;

            // Active-use Working Set Governor: check every 380ms and evict cold staging pages
            // whenever the process tree exceeds 23 MB so RAM stays strictly < 30 MB even in active use.
            if now.duration_since(self.last_active_check) >= Duration::from_millis(380) {
                self.last_active_check = now;
                if measure_process_tree_working_set() > ACTIVE_WS_BUDGET_BYTES {
                    crate::overlay::apply_low_memory_mode(window);
                    trim_process_tree_working_set();
                }
            }
            return;
        }

        if self.was_busy {
            self.was_busy = false;
            self.busy_ended_at = Some(now);
            self.pending_post_close_trim = true;
            crate::overlay::apply_low_memory_mode(window);
            if measure_process_tree_working_set() > ACTIVE_WS_BUDGET_BYTES {
                trim_process_tree_working_set();
            }
        }

        // 1. One-shot post-startup trim once initial JIT & render settle (~2.5s after boot)
        if !self.initial_trim_done && now.duration_since(self.boot_at) >= Duration::from_millis(2500)
        {
            self.initial_trim_done = true;
            self.last_periodic_trim = now;
            crate::overlay::apply_low_memory_mode(window);
            trim_process_tree_working_set();
            if !self.eco_qos_enabled {
                self.eco_qos_enabled = true;
                set_webview_tree_eco_qos(true);
            }
            return;
        }

        // 2. Post-interaction trim (~1.1s after closing a panel/hover)
        if self.pending_post_close_trim {
            if let Some(ended) = self.busy_ended_at {
                if now.duration_since(ended) >= Duration::from_millis(1100) {
                    self.pending_post_close_trim = false;
                    self.last_periodic_trim = now;
                    trim_process_tree_working_set();
                    if !self.eco_qos_enabled {
                        self.eco_qos_enabled = true;
                        set_webview_tree_eco_qos(true);
                    }
                    return;
                }
            }
        }

        // 3. Gentle periodic idle maintenance every 3s whenever tree exceeds 17 MB
        if self.initial_trim_done
            && now.duration_since(self.last_periodic_trim) >= Duration::from_secs(3)
        {
            self.last_periodic_trim = now;
            if measure_process_tree_working_set() > IDLE_WS_BUDGET_BYTES {
                trim_process_tree_working_set();
            }
            if !self.eco_qos_enabled {
                self.eco_qos_enabled = true;
                set_webview_tree_eco_qos(true);
            }
        }
    }
}

#[cfg(windows)]
fn collect_webview_descendant_pids(own_pid: u32) -> Vec<u32> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };

    let mut entries: Vec<(u32, u32, bool)> = Vec::with_capacity(64);
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return Vec::new();
        };
        let mut pe = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snap, &mut pe).is_ok() {
            loop {
                let len = pe
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(pe.szExeFile.len());
                let name = String::from_utf16_lossy(&pe.szExeFile[..len]);
                let is_wv2 = name.eq_ignore_ascii_case("msedgewebview2.exe");
                entries.push((pe.th32ProcessID, pe.th32ParentProcessID, is_wv2));
                if Process32NextW(snap, &mut pe).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }

    let mut tree = Vec::with_capacity(8);
    tree.push(own_pid);
    for _ in 0..3 {
        let mut added = false;
        for &(pid, ppid, is_wv2) in &entries {
            if is_wv2 && !tree.contains(&pid) && tree.contains(&ppid) {
                tree.push(pid);
                added = true;
            }
        }
        if !added {
            break;
        }
    }
    // Remove own_pid so caller handles own_pid and child webview2 PIDs appropriately
    tree.retain(|&p| p != own_pid);
    tree
}

#[cfg(windows)]
pub fn measure_process_tree_working_set() -> usize {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::ProcessStatus::{
        K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
    };
    use windows::Win32::System::Threading::{
        GetCurrentProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };

    let own_pid = std::process::id();
    let wv2_pids = collect_webview_descendant_pids(own_pid);
    let mut total: usize = 0;

    unsafe {
        let mut pmc = PROCESS_MEMORY_COUNTERS {
            cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
            ..Default::default()
        };
        if K32GetProcessMemoryInfo(GetCurrentProcess(), &mut pmc, pmc.cb).as_bool() {
            total = total.saturating_add(pmc.WorkingSetSize);
        }
        for pid in wv2_pids {
            if let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
                let mut c = PROCESS_MEMORY_COUNTERS {
                    cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
                    ..Default::default()
                };
                if K32GetProcessMemoryInfo(h, &mut c, c.cb).as_bool() {
                    total = total.saturating_add(c.WorkingSetSize);
                }
                let _ = CloseHandle(h);
            }
        }
    }
    total
}

#[cfg(not(windows))]
pub fn measure_process_tree_working_set() -> usize {
    0
}

#[cfg(windows)]
pub fn trim_process_tree_working_set() {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::ProcessStatus::K32EmptyWorkingSet;
    use windows::Win32::System::Threading::{
        GetCurrentProcess, OpenProcess, SetProcessWorkingSetSize,
        PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_QUOTA,
    };

    let own_pid = std::process::id();
    let wv2_pids = collect_webview_descendant_pids(own_pid);

    unsafe {
        let cur = GetCurrentProcess();
        let _ = SetProcessWorkingSetSize(cur, 1024 * 1024, 4 * 1024 * 1024);
        let _ = K32EmptyWorkingSet(cur);
        for pid in wv2_pids {
            if let Ok(h) = OpenProcess(
                PROCESS_SET_QUOTA | PROCESS_QUERY_LIMITED_INFORMATION,
                false,
                pid,
            ) {
                let _ = SetProcessWorkingSetSize(h, 1024 * 1024, 5 * 1024 * 1024);
                let _ = K32EmptyWorkingSet(h);
                let _ = CloseHandle(h);
            }
        }
    }
}

#[cfg(not(windows))]
pub fn trim_process_tree_working_set() {}

#[cfg(windows)]
pub fn set_webview_tree_eco_qos(enable: bool) {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{
        OpenProcess, ProcessPowerThrottling, SetProcessInformation,
        PROCESS_POWER_THROTTLING_CURRENT_VERSION, PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
        PROCESS_POWER_THROTTLING_STATE, PROCESS_SET_INFORMATION,
    };

    let own_pid = std::process::id();
    let wv2_pids = collect_webview_descendant_pids(own_pid);
    let state = PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
        StateMask: if enable {
            PROCESS_POWER_THROTTLING_EXECUTION_SPEED
        } else {
            0
        },
    };

    unsafe {
        for pid in wv2_pids {
            if let Ok(h) = OpenProcess(PROCESS_SET_INFORMATION, false, pid) {
                let _ = SetProcessInformation(
                    h,
                    ProcessPowerThrottling,
                    &state as *const _ as *const _,
                    std::mem::size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
                );
                let _ = CloseHandle(h);
            }
        }
    }
}

#[cfg(not(windows))]
pub fn set_webview_tree_eco_qos(_enable: bool) {}

/// Delegates launching an external application/file/URI to `explorer.exe` via its Desktop
/// `IShellDispatch2::ShellExecute` COM interface so the spawned process runs independently under
/// `explorer.exe` instead of inheriting Harbor's ParentProcessId / PCA Job Object (preventing
/// Windows Task Manager from rolling Chrome/Discord/etc. RAM, CPU, and GPU into Harbor).
#[cfg(windows)]
pub fn explorer_shell_execute(
    verb: &str,
    target: &str,
    args: Option<&str>,
    work_dir: Option<&str>,
) -> bool {
    use windows::core::{Interface, BSTR, VARIANT};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, IDispatch, IServiceProvider, CLSCTX_LOCAL_SERVER,
        COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::UI::Shell::{
        IShellBrowser, IShellDispatch2, IShellFolderViewDual, IShellWindows, SID_STopLevelBrowser,
        SVGIO_BACKGROUND, SWC_DESKTOP, SWFO_NEEDDISPATCH, ShellWindows,
    };

    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let Ok(shell_windows) =
            CoCreateInstance::<_, IShellWindows>(&ShellWindows, None, CLSCTX_LOCAL_SERVER)
        else {
            return false;
        };
        let empty = VARIANT::default();
        let mut hwnd_out = 0i32;
        let Ok(desktop_disp) = shell_windows.FindWindowSW(
            &empty,
            &empty,
            SWC_DESKTOP,
            &mut hwnd_out,
            SWFO_NEEDDISPATCH,
        ) else {
            return false;
        };
        let Ok(sp) = desktop_disp.cast::<IServiceProvider>() else {
            return false;
        };
        let Ok(browser) = sp.QueryService::<IShellBrowser>(&SID_STopLevelBrowser) else {
            return false;
        };
        let Ok(view) = browser.QueryActiveShellView() else {
            return false;
        };
        let Ok(bg_disp) = view.GetItemObject::<IDispatch>(SVGIO_BACKGROUND) else {
            return false;
        };
        let Ok(folder_view) = bg_disp.cast::<IShellFolderViewDual>() else {
            return false;
        };
        let Ok(app_disp) = folder_view.Application() else {
            return false;
        };
        let Ok(shell_disp) = app_disp.cast::<IShellDispatch2>() else {
            return false;
        };

        let file_bstr = BSTR::from(target);
        let args_var = args.map(VARIANT::from).unwrap_or_default();
        let dir_var = work_dir.map(VARIANT::from).unwrap_or_default();
        let verb_var = VARIANT::from(verb);
        let show_var = VARIANT::from(1i32); // SW_SHOWNORMAL

        shell_disp
            .ShellExecute(&file_bstr, &args_var, &dir_var, &verb_var, &show_var)
            .is_ok()
    }
}

#[cfg(not(windows))]
pub fn explorer_shell_execute(
    _verb: &str,
    _target: &str,
    _args: Option<&str>,
    _work_dir: Option<&str>,
) -> bool {
    false
}
