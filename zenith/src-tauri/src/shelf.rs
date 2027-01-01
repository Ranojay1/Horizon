use base64::{engine::general_purpose::STANDARD, Engine as _};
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

#[derive(Debug, Clone, Serialize, Deserialize)]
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
    pub child_preview: Vec<String>,
    #[serde(default)]
    pub modified_ms: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct FolderChild {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub ext: String,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct ShelfPreview {
    pub kind: String,
    pub data_url: Option<String>,
    pub text_content: Option<String>,
    pub text_truncated: bool,
    pub children: Vec<FolderChild>,
    pub total_children: usize,
    pub modified_ms: Option<u64>,
    pub size_bytes: u64,
    pub note: Option<String>,
}

fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn system_time_to_ms(t: SystemTime) -> Option<u64> {
    t.duration_since(UNIX_EPOCH).ok().map(|d| d.as_millis() as u64)
}

fn horizon_data_dir() -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("LOCALAPPDATA").map(PathBuf::from))
        .or_else(|| {
            std::env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join("AppData\\Roaming"))
        })?;
    Some(base.join("Horizon"))
}

fn shelf_file_path() -> Option<PathBuf> {
    horizon_data_dir().map(|d| d.join("zenith-shelf.json"))
}

fn is_text_ext(ext: &str) -> bool {
    matches!(
        ext,
        "txt"
            | "md"
            | "markdown"
            | "json"
            | "toml"
            | "yaml"
            | "yml"
            | "xml"
            | "csv"
            | "log"
            | "ini"
            | "cfg"
            | "conf"
            | "env"
            | "rs"
            | "ts"
            | "tsx"
            | "js"
            | "jsx"
            | "mjs"
            | "cjs"
            | "py"
            | "ps1"
            | "bat"
            | "cmd"
            | "sh"
            | "html"
            | "htm"
            | "css"
            | "scss"
            | "sql"
            | "c"
            | "cpp"
            | "h"
            | "hpp"
            | "cs"
            | "java"
            | "go"
            | "rb"
            | "php"
            | "gitignore"
    )
}

fn image_mime(ext: &str) -> Option<&'static str> {
    match ext {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "webp" => Some("image/webp"),
        "gif" => Some("image/gif"),
        "svg" => Some("image/svg+xml"),
        "bmp" => Some("image/bmp"),
        "ico" => Some("image/x-icon"),
        _ => None,
    }
}

fn audio_mime(ext: &str) -> Option<&'static str> {
    match ext {
        "wav" => Some("audio/wav"),
        "mp3" => Some("audio/mpeg"),
        "ogg" => Some("audio/ogg"),
        "m4a" => Some("audio/mp4"),
        "flac" => Some("audio/flac"),
        "aac" => Some("audio/aac"),
        "opus" => Some("audio/opus"),
        _ => None,
    }
}

fn video_mime(ext: &str) -> Option<&'static str> {
    match ext {
        "mp4" | "m4v" => Some("video/mp4"),
        "webm" => Some("video/webm"),
        "mov" => Some("video/quicktime"),
        _ => None,
    }
}

fn read_text_head(path: &Path, max_bytes: usize) -> Option<(String, bool)> {
    let file = File::open(path).ok()?;
    let mut buf = Vec::with_capacity(max_bytes.min(8192));
    let mut reader = file.take((max_bytes + 1) as u64);
    if reader.read_to_end(&mut buf).is_err() {
        return None;
    }
    let truncated = buf.len() > max_bytes;
    if truncated {
        buf.truncate(max_bytes);
    }
    // Reject obvious binary buffers containing NUL bytes
    if buf.iter().take(512).any(|&b| b == 0) {
        return None;
    }
    Some((String::from_utf8_lossy(&buf).to_string(), truncated))
}

fn build_text_snippet(path: &Path) -> Option<String> {
    let (raw, _) = read_text_head(path, 4096)?;
    let mut lines = Vec::new();
    let mut total_chars = 0usize;
    for line in raw.lines() {
        let trimmed_end = line.trim_end();
        if trimmed_end.trim().is_empty() {
            continue;
        }
        lines.push(trimmed_end.to_string());
        total_chars += trimmed_end.chars().count() + 1;
        if lines.len() >= 4 || total_chars >= 240 {
            break;
        }
    }
    if lines.is_empty() {
        None
    } else {
        let joined = lines.join("\n");
        if joined.chars().count() > 260 {
            let cut: String = joined.chars().take(260).collect();
            Some(format!("{}…", cut))
        } else {
            Some(joined)
        }
    }
}

fn read_folder_summary(path: &Path) -> (usize, Vec<String>) {
    let Ok(entries) = fs::read_dir(path) else {
        return (0, Vec::new());
    };
    let mut dirs = Vec::new();
    let mut files = Vec::new();
    let mut count = 0usize;

    for entry in entries.flatten() {
        count += 1;
        let name = entry.file_name().to_string_lossy().to_string();
        if name.is_empty() {
            continue;
        }
        let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
        if is_dir {
            if dirs.len() < 4 {
                dirs.push(format!("{}/", name));
            }
        } else if files.len() < 4 {
            files.push(name);
        }
    }

    dirs.sort_by_key(|s| s.to_ascii_lowercase());
    files.sort_by_key(|s| s.to_ascii_lowercase());
    let mut combined = dirs;
    combined.extend(files);
    combined.truncate(3);
    (count, combined)
}

fn read_shelf_from_disk() -> Vec<ShelfItem> {
    let Some(path) = shelf_file_path() else {
        return Vec::new();
    };
    let Ok(bytes) = fs::read(path) else {
        return Vec::new();
    };
    serde_json::from_slice::<Vec<ShelfItem>>(&bytes).unwrap_or_default()
}

fn write_shelf_to_disk(items: &[ShelfItem]) -> Result<(), String> {
    let path = shelf_file_path().ok_or_else(|| "No APPDATA directory found".to_string())?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let clean: Vec<ShelfItem> = items
        .iter()
        .map(|item| ShelfItem {
            text_snippet: None,
            child_count: None,
            child_preview: Vec::new(),
            modified_ms: None,
            ..item.clone()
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

fn refresh_item_meta(item: &mut ShelfItem) {
    let pb = PathBuf::from(&item.path);
    match fs::metadata(&pb) {
        Ok(meta) => {
            item.exists = true;
            item.is_dir = meta.is_dir();
            item.size_bytes = if item.is_dir { 0 } else { meta.len() };
            item.modified_ms = meta.modified().ok().and_then(system_time_to_ms);
            if item.is_dir {
                let (cnt, preview) = read_folder_summary(&pb);
                item.child_count = Some(cnt);
                item.child_preview = preview;
                item.text_snippet = None;
            } else {
                item.child_count = None;
                item.child_preview.clear();
                if is_text_ext(&item.ext) {
                    item.text_snippet = build_text_snippet(&pb);
                } else {
                    item.text_snippet = None;
                }
            }
        }
        Err(_) => {
            item.exists = false;
            item.text_snippet = None;
            item.child_count = None;
            item.child_preview.clear();
        }
    }
}

fn build_shelf_item(raw_path: &str, seq: u64) -> Option<ShelfItem> {
    let trimmed = raw_path.trim().trim_matches('"').trim();
    if trimmed.is_empty() {
        return None;
    }
    let pb = PathBuf::from(trimmed);
    let meta = fs::metadata(&pb).ok()?;
    let is_dir = meta.is_dir();
    let size_bytes = if is_dir { 0 } else { meta.len() };
    let name = pb
        .file_name()
        .and_then(|s| s.to_str())
        .map(|s| s.to_string())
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
        size_bytes,
        added_at_ms: ts,
        exists: true,
        text_snippet: None,
        child_count: None,
        child_preview: Vec::new(),
        modified_ms: meta.modified().ok().and_then(system_time_to_ms),
    })
}

#[cfg(windows)]
fn extract_shell_thumbnail_png(
    path: &str,
    max_w: i32,
    max_h: i32,
    thumbnail_only: bool,
) -> Option<String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::SIZE;
    use windows::Win32::Graphics::Gdi::{
        DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO,
        BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HGDIOBJ,
    };
    use windows::Win32::System::Com::{
        CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::UI::Shell::{
        IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_BIGGERSIZEOK,
        SIIGBF_THUMBNAILONLY,
    };

    let wide: Vec<u16> = std::ffi::OsStr::new(path)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    unsafe {
        let co_hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let did_init = co_hr.is_ok();

        let res = (|| -> Option<String> {
            let factory: IShellItemImageFactory =
                SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None).ok()?;
            let flags = if thumbnail_only {
                SIIGBF_THUMBNAILONLY | SIIGBF_BIGGERSIZEOK
            } else {
                SIIGBF_BIGGERSIZEOK
            };
            let hbm = factory
                .GetImage(
                    SIZE {
                        cx: max_w,
                        cy: max_h,
                    },
                    flags,
                )
                .ok()?;

            let mut bm = BITMAP::default();
            let got = GetObjectW(
                HGDIOBJ(hbm.0),
                std::mem::size_of::<BITMAP>() as i32,
                Some(&mut bm as *mut BITMAP as *mut _),
            );
            if got == 0 || bm.bmWidth <= 0 || bm.bmHeight <= 0 {
                let _ = DeleteObject(HGDIOBJ(hbm.0));
                return None;
            }

            let w = bm.bmWidth;
            let h = bm.bmHeight;
            let mut bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };

            let mut bgra = vec![0u8; (w as usize) * (h as usize) * 4];
            let hdc = GetDC(None);
            let lines = if !hdc.0.is_null() {
                GetDIBits(
                    hdc,
                    hbm,
                    0,
                    h as u32,
                    Some(bgra.as_mut_ptr() as *mut _),
                    &mut bmi,
                    DIB_RGB_COLORS,
                )
            } else {
                0
            };
            if !hdc.0.is_null() {
                let _ = ReleaseDC(None, hdc);
            }
            let _ = DeleteObject(HGDIOBJ(hbm.0));

            if lines == 0 {
                return None;
            }

            let has_alpha = bgra.chunks_exact(4).any(|px| px[3] != 0);
            let mut rgba = Vec::with_capacity(bgra.len());
            for px in bgra.chunks_exact(4) {
                rgba.push(px[2]);
                rgba.push(px[1]);
                rgba.push(px[0]);
                rgba.push(if has_alpha { px[3] } else { 255 });
            }

            let mut png_bytes = Vec::new();
            {
                let mut encoder = png::Encoder::new(&mut png_bytes, w as u32, h as u32);
                encoder.set_color(png::ColorType::Rgba);
                encoder.set_depth(png::BitDepth::Eight);
                encoder.set_compression(png::Compression::Fast);
                let mut writer = encoder.write_header().ok()?;
                writer.write_image_data(&rgba).ok()?;
            }

            Some(format!("data:image/png;base64,{}", STANDARD.encode(&png_bytes)))
        })();

        if did_init {
            CoUninitialize();
        }
        res
    }
}

#[cfg(not(windows))]
fn extract_shell_thumbnail_png(
    _path: &str,
    _max_w: i32,
    _max_h: i32,
    _thumbnail_only: bool,
) -> Option<String> {
    None
}

fn read_data_url(path: &Path, mime: &str, max_bytes: usize) -> Option<String> {
    let meta = fs::metadata(path).ok()?;
    if meta.len() > max_bytes as u64 {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    Some(format!("data:{};base64,{}", mime, STANDARD.encode(&bytes)))
}

#[tauri::command]
pub async fn get_shelf_thumbnail(path: String) -> Result<Option<String>, String> {
    tokio::task::spawn_blocking(move || -> Option<String> {
        let trimmed = path.trim();
        let pb = PathBuf::from(trimmed);
        let meta = fs::metadata(&pb).ok()?;
        if meta.is_dir() {
            return extract_shell_thumbnail_png(trimmed, 128, 128, false);
        }
        let ext = pb
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();

        if let Some(mime) = image_mime(&ext) {
            if meta.len() <= 450 * 1024 || ext == "svg" {
                if let Some(url) = read_data_url(&pb, mime, 1024 * 1024) {
                    return Some(url);
                }
            }
            return extract_shell_thumbnail_png(trimmed, 160, 160, true)
                .or_else(|| extract_shell_thumbnail_png(trimmed, 128, 128, false));
        }

        if video_mime(&ext).is_some() {
            return extract_shell_thumbnail_png(trimmed, 160, 160, true)
                .or_else(|| extract_shell_thumbnail_png(trimmed, 128, 128, false));
        }

        extract_shell_thumbnail_png(trimmed, 128, 128, false)
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_shelf_preview(path: String) -> Result<ShelfPreview, String> {
    tokio::task::spawn_blocking(move || -> Result<ShelfPreview, String> {
        let trimmed = path.trim();
        let pb = PathBuf::from(trimmed);
        let meta = fs::metadata(&pb)
            .map_err(|_| "El archivo o carpeta no existe en esta ruta".to_string())?;
        let modified_ms = meta.modified().ok().and_then(system_time_to_ms);

        if meta.is_dir() {
            let Ok(entries) = fs::read_dir(&pb) else {
                return Err("No se pudo leer el contenido de la carpeta".to_string());
            };
            let mut children = Vec::new();
            let mut total_children = 0usize;

            for entry in entries.flatten() {
                total_children += 1;
                if children.len() >= 120 {
                    continue;
                }
                let child_path = entry.path();
                let name = entry.file_name().to_string_lossy().to_string();
                let cmeta = entry.metadata().ok();
                let is_dir = cmeta.as_ref().map(|m| m.is_dir()).unwrap_or(false);
                let size_bytes = if is_dir {
                    0
                } else {
                    cmeta.as_ref().map(|m| m.len()).unwrap_or(0)
                };
                let ext = if is_dir {
                    String::new()
                } else {
                    child_path
                        .extension()
                        .and_then(|s| s.to_str())
                        .unwrap_or("")
                        .to_ascii_lowercase()
                };
                children.push(FolderChild {
                    name,
                    path: child_path.to_string_lossy().to_string(),
                    is_dir,
                    ext,
                    size_bytes,
                });
            }

            children.sort_by(|a, b| match (a.is_dir, b.is_dir) {
                (true, false) => std::cmp::Ordering::Less,
                (false, true) => std::cmp::Ordering::Greater,
                _ => a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()),
            });
            children.truncate(80);

            return Ok(ShelfPreview {
                kind: "folder".to_string(),
                data_url: None,
                text_content: None,
                text_truncated: false,
                children,
                total_children,
                modified_ms,
                size_bytes: 0,
                note: None,
            });
        }

        let size_bytes = meta.len();
        let ext = pb
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();

        if let Some(mime) = image_mime(&ext) {
            if let Some(url) = read_data_url(&pb, mime, 12 * 1024 * 1024) {
                return Ok(ShelfPreview {
                    kind: "image".to_string(),
                    data_url: Some(url),
                    text_content: None,
                    text_truncated: false,
                    children: Vec::new(),
                    total_children: 0,
                    modified_ms,
                    size_bytes,
                    note: None,
                });
            }
            return Ok(ShelfPreview {
                kind: "image".to_string(),
                data_url: extract_shell_thumbnail_png(trimmed, 480, 320, true),
                text_content: None,
                text_truncated: false,
                children: Vec::new(),
                total_children: 0,
                modified_ms,
                size_bytes,
                note: Some("Imagen superior a 12 MB: mostrando miniatura".to_string()),
            });
        }

        if let Some(mime) = audio_mime(&ext) {
            if let Some(url) = read_data_url(&pb, mime, 24 * 1024 * 1024) {
                return Ok(ShelfPreview {
                    kind: "audio".to_string(),
                    data_url: Some(url),
                    text_content: None,
                    text_truncated: false,
                    children: Vec::new(),
                    total_children: 0,
                    modified_ms,
                    size_bytes,
                    note: None,
                });
            }
            return Ok(ShelfPreview {
                kind: "audio".to_string(),
                data_url: None,
                text_content: None,
                text_truncated: false,
                children: Vec::new(),
                total_children: 0,
                modified_ms,
                size_bytes,
                note: Some("Audio superior a 24 MB: ábrelo con el reproductor de Windows".to_string()),
            });
        }

        if let Some(mime) = video_mime(&ext) {
            if let Some(url) = read_data_url(&pb, mime, 35 * 1024 * 1024) {
                return Ok(ShelfPreview {
                    kind: "video".to_string(),
                    data_url: Some(url),
                    text_content: None,
                    text_truncated: false,
                    children: Vec::new(),
                    total_children: 0,
                    modified_ms,
                    size_bytes,
                    note: None,
                });
            }
            return Ok(ShelfPreview {
                kind: "other".to_string(),
                data_url: extract_shell_thumbnail_png(trimmed, 480, 320, true),
                text_content: None,
                text_truncated: false,
                children: Vec::new(),
                total_children: 0,
                modified_ms,
                size_bytes,
                note: Some("Vídeo superior a 35 MB: ábrelo directamente en Windows".to_string()),
            });
        }

        if is_text_ext(&ext) {
            if let Some((content, truncated)) = read_text_head(&pb, 48 * 1024) {
                return Ok(ShelfPreview {
                    kind: "text".to_string(),
                    data_url: None,
                    text_content: Some(content),
                    text_truncated: truncated,
                    children: Vec::new(),
                    total_children: 0,
                    modified_ms,
                    size_bytes,
                    note: None,
                });
            }
        }

        let thumb = extract_shell_thumbnail_png(trimmed, 360, 240, true)
            .or_else(|| extract_shell_thumbnail_png(trimmed, 192, 192, false));
        Ok(ShelfPreview {
            kind: "other".to_string(),
            data_url: thumb,
            text_content: None,
            text_truncated: false,
            children: Vec::new(),
            total_children: 0,
            modified_ms,
            size_bytes,
            note: None,
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn get_shelf_items() -> Vec<ShelfItem> {
    let _guard = SHELF_LOCK.lock();
    let mut items = read_shelf_from_disk();
    for item in &mut items {
        refresh_item_meta(item);
    }
    items
}

#[tauri::command]
pub fn add_shelf_paths(paths: Vec<String>) -> Result<Vec<ShelfItem>, String> {
    let _guard = SHELF_LOCK.lock();
    let mut current = read_shelf_from_disk();

    for (idx, raw) in paths.into_iter().rev().enumerate() {
        let Some(new_item) = build_shelf_item(&raw, idx as u64) else {
            continue;
        };
        let norm_new = new_item.path.trim().to_ascii_lowercase();
        current.retain(|existing| existing.path.trim().to_ascii_lowercase() != norm_new);
        current.insert(0, new_item);
    }

    if current.len() > 60 {
        current.truncate(60);
    }

    for item in &mut current {
        refresh_item_meta(item);
    }

    write_shelf_to_disk(&current)?;
    Ok(current)
}

#[tauri::command]
pub fn remove_shelf_item(id: String) -> Result<Vec<ShelfItem>, String> {
    let _guard = SHELF_LOCK.lock();
    let mut current = read_shelf_from_disk();
    current.retain(|item| item.id != id);
    for item in &mut current {
        refresh_item_meta(item);
    }
    write_shelf_to_disk(&current)?;
    Ok(current)
}

#[tauri::command]
pub fn clear_shelf_items() -> Result<Vec<ShelfItem>, String> {
    let _guard = SHELF_LOCK.lock();
    let empty: Vec<ShelfItem> = Vec::new();
    write_shelf_to_disk(&empty)?;
    Ok(empty)
}

#[tauri::command]
pub fn open_shelf_item(path: String) -> Result<(), String> {
    let trimmed = path.trim();
    if trimmed.is_empty() || !Path::new(trimmed).exists() {
        return Err("El archivo o carpeta ya no existe en esa ruta".to_string());
    }

    #[cfg(windows)]
    {
        if crate::mem_opt::explorer_shell_execute("open", trimmed, None, None) {
            return Ok(());
        }
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

        let op: Vec<u16> = std::ffi::OsStr::new("open")
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let tgt: Vec<u16> = std::ffi::OsStr::new(trimmed)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();

        unsafe {
            let h = ShellExecuteW(
                HWND::default(),
                PCWSTR(op.as_ptr()),
                PCWSTR(tgt.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            );
            if (h.0 as isize) <= 32 {
                return Err(format!("Windows no pudo abrir «{}»", trimmed));
            }
        }
        Ok(())
    }

    #[cfg(not(windows))]
    {
        Err("Solo soportado en Windows".to_string())
    }
}

#[tauri::command]
pub fn reveal_shelf_item(path: String) -> Result<(), String> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Err("Ruta vacía".to_string());
    }

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED: u32 = 0x0000_0008 | 0x0000_0200 | 0x0800_0000;

        let cleaned = trimmed.replace('"', "");
        std::process::Command::new("explorer.exe")
            .raw_arg(format!("/select,\"{}\"", cleaned))
            .creation_flags(DETACHED)
            .spawn()
            .map_err(|e| format!("No se pudo abrir el Explorador: {}", e))?;
        Ok(())
    }

    #[cfg(not(windows))]
    {
        Err("Solo soportado en Windows".to_string())
    }
}

#[tauri::command]
pub async fn pick_shelf_entries(pick_folders: bool) -> Result<Vec<String>, String> {
    #[cfg(windows)]
    {
        tokio::task::spawn_blocking(move || -> Result<Vec<String>, String> {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;

            let dialog_block = if pick_folders {
                r#"$d = New-Object System.Windows.Forms.FolderBrowserDialog
$d.Description = 'Selecciona una carpeta para acceso rápido en Zenith'
$d.UseDescriptionForTitle = $true
if ($d.ShowDialog($owner) -eq [System.Windows.Forms.DialogResult]::OK -and $d.SelectedPath) {
  Write-Output $d.SelectedPath
}"#
            } else {
                r#"$d = New-Object System.Windows.Forms.OpenFileDialog
$d.Title = 'Selecciona archivos para acceso rápido en Zenith'
$d.Multiselect = $true
if ($d.ShowDialog($owner) -eq [System.Windows.Forms.DialogResult]::OK) {
  $d.FileNames | ForEach-Object { Write-Output $_ }
}"#
            };

            let script = format!(
                r#"[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
[System.Windows.Forms.Application]::EnableVisualStyles()
$owner = New-Object System.Windows.Forms.Form
$owner.TopMost = $true
$owner.StartPosition = 'Manual'
$owner.Location = New-Object System.Drawing.Point(-32000, -32000)
$owner.Size = New-Object System.Drawing.Size(1, 1)
$owner.ShowInTaskbar = $false
$owner.Show() | Out-Null
$owner.Activate() | Out-Null
{dialog_block}
$owner.Dispose()"#
            );

            let output = std::process::Command::new("powershell.exe")
                .args([
                    "-NoProfile",
                    "-STA",
                    "-WindowStyle",
                    "Hidden",
                    "-Command",
                    &script,
                ])
                .creation_flags(CREATE_NO_WINDOW)
                .output()
                .map_err(|e| format!("No se pudo abrir el selector: {}", e))?;

            let stdout = String::from_utf8_lossy(&output.stdout);
            let paths = stdout
                .lines()
                .map(|l| l.trim().to_string())
                .filter(|l| !l.is_empty())
                .collect();
            Ok(paths)
        })
        .await
        .map_err(|e| e.to_string())?
    }

    #[cfg(not(windows))]
    {
        let _ = pick_folders;
        Ok(Vec::new())
    }
}

#[tauri::command]
pub async fn start_shelf_drag(
    window: tauri::WebviewWindow,
    path: String,
) -> Result<String, String> {
    let trimmed = path.trim().to_string();
    if trimmed.is_empty() || !Path::new(&trimmed).exists() {
        return Err("El archivo o carpeta ya no existe en esa ruta".to_string());
    }

    #[cfg(windows)]
    {
        let (tx, rx) = tokio::sync::oneshot::channel::<Result<String, String>>();
        let win_for_main = window.clone();

        window
            .run_on_main_thread(move || {
                use std::os::windows::ffi::OsStrExt;
                use windows::core::{Interface, PCWSTR};
                use windows::Win32::Foundation::{COLORREF, HWND, POINT, SIZE};
                use windows::Win32::Graphics::Gdi::{BITMAP, DeleteObject, GetObjectW, HGDIOBJ};
                use windows::Win32::System::Com::{
                    CLSCTX_INPROC_SERVER, CoCreateInstance, IDataObject,
                };
                use windows::Win32::System::Ole::{
                    DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_NONE, IDropSource, OleInitialize,
                    OleUninitialize,
                };
                use windows::Win32::UI::Input::KeyboardAndMouse::{
                    GetAsyncKeyState, ReleaseCapture,
                };
                use windows::Win32::UI::Shell::{
                    BHID_DataObject, CLSID_DragDropHelper, IDragSourceHelper, IShellItem,
                    IShellItemImageFactory, SHCreateItemFromParsingName, SHDoDragDrop, SHDRAGIMAGE,
                    SIIGBF_BIGGERSIZEOK,
                };

                struct OutboundDragGuard {
                    win: tauri::WebviewWindow,
                }
                impl Drop for OutboundDragGuard {
                    fn drop(&mut self) {
                        crate::overlay::set_outbound_drag_active(false);
                        crate::overlay::enforce_click_through(&self.win, false);
                    }
                }

                let left_held = unsafe { GetAsyncKeyState(0x01) < 0 };
                if !left_held {
                    let _ = tx.send(Ok("cancelled".to_string()));
                    return;
                }

                crate::overlay::set_outbound_drag_active(true);
                let _guard = OutboundDragGuard {
                    win: win_for_main.clone(),
                };
                crate::overlay::enforce_click_through(&win_for_main, true);

                let wide: Vec<u16> = std::ffi::OsStr::new(&trimmed)
                    .encode_wide()
                    .chain(std::iter::once(0))
                    .collect();

                let drag_res = unsafe {
                    let _ = ReleaseCapture();
                    let did_ole = OleInitialize(None).is_ok();

                    let inner = (|| -> Result<String, String> {
                        let shell_item: IShellItem =
                            SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None).map_err(|e| {
                                format!("No se pudo preparar el archivo para arrastrar: {}", e)
                            })?;

                        let data_object: IDataObject = shell_item
                            .BindToHandler(None, &BHID_DataObject)
                            .map_err(|e| {
                                format!("No se pudo crear el paquete de arrastre: {}", e)
                            })?;

                        if let Ok(factory) = shell_item.cast::<IShellItemImageFactory>() {
                            if let Ok(hbm) =
                                factory.GetImage(SIZE { cx: 96, cy: 96 }, SIIGBF_BIGGERSIZEOK)
                            {
                                let mut bm = BITMAP::default();
                                let got = GetObjectW(
                                    HGDIOBJ(hbm.0),
                                    std::mem::size_of::<BITMAP>() as i32,
                                    Some(&mut bm as *mut BITMAP as *mut _),
                                );
                                let mut helper_owns_bitmap = false;
                                if got != 0 && bm.bmWidth > 0 && bm.bmHeight > 0 {
                                    if let Ok(helper) = CoCreateInstance::<_, IDragSourceHelper>(
                                        &CLSID_DragDropHelper,
                                        None,
                                        CLSCTX_INPROC_SERVER,
                                    ) {
                                        let shdi = SHDRAGIMAGE {
                                            sizeDragImage: SIZE {
                                                cx: bm.bmWidth,
                                                cy: bm.bmHeight,
                                            },
                                            ptOffset: POINT {
                                                x: bm.bmWidth / 2,
                                                y: bm.bmHeight / 2,
                                            },
                                            hbmpDragImage: hbm,
                                            crColorKey: COLORREF(0xFFFF_FFFF),
                                        };
                                        if helper.InitializeFromBitmap(&shdi, &data_object).is_ok() {
                                            helper_owns_bitmap = true;
                                        }
                                    }
                                }
                                if !helper_owns_bitmap {
                                    let _ = DeleteObject(HGDIOBJ(hbm.0));
                                }
                            }
                        }

                        let effect = SHDoDragDrop(
                            HWND::default(),
                            &data_object,
                            None::<&IDropSource>,
                            DROPEFFECT_COPY | DROPEFFECT_LINK,
                        );

                        match effect {
                            Ok(eff) if eff != DROPEFFECT_NONE => Ok("dropped".to_string()),
                            Ok(_) => Ok("cancelled".to_string()),
                            Err(e) => Err(format!("Error durante el arrastre: {}", e)),
                        }
                    })();

                    if did_ole {
                        OleUninitialize();
                    }
                    inner
                };

                let _ = tx.send(drag_res);
            })
            .map_err(|e| e.to_string())?;

        rx.await.map_err(|_| "Arrastre cancelado".to_string())?
    }

    #[cfg(not(windows))]
    {
        let _ = window;
        Err("Solo soportado en Windows".to_string())
    }
}
