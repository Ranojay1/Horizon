use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

static SHELF_LOCK: Mutex<()> = Mutex::new(());

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ShelfItem {
    pub id: String,
    pub path: String,
    pub name: String,
    pub is_dir: bool,
    pub ext: String,
    pub size_bytes: u64,
    pub added_at_ms: u64,
    #[serde(default = "default_true")]
    pub exists: bool,
    #[serde(default)]
    pub text_snippet: Option<String>,
    #[serde(default)]
    pub child_count: Option<usize>,
    #[serde(default)]
    pub icon_key: Option<String>,
}

fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn shelf_file_path() -> Option<PathBuf> {
    Some(crate::storage::horizon_data_dir()?.join("zenith-shelf.json"))
}

fn is_text_ext(ext: &str) -> bool {
    matches!(
        ext,
        "txt"
            | "md"
            | "json"
            | "toml"
            | "yaml"
            | "yml"
            | "xml"
            | "csv"
            | "log"
            | "ini"
            | "cfg"
            | "rs"
            | "ts"
            | "tsx"
            | "js"
            | "py"
            | "ps1"
            | "bat"
            | "sh"
            | "html"
            | "css"
            | "sql"
    )
}

fn build_text_snippet(path: &Path) -> Option<String> {
    let file = File::open(path).ok()?;
    let mut buf = Vec::with_capacity(1024);
    file.take(2048).read_to_end(&mut buf).ok()?;
    if buf.iter().take(256).any(|&b| b == 0) {
        return None;
    }
    let text = String::from_utf8_lossy(&buf);
    let line = text.lines().map(str::trim).find(|l| !l.is_empty())?;
    let mut cut: String = line.chars().take(80).collect();
    if line.chars().count() > 80 {
        cut.push('…');
    }
    Some(cut)
}

pub fn format_file_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{} B", bytes)
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else if bytes < 1024 * 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else {
        format!("{:.2} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    }
}

fn read_shelf_from_disk() -> Vec<ShelfItem> {
    let Some(path) = shelf_file_path() else {
        return Vec::new();
    };
    let Ok(bytes) = fs::read(path) else {
        return Vec::new();
    };
    serde_json::from_slice(&bytes).unwrap_or_default()
}

fn write_shelf_to_disk(items: &[ShelfItem]) -> Result<(), String> {
    let path = shelf_file_path().ok_or_else(|| "No config directory found".to_string())?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let clean: Vec<ShelfItem> = items
        .iter()
        .map(|it| ShelfItem {
            text_snippet: None,
            child_count: None,
            icon_key: None,
            ..it.clone()
        })
        .collect();
    let json = serde_json::to_vec_pretty(&clean).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, &json).map_err(|e| e.to_string())?;
    if fs::rename(&tmp, &path).is_err() {
        fs::write(&path, &json).map_err(|e| e.to_string())?;
        let _ = fs::remove_file(&tmp);
    }
    Ok(())
}

fn refresh_meta(item: &mut ShelfItem) {
    let pb = PathBuf::from(&item.path);
    match fs::metadata(&pb) {
        Ok(meta) => {
            item.exists = true;
            item.is_dir = meta.is_dir();
            item.size_bytes = if item.is_dir { 0 } else { meta.len() };
            if item.is_dir {
                item.child_count = fs::read_dir(&pb).ok().map(|rd| rd.count());
                item.text_snippet = None;
            } else {
                item.child_count = None;
                item.text_snippet = is_text_ext(&item.ext)
                    .then(|| build_text_snippet(&pb))
                    .flatten();
            }
            let key = item.path.trim().to_ascii_lowercase();
            let _ = crate::icons::get_icon_for_path(&item.path);
            item.icon_key = Some(key);
        }
        Err(_) => {
            item.exists = false;
            item.child_count = None;
            item.text_snippet = None;
            item.icon_key = None;
        }
    }
}

fn build_item(raw_path: &str, seq: u64) -> Option<ShelfItem> {
    let trimmed = raw_path.trim().trim_matches('"').trim();
    if trimmed.is_empty() {
        return None;
    }
    let pb = PathBuf::from(trimmed);
    let meta = fs::metadata(&pb).ok()?;
    let is_dir = meta.is_dir();
    let name = pb
        .file_name()
        .and_then(|s| s.to_str())
        .map(ToString::to_string)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| trimmed.to_string());
    let ext = if is_dir {
        String::new()
    } else {
        pb.extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase()
    };
    let ts = now_epoch_ms();
    Some(ShelfItem {
        id: format!("sh-{}-{}", ts, seq),
        path: pb.to_string_lossy().to_string(),
        name,
        is_dir,
        ext,
        size_bytes: if is_dir { 0 } else { meta.len() },
        added_at_ms: ts,
        exists: true,
        text_snippet: None,
        child_count: None,
        icon_key: None,
    })
}

pub fn get_shelf_items() -> Vec<ShelfItem> {
    let _guard = SHELF_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut items = read_shelf_from_disk();
    for it in &mut items {
        refresh_meta(it);
    }
    items
}

pub fn add_shelf_paths(paths: &[String]) -> Result<Vec<ShelfItem>, String> {
    let _guard = SHELF_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut current = read_shelf_from_disk();
    for (idx, raw) in paths.iter().rev().enumerate() {
        let Some(new_item) = build_item(raw, idx as u64) else {
            continue;
        };
        let norm_new = new_item.path.trim().to_ascii_lowercase();
        current.retain(|e| e.path.trim().to_ascii_lowercase() != norm_new);
        current.insert(0, new_item);
    }
    if current.len() > 60 {
        current.truncate(60);
    }
    for it in &mut current {
        refresh_meta(it);
    }
    write_shelf_to_disk(&current)?;
    Ok(current)
}

pub fn remove_shelf_item(id: &str) -> Result<Vec<ShelfItem>, String> {
    let _guard = SHELF_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut current = read_shelf_from_disk();
    current.retain(|it| it.id != id);
    for it in &mut current {
        refresh_meta(it);
    }
    write_shelf_to_disk(&current)?;
    Ok(current)
}

pub fn clear_shelf_items() -> Result<Vec<ShelfItem>, String> {
    let _guard = SHELF_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    write_shelf_to_disk(&[])?;
    Ok(Vec::new())
}

pub fn open_shelf_item(path: &str) -> Result<(), String> {
    let trimmed = path.trim();
    if trimmed.is_empty() || !Path::new(trimmed).exists() {
        return Err("El archivo ya no existe en esta ruta".to_string());
    }
    crate::windows_mgr::launch_app(trimmed, false)
}

pub fn reveal_in_explorer(path: &str) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED: u32 = 0x0000_0008 | 0x0000_0200 | 0x0800_0000;
        let _ = std::process::Command::new("explorer.exe")
            .arg(format!("/select,{}", path))
            .creation_flags(DETACHED)
            .spawn();
    }
    #[cfg(not(windows))]
    let _ = path;
}

/// Opens a native Windows file picker (`IFileOpenDialog`) and returns selected file paths.
pub fn pick_files_dialog() -> Vec<String> {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
            CoTaskMemFree,
        };
        use windows::Win32::UI::Shell::{
            FOS_ALLOWMULTISELECT, FOS_FILEMUSTEXIST, FileOpenDialog, IFileOpenDialog,
            SIGDN_FILESYSPATH,
        };
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let Ok(dialog): Result<IFileOpenDialog, _> =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)
        else {
            return Vec::new();
        };
        if let Ok(opts) = dialog.GetOptions() {
            let _ = dialog.SetOptions(opts | FOS_ALLOWMULTISELECT | FOS_FILEMUSTEXIST);
        }
        if dialog.Show(None).is_err() {
            return Vec::new();
        }
        let Ok(results) = dialog.GetResults() else {
            return Vec::new();
        };
        let Ok(count) = results.GetCount() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for i in 0..count {
            if let Ok(item) = results.GetItemAt(i)
                && let Ok(pw) = item.GetDisplayName(SIGDN_FILESYSPATH)
            {
                if let Ok(s) = pw.to_string() {
                    out.push(s);
                }
                CoTaskMemFree(Some(pw.0 as *const _));
            }
        }
        out
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_human_file_sizes() {
        assert_eq!(format_file_size(512), "512 B");
        assert_eq!(format_file_size(2048), "2.0 KB");
        assert_eq!(format_file_size(5 * 1024 * 1024), "5.0 MB");
    }
}
