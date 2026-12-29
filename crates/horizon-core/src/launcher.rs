use serde::Serialize;
use std::collections::{HashMap, HashSet};
#[cfg(windows)]
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

type AppsCache = Mutex<Option<(Instant, Vec<LauncherApp>)>>;
const APPS_CACHE_TTL: Duration = Duration::from_secs(300);
static APPS_CACHE: OnceLock<AppsCache> = OnceLock::new();

fn apps_cache() -> &'static AppsCache {
    APPS_CACHE.get_or_init(|| Mutex::new(None))
}

#[derive(Debug, Clone, Serialize)]
pub struct LauncherApp {
    pub name: String,
    pub path: String,
    pub target_exe: Option<String>,
    pub icon_key: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct PinnedApp {
    pub id: String,
    pub name: String,
    pub launch_path: String,
    pub exe_path: String,
    pub icon_key: String,
}

#[derive(Debug, Clone)]
pub enum SearchEntryKind {
    Calc { result: String },
    OpenUrl { url: String },
    Window { hwnd: isize, subtitle: String },
    App {
        path: String,
        target_exe: Option<String>,
        icon_key: String,
    },
    System { action: String },
}

#[derive(Debug, Clone)]
pub struct SearchEntry {
    pub title: String,
    pub subtitle: String,
    pub badge: &'static str,
    pub score: i32,
    pub kind: SearchEntryKind,
}

pub fn fold_accents(input: &str) -> String {
    input
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'ä' | 'â' | 'Á' | 'À' | 'Ä' | 'Â' => 'a',
            'é' | 'è' | 'ë' | 'ê' | 'É' | 'È' | 'Ë' | 'Ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' | 'Í' | 'Ì' | 'Ï' | 'Î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' | 'Ó' | 'Ò' | 'Ö' | 'Ô' => 'o',
            'ú' | 'ù' | 'ü' | 'û' | 'Ú' | 'Ù' | 'Ü' | 'Û' => 'u',
            'ñ' | 'Ñ' => 'n',
            'ç' | 'Ç' => 'c',
            other => other.to_ascii_lowercase(),
        })
        .collect()
}

/// Accent-insensitive fuzzy scorer (higher is better; `None` if not all query chars match in order).
pub fn fuzzy_score(query: &str, candidate: &str) -> Option<i32> {
    let q = fold_accents(query.trim());
    if q.is_empty() {
        return Some(0);
    }
    let c = fold_accents(candidate);
    if c == q {
        return Some(1000);
    }
    if c.starts_with(&q) {
        return Some(850 - (c.len().saturating_sub(q.len()) as i32).min(200));
    }
    if let Some(pos) = c.find(&q) {
        return Some(650 - (pos as i32 * 4).min(200) - (c.len().saturating_sub(q.len()) as i32).min(100));
    }

    let q_chars: Vec<char> = q.chars().collect();
    let c_chars: Vec<char> = c.chars().collect();
    let mut qi = 0usize;
    let mut score = 200i32;
    let mut prev_match: Option<usize> = None;

    for (ci, &ch) in c_chars.iter().enumerate() {
        if qi < q_chars.len() && ch == q_chars[qi] {
            if let Some(pm) = prev_match {
                if ci == pm + 1 {
                    score += 18;
                } else {
                    score -= ((ci - pm) as i32).min(12);
                }
            }
            if ci == 0 || matches!(c_chars[ci - 1], ' ' | '-' | '_' | '.') {
                score += 24;
            }
            prev_match = Some(ci);
            qi += 1;
        }
    }

    if qi == q_chars.len() {
        Some(score.max(1))
    } else {
        None
    }
}

struct MathParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> MathParser<'a> {
    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        self.bytes.get(self.pos).copied()
    }

    fn parse_expr(&mut self) -> Option<f64> {
        let mut lhs = self.parse_term()?;
        while let Some(op) = self.peek() {
            if op == b'+' || op == b'-' {
                self.pos += 1;
                let rhs = self.parse_term()?;
                lhs = if op == b'+' { lhs + rhs } else { lhs - rhs };
            } else {
                break;
            }
        }
        Some(lhs)
    }

    fn parse_term(&mut self) -> Option<f64> {
        let mut lhs = self.parse_power()?;
        while let Some(op) = self.peek() {
            if op == b'*' || op == b'/' || op == b'%' {
                self.pos += 1;
                let rhs = self.parse_power()?;
                if (op == b'/' || op == b'%') && rhs.abs() < f64::EPSILON {
                    return None;
                }
                lhs = match op {
                    b'*' => lhs * rhs,
                    b'/' => lhs / rhs,
                    _ => lhs % rhs,
                };
            } else {
                break;
            }
        }
        Some(lhs)
    }

    fn parse_power(&mut self) -> Option<f64> {
        let base = self.parse_unary()?;
        if self.peek() == Some(b'^') {
            self.pos += 1;
            let exp = self.parse_power()?;
            Some(base.powf(exp))
        } else {
            Some(base)
        }
    }

    fn parse_unary(&mut self) -> Option<f64> {
        match self.peek()? {
            b'+' => {
                self.pos += 1;
                self.parse_unary()
            }
            b'-' => {
                self.pos += 1;
                Some(-self.parse_unary()?)
            }
            _ => self.parse_primary(),
        }
    }

    fn parse_primary(&mut self) -> Option<f64> {
        if self.peek()? == b'(' {
            self.pos += 1;
            let val = self.parse_expr()?;
            if self.peek()? != b')' {
                return None;
            }
            self.pos += 1;
            return Some(val);
        }
        let start = self.pos;
        let mut saw_dot = false;
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b.is_ascii_digit() {
                self.pos += 1;
            } else if b == b'.' && !saw_dot {
                saw_dot = true;
                self.pos += 1;
            } else {
                break;
            }
        }
        if self.pos == start {
            return None;
        }
        let slice = std::str::from_utf8(&self.bytes[start..self.pos]).ok()?;
        slice.parse::<f64>().ok()
    }
}

/// Safe recursive-descent math evaluator (zero `eval`, zero shell).
pub fn eval_math_expr(input: &str) -> Option<f64> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }
    let normalized = trimmed
        .replace('×', "*")
        .replace('÷', "/")
        .replace(',', ".");
    let has_op = normalized
        .chars()
        .any(|c| matches!(c, '+' | '-' | '*' | '/' | '%' | '^'));
    if !has_op {
        return None;
    }
    if !normalized
        .chars()
        .all(|c| c.is_ascii_digit() || matches!(c, '.' | '+' | '-' | '*' | '/' | '%' | '^' | '(' | ')' | ' '))
    {
        return None;
    }
    let mut parser = MathParser {
        bytes: normalized.as_bytes(),
        pos: 0,
    };
    let val = parser.parse_expr()?;
    parser.skip_ws();
    if parser.pos != parser.bytes.len() || !val.is_finite() {
        return None;
    }
    Some(val)
}

pub fn format_math_result(val: f64) -> String {
    if (val - val.round()).abs() < 1e-10 && val.abs() < 1e15 {
        format!("{}", val.round() as i64)
    } else {
        let s = format!("{:.6}", val);
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

pub fn detect_url(input: &str) -> Option<String> {
    let trimmed = input.trim();
    if trimmed.is_empty() || trimmed.contains(' ') {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("https://") || lower.starts_with("http://") {
        return Some(trimmed.to_string());
    }
    if trimmed.contains('.')
        && trimmed.len() >= 4
        && trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '/' | ':' | '?' | '&' | '='))
        && !trimmed.starts_with('.')
        && !trimmed.ends_with('.')
        && !trimmed.chars().all(|c| c.is_ascii_digit() || c == '.')
    {
        return Some(format!("https://{}", trimmed));
    }
    None
}

pub fn build_search_results(
    query: &str,
    windows: &[crate::windows_mgr::WindowItem],
    apps: &[LauncherApp],
    frecency: &HashMap<String, u32>,
    max_items: usize,
) -> Vec<SearchEntry> {
    let q = query.trim();
    let mut results = Vec::new();

    if let Some(val) = eval_math_expr(q) {
        let formatted = format_math_result(val);
        results.push(SearchEntry {
            title: format!("= {}", formatted),
            subtitle: format!("Copiar resultado de «{}»", q),
            badge: "CALC",
            score: 2000,
            kind: SearchEntryKind::Calc { result: formatted },
        });
    }

    if let Some(url) = detect_url(q) {
        results.push(SearchEntry {
            title: url.clone(),
            subtitle: "Abrir enlace en el navegador".to_string(),
            badge: "WEB",
            score: 1200,
            kind: SearchEntryKind::OpenUrl { url },
        });
    }

    let mut seen_apps: HashSet<String> = HashSet::new();
    for win in windows {
        let base = fuzzy_score(q, &win.app_name)
            .into_iter()
            .chain(fuzzy_score(q, &win.title).map(|s| s - 40))
            .max();
        if let Some(score) = base {
            seen_apps.insert(win.app_id.clone());
            results.push(SearchEntry {
                title: win.app_name.clone(),
                subtitle: win.title.clone(),
                badge: "ABIERTA",
                score: score + if q.is_empty() { 400 } else { 180 },
                kind: SearchEntryKind::Window {
                    hwnd: win.hwnd,
                    subtitle: win.title.clone(),
                },
            });
        }
    }

    for app in apps {
        if let Some(score) = fuzzy_score(q, &app.name) {
            let norm = app.path.to_ascii_lowercase();
            let boost = (frecency.get(&norm).copied().unwrap_or(0) as i32).min(20) * 18;
            let open_penalty = if seen_apps.contains(&norm) { -300 } else { 0 };
            results.push(SearchEntry {
                title: app.name.clone(),
                subtitle: "Aplicación".to_string(),
                badge: "APP",
                score: score + boost + open_penalty,
                kind: SearchEntryKind::App {
                    path: app.path.clone(),
                    target_exe: app.target_exe.clone(),
                    icon_key: app.icon_key.clone(),
                },
            });
        }
    }

    const SYSTEM_COMMANDS: &[(&str, &str, &str)] = &[
        ("Bloquear equipo", "lock", "Bloquear sesión de Windows"),
        ("Suspender equipo", "sleep", "Poner PC en suspensión"),
        ("Reiniciar equipo", "restart", "Reiniciar Windows"),
        ("Apagar equipo", "shutdown", "Apagar Windows"),
        ("Configuración", "settings", "Abrir Ajustes de Windows"),
        ("Explorador de archivos", "explorer", "Abrir Explorador"),
        ("Administrador de tareas", "taskmgr", "Ver procesos y rendimiento"),
        ("Papelera de reciclaje", "recycle_bin", "Abrir Papelera"),
    ];

    if !q.is_empty() {
        for &(title, action, subtitle) in SYSTEM_COMMANDS {
            if let Some(score) = fuzzy_score(q, title)
                .into_iter()
                .chain(fuzzy_score(q, action).map(|s| s - 50))
                .max()
            {
                results.push(SearchEntry {
                    title: title.to_string(),
                    subtitle: subtitle.to_string(),
                    badge: "SYS",
                    score: score + 40,
                    kind: SearchEntryKind::System {
                        action: action.to_string(),
                    },
                });
            }
        }
    }

    results.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.title.cmp(&b.title)));
    results.truncate(max_items);
    results
}

#[cfg(windows)]
fn resolve_lnk_target(lnk_path: &Path) -> Option<String> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
        IPersistFile, STGM,
    };
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    use windows::core::{Interface, PCWSTR};

    let wide: Vec<u16> = OsStr::new(lnk_path)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let persist: IPersistFile = link.cast().ok()?;
        persist.Load(PCWSTR(wide.as_ptr()), STGM(0)).ok()?;
        let mut target_buf = [0u16; 1024];
        link.GetPath(&mut target_buf, std::ptr::null_mut(), 0).ok()?;
        let len = target_buf
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(target_buf.len());
        if len == 0 {
            return None;
        }
        let s = String::from_utf16_lossy(&target_buf[..len]);
        if s.is_empty() { None } else { Some(s) }
    }
}

#[cfg(windows)]
fn should_skip_shortcut(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.contains("uninstall")
        || lower.contains("desinstalar")
        || lower.contains("readme")
        || lower.contains("license")
        || lower.contains("manual")
        || lower.contains("release notes")
        || lower.contains("website")
        || lower.contains("help")
}

#[cfg(windows)]
fn is_game_url_file(path: &Path) -> bool {
    let Ok(content) = std::fs::read_to_string(path) else {
        return false;
    };
    let lower = content.to_ascii_lowercase();
    lower.contains("url=steam://")
        || lower.contains("url=com.epicgames.launcher://")
        || lower.contains("url=uplay://")
        || lower.contains("url=battlenet://")
        || lower.contains("url=goggalaxy://")
        || lower.contains("url=riotclient://")
}

#[cfg(windows)]
fn collect_shortcuts(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > 4 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_shortcuts(&path, depth + 1, out);
        } else if let Some(ext) = path.extension()
            && (ext.eq_ignore_ascii_case("lnk")
                || (ext.eq_ignore_ascii_case("url") && is_game_url_file(&path)))
        {
            out.push(path);
        }
    }
}

#[cfg(windows)]
fn scan_apps_folder() -> Vec<LauncherApp> {
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree};
    use windows::Win32::UI::Shell::{
        BHID_EnumItems, FOLDERID_AppsFolder, IEnumShellItems, IShellItem, KF_FLAG_DEFAULT,
        SHGetKnownFolderItem, SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING,
    };

    let mut out = Vec::new();
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let Ok(folder): Result<IShellItem, _> =
            SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)
        else {
            return out;
        };
        let Ok(enumerator): Result<IEnumShellItems, _> =
            folder.BindToHandler(None, &BHID_EnumItems)
        else {
            return out;
        };

        let mut items: [Option<IShellItem>; 1] = [None];
        let mut fetched = 0u32;
        while enumerator.Next(&mut items, Some(&mut fetched)).is_ok() && fetched > 0 {
            if let Some(item) = items[0].take() {
                let name = item
                    .GetDisplayName(SIGDN_NORMALDISPLAY)
                    .ok()
                    .and_then(|pw| {
                        let s = pw.to_string().ok();
                        CoTaskMemFree(Some(pw.0 as *const _));
                        s
                    })
                    .unwrap_or_default();
                let rel = item
                    .GetDisplayName(SIGDN_PARENTRELATIVEPARSING)
                    .ok()
                    .and_then(|pw| {
                        let s = pw.to_string().ok();
                        CoTaskMemFree(Some(pw.0 as *const _));
                        s
                    })
                    .unwrap_or_default();
                if !name.is_empty() && !rel.is_empty() && !should_skip_shortcut(&name) {
                    let launch = format!("shell:AppsFolder\\{}", rel);
                    out.push(LauncherApp {
                        name,
                        icon_key: launch.to_ascii_lowercase(),
                        path: launch,
                        target_exe: None,
                    });
                }
            }
        }
    }
    out
}

#[cfg(windows)]
fn scan_all_apps_win() -> Vec<LauncherApp> {
    let mut apps = Vec::new();
    let mut seen_names: HashSet<String> = HashSet::new();

    for app in scan_apps_folder() {
        let key = fold_accents(&app.name);
        if seen_names.insert(key) {
            apps.push(app);
        }
    }

    let mut shortcut_files = Vec::new();
    if let Ok(pd) = std::env::var("ProgramData") {
        collect_shortcuts(
            &PathBuf::from(pd).join(r"Microsoft\Windows\Start Menu\Programs"),
            0,
            &mut shortcut_files,
        );
    }
    if let Ok(ad) = std::env::var("APPDATA") {
        collect_shortcuts(
            &PathBuf::from(ad).join(r"Microsoft\Windows\Start Menu\Programs"),
            0,
            &mut shortcut_files,
        );
    }

    for path in shortcut_files {
        let Some(name) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if name.trim().is_empty() || should_skip_shortcut(name) {
            continue;
        }
        let key = fold_accents(name);
        if !seen_names.insert(key) {
            continue;
        }
        let target_exe = if path
            .extension()
            .map(|e| e.eq_ignore_ascii_case("lnk"))
            .unwrap_or(false)
        {
            resolve_lnk_target(&path)
        } else {
            None
        };
        let path_str = path.to_string_lossy().to_string();
        let icon_key = target_exe
            .as_deref()
            .unwrap_or(&path_str)
            .to_ascii_lowercase();
        apps.push(LauncherApp {
            name: name.to_string(),
            path: path_str,
            target_exe,
            icon_key,
        });
    }

    apps.sort_by_key(|a| a.name.to_lowercase());
    apps
}

pub fn get_installed_apps(force_refresh: bool) -> Vec<LauncherApp> {
    if !force_refresh
        && let Ok(guard) = apps_cache().lock()
        && let Some((at, ref list)) = *guard
        && at.elapsed() < APPS_CACHE_TTL
    {
        return list.clone();
    }

    #[cfg(windows)]
    let fresh = scan_all_apps_win();
    #[cfg(not(windows))]
    let fresh = Vec::new();

    if let Ok(mut guard) = apps_cache().lock() {
        *guard = Some((Instant::now(), fresh.clone()));
    }
    fresh
}

pub fn get_pinned_apps() -> Vec<PinnedApp> {
    #[cfg(windows)]
    {
        let mut result = Vec::new();
        let mut seen = HashSet::new();
        if let Ok(appdata) = std::env::var("APPDATA") {
            let pinned_dir = PathBuf::from(appdata)
                .join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar");
            if let Ok(entries) = std::fs::read_dir(&pinned_dir) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if !path
                        .extension()
                        .map(|e| e.eq_ignore_ascii_case("lnk"))
                        .unwrap_or(false)
                    {
                        continue;
                    }
                    let name = path
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("App")
                        .to_string();
                    let launch_path = path.to_string_lossy().to_string();
                    let exe_path = resolve_lnk_target(&path).unwrap_or_else(|| launch_path.clone());
                    let id = exe_path.to_ascii_lowercase();
                    if !seen.insert(id.clone()) {
                        continue;
                    }
                    let _ = crate::icons::get_icon_for_path(&exe_path)
                        .or_else(|| crate::icons::get_icon_for_path(&launch_path));
                    result.push(PinnedApp {
                        id: id.clone(),
                        name,
                        launch_path,
                        exe_path,
                        icon_key: id,
                    });
                }
            }
        }
        if result.is_empty() {
            let explorer = "C:\\Windows\\explorer.exe".to_string();
            let _ = crate::icons::get_icon_for_path(&explorer);
            result.push(PinnedApp {
                id: explorer.to_ascii_lowercase(),
                name: "Explorador".to_string(),
                launch_path: explorer.clone(),
                exe_path: explorer.clone(),
                icon_key: explorer.to_ascii_lowercase(),
            });
        }
        result
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

pub fn run_system_action(action: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use std::process::Command;
        use windows::Win32::System::Shutdown::LockWorkStation;

        const DETACHED: u32 = 0x0000_0008 | 0x0000_0200 | 0x0800_0000;

        match action {
            "lock" => unsafe {
                LockWorkStation().map_err(|e| e.to_string())?;
            },
            "sleep" => {
                let _ = Command::new("rundll32.exe")
                    .args(["powrprof.dll,SetSuspendState", "0,1,0"])
                    .creation_flags(DETACHED)
                    .spawn();
            }
            "restart" => {
                let _ = Command::new("shutdown")
                    .args(["/r", "/t", "0"])
                    .creation_flags(DETACHED)
                    .spawn();
            }
            "shutdown" => {
                let _ = Command::new("shutdown")
                    .args(["/s", "/t", "0"])
                    .creation_flags(DETACHED)
                    .spawn();
            }
            "explorer" => {
                let _ = Command::new("explorer.exe")
                    .creation_flags(DETACHED)
                    .spawn();
            }
            "settings" => {
                crate::windows_mgr::launch_app("ms-settings:", false)?;
            }
            "taskmgr" => {
                let _ = Command::new("explorer.exe")
                    .arg(r"C:\Windows\System32\Taskmgr.exe")
                    .creation_flags(DETACHED)
                    .spawn();
            }
            "recycle_bin" => {
                let _ = Command::new("explorer.exe")
                    .arg("shell:RecycleBinFolder")
                    .creation_flags(DETACHED)
                    .spawn();
            }
            _ => return Err("Acción desconocida".to_string()),
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = action;
        Ok(())
    }
}

pub fn read_clipboard_text() -> Option<String> {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::System::DataExchange::{
            CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
        };
        use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};

        const CF_UNICODETEXT: u32 = 13;
        unsafe {
            if IsClipboardFormatAvailable(CF_UNICODETEXT).is_err() {
                return None;
            }
            OpenClipboard(HWND::default()).ok()?;
            let result = (|| -> Option<String> {
                let handle = GetClipboardData(CF_UNICODETEXT).ok()?;
                let hmem = windows::Win32::Foundation::HGLOBAL(handle.0);
                let size_bytes = GlobalSize(hmem);
                if size_bytes < 2 {
                    return None;
                }
                let ptr = GlobalLock(hmem) as *const u16;
                if ptr.is_null() {
                    return None;
                }
                let max_u16 = (size_bytes / 2).min(65_536);
                let slice = std::slice::from_raw_parts(ptr, max_u16);
                let len = slice.iter().position(|&c| c == 0).unwrap_or(max_u16);
                let text = String::from_utf16_lossy(&slice[..len]);
                let _ = GlobalUnlock(hmem);
                Some(text)
            })();
            let _ = CloseClipboard();
            result
        }
    }
    #[cfg(not(windows))]
    {
        None
    }
}

pub fn write_clipboard_text(text: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::{HANDLE, HGLOBAL, HWND};
        use windows::Win32::System::DataExchange::{
            CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
        };
        use windows::Win32::System::Memory::{
            GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock,
        };

        const CF_UNICODETEXT: u32 = 13;
        let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        let bytes = wide.len() * std::mem::size_of::<u16>();

        unsafe {
            OpenClipboard(HWND::default()).map_err(|e| e.to_string())?;
            let _ = EmptyClipboard();
            let hmem: HGLOBAL = match GlobalAlloc(GMEM_MOVEABLE, bytes) {
                Ok(h) => h,
                Err(e) => {
                    let _ = CloseClipboard();
                    return Err(e.to_string());
                }
            };
            let ptr = GlobalLock(hmem) as *mut u16;
            if ptr.is_null() {
                let _ = CloseClipboard();
                return Err("No se pudo bloquear memoria del portapapeles".to_string());
            }
            std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
            let _ = GlobalUnlock(hmem);
            let res = SetClipboardData(CF_UNICODETEXT, HANDLE(hmem.0));
            let _ = CloseClipboard();
            res.map_err(|e| e.to_string())?;
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = text;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fuzzy_matches_with_accents_and_ranking() {
        assert_eq!(fold_accents("Configuración"), "configuracion");
        let exact = fuzzy_score("configuracion", "Configuración").unwrap();
        let prefix = fuzzy_score("conf", "Configuración").unwrap();
        let subseq = fuzzy_score("cfg", "Configuración").unwrap();
        assert!(exact > prefix);
        assert!(prefix > subseq);
        assert!(fuzzy_score("xyz", "Spotify").is_none());
    }

    #[test]
    fn math_eval_handles_precedence_and_symbols() {
        assert_eq!(format_math_result(eval_math_expr("145 * 1.21").unwrap()), "175.45");
        assert_eq!(format_math_result(eval_math_expr("2 + 3 × (4 - 1)").unwrap()), "11");
        assert_eq!(format_math_result(eval_math_expr("2^10").unwrap()), "1024");
        assert_eq!(format_math_result(eval_math_expr("10 ÷ 4").unwrap()), "2.5");
        assert!(eval_math_expr("1 / 0").is_none());
        assert!(eval_math_expr("spotify").is_none());
    }

    #[test]
    fn url_detection_works() {
        assert_eq!(
            detect_url("github.com/Ranojay1/Horizon"),
            Some("https://github.com/Ranojay1/Horizon".to_string())
        );
        assert_eq!(
            detect_url("https://cubenet.es"),
            Some("https://cubenet.es".to_string())
        );
        assert!(detect_url("hola mundo").is_none());
        assert!(detect_url("1.21").is_none());
    }

    #[test]
    fn search_prioritizes_calc_and_matches_apps() {
        let apps = vec![LauncherApp {
            name: "Spotify".to_string(),
            path: "spotify:".to_string(),
            target_exe: None,
            icon_key: "spotify".to_string(),
        }];
        let res = build_search_results("spot", &[], &apps, &HashMap::new(), 8);
        assert_eq!(res[0].title, "Spotify");

        let calc = build_search_results("10+5", &[], &apps, &HashMap::new(), 8);
        assert_eq!(calc[0].badge, "CALC");
        assert_eq!(calc[0].title, "= 15");
    }
}
