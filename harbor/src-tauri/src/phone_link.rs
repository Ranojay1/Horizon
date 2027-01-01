use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize)]
pub struct PhoneAppItem {
    pub package_id: String,
    pub name: String,
    pub device_id: String,
    pub launch_uri: String,
    pub icon_data_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct PhoneLinkState {
    pub available: bool,
    pub device_name: String,
    pub connected: bool,
    pub status_text: String,
    pub battery_percent: Option<u8>,
    pub charging: bool,
    pub wallpaper_image: Option<String>,
    pub frame_image: Option<String>,
    pub screen_url: Option<String>,
    pub messages_url: Option<String>,
    pub calls_url: Option<String>,
    pub photos_url: Option<String>,
    pub file_transfer_url: Option<String>,
    pub app_url: Option<String>,
}

fn your_phone_package_dir() -> Option<PathBuf> {
    let local_app_data = std::env::var("LOCALAPPDATA").ok()?;
    let direct = PathBuf::from(&local_app_data).join(r"Packages\Microsoft.YourPhone_8wekyb3d8bbwe");
    if direct.exists() {
        return Some(direct);
    }

    let pkgs = PathBuf::from(&local_app_data).join("Packages");
    if let Ok(entries) = std::fs::read_dir(pkgs) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            if name
                .to_string_lossy()
                .to_ascii_lowercase()
                .starts_with("microsoft.yourphone_")
            {
                return Some(entry.path());
            }
        }
    }
    None
}

fn companion_json_path() -> Option<PathBuf> {
    let pkg = your_phone_package_dir()?;
    let candidate = pkg.join(r"LocalState\StartMenu\StartMenuCompanion.json");
    if candidate.exists() {
        Some(candidate)
    } else {
        None
    }
}

fn walk_json(val: &Value, state: &mut PhoneLinkState) {
    match val {
        Value::Object(map) => {
            // Check stacked phone preview ImageSet (wallpaper + phone frame)
            if map.get("type").and_then(|v| v.as_str()) == Some("ImageSet")
                && map.get("stacked").and_then(|v| v.as_bool()) == Some(true)
            {
                if let Some(images) = map.get("images").and_then(|v| v.as_array()) {
                    let urls: Vec<String> = images
                        .iter()
                        .filter_map(|img| img.get("url").and_then(|u| u.as_str()))
                        .filter(|u| u.starts_with("data:image/"))
                        .map(|u| u.to_string())
                        .collect();
                    if urls.len() >= 2 && state.wallpaper_image.is_none() {
                        state.wallpaper_image = Some(urls[0].clone());
                        state.frame_image = Some(urls[1].clone());
                    } else if urls.len() == 1 && state.frame_image.is_none() {
                        state.frame_image = Some(urls[0].clone());
                    }
                }
            }

            // Check tooltip for battery / connection info
            if let Some(tooltip) = map.get("tooltip").and_then(|v| v.as_str()) {
                let lower = tooltip.to_ascii_lowercase();
                if lower.contains("bater") || lower.contains("battery") {
                    if let Some(pct) = extract_first_percent(tooltip) {
                        state.battery_percent = Some(pct);
                    }
                    if lower.contains("cargando") || lower.contains("charging") {
                        state.charging = true;
                    }
                } else if lower.contains("conectado") || lower.contains("connected") {
                    if lower.contains("desconectado") || lower.contains("disconnected") {
                        state.connected = false;
                        state.status_text = tooltip.to_string();
                    } else {
                        state.connected = true;
                        if state.status_text.is_empty() {
                            state.status_text = tooltip.to_string();
                        }
                    }
                }
            }

            // Check TextBlock for device name (bold centered) or percentage fallback
            if map.get("type").and_then(|v| v.as_str()) == Some("TextBlock") {
                if let Some(text) = map.get("text").and_then(|v| v.as_str()) {
                    let trimmed = text.trim();
                    if state.device_name.is_empty()
                        && map.get("weight").and_then(|v| v.as_str()) == Some("Bolder")
                        && map.get("horizontalAlignment").and_then(|v| v.as_str()) == Some("Center")
                        && !trimmed.is_empty()
                    {
                        state.device_name = trimmed.to_string();
                    }
                    if state.battery_percent.is_none() && trimmed.ends_with('%') {
                        if let Some(pct) = extract_first_percent(trimmed) {
                            state.battery_percent = Some(pct);
                        }
                    }
                }
            }

            // Check Action.OpenUrl / url fields for ms-phone: deep-links
            if let Some(url) = map.get("url").and_then(|v| v.as_str()) {
                if url.starts_with("ms-phone:") {
                    let lower = url.to_ascii_lowercase();
                    if lower.contains("packagename=yourphone.phonescreen") {
                        if state.screen_url.is_none() {
                            state.screen_url = Some(url.to_string());
                        }
                    } else if lower.contains("scenarioid=feature_messages") {
                        state.messages_url = Some(url.to_string());
                    } else if lower.contains("scenarioid=feature_calling") {
                        state.calls_url = Some(url.to_string());
                    } else if lower.contains("scenarioid=feature_photos") {
                        state.photos_url = Some(url.to_string());
                    } else if lower.contains("filetransfer") {
                        state.file_transfer_url = Some(url.to_string());
                    } else if lower.contains("launch_phonelink") {
                        state.app_url = Some(url.to_string());
                    }
                }
            }

            for child in map.values() {
                walk_json(child, state);
            }
        }
        Value::Array(arr) => {
            for item in arr {
                walk_json(item, state);
            }
        }
        _ => {}
    }
}

fn extract_first_percent(s: &str) -> Option<u8> {
    let mut digits = String::new();
    for ch in s.chars() {
        if ch.is_ascii_digit() {
            digits.push(ch);
        } else if !digits.is_empty() {
            break;
        }
    }
    digits.parse::<u8>().ok().map(|v| v.min(100))
}

fn read_phone_link_state() -> PhoneLinkState {
    let Some(path) = companion_json_path() else {
        return PhoneLinkState::default();
    };
    let Ok(raw) = std::fs::read_to_string(&path) else {
        return PhoneLinkState::default();
    };
    let Ok(json) = serde_json::from_str::<Value>(&raw) else {
        return PhoneLinkState::default();
    };

    let mut state = PhoneLinkState {
        available: true,
        ..Default::default()
    };

    // Parse top-level speak fallback ("Z Flip7 de Pedro - Conectado a tu equipo")
    if let Some(speak) = json.get("speak").and_then(|v| v.as_str()) {
        let lower = speak.to_ascii_lowercase();
        if lower.contains("conectado") || lower.contains("connected") {
            state.connected =
                !lower.contains("desconectado") && !lower.contains("disconnected");
        }
        if let Some((dev, rest)) = speak.split_once(" - ") {
            if !dev.trim().is_empty() {
                state.device_name = dev.trim().to_string();
            }
            if !rest.trim().is_empty() {
                state.status_text = rest.trim().to_string();
            }
        }
    }

    walk_json(&json, &mut state);

    if state.device_name.is_empty() {
        state.device_name = "Enlace Móvil".to_string();
    }
    if state.app_url.is_none() {
        state.app_url = Some("ms-phone:".to_string());
    }

    state
}

#[tauri::command]
pub async fn get_phone_link_state() -> PhoneLinkState {
    tokio::task::spawn_blocking(read_phone_link_state)
        .await
        .unwrap_or_default()
}

fn friendly_phone_app_name(pkg: &str) -> String {
    let lower = pkg.to_ascii_lowercase();
    let known = match lower.as_str() {
        "com.whatsapp" => Some("WhatsApp"),
        "com.whatsapp.w4b" => Some("WhatsApp Business"),
        "com.instagram.android" => Some("Instagram"),
        "org.telegram.messenger" => Some("Telegram"),
        "com.discord" => Some("Discord"),
        "com.spotify.music" => Some("Spotify"),
        "com.google.android.youtube" => Some("YouTube"),
        "com.google.android.apps.youtube.music" => Some("YouTube Music"),
        "com.google.android.gm" => Some("Gmail"),
        "com.google.android.apps.maps" => Some("Google Maps"),
        "com.google.android.apps.photos" => Some("Google Fotos"),
        "com.google.android.apps.messaging" => Some("Mensajes"),
        "com.google.android.keep" => Some("Google Keep"),
        "com.google.android.calendar" => Some("Google Calendar"),
        "com.openai.chatgpt" => Some("ChatGPT"),
        "com.zhiliaoapp.musically" | "com.ss.android.ugc.trill" => Some("TikTok"),
        "com.twitter.android" => Some("X"),
        "com.facebook.katana" => Some("Facebook"),
        "com.facebook.orca" => Some("Messenger"),
        "com.reddit.frontpage" => Some("Reddit"),
        "com.netflix.mediaclient" => Some("Netflix"),
        "com.amazon.mshop.android.shopping" => Some("Amazon"),
        "com.amazon.mp3" => Some("Amazon Music"),
        "com.alibaba.aliexpresshd" => Some("AliExpress"),
        "com.samsung.android.messaging" => Some("Mensajes"),
        "com.samsung.android.dialer" => Some("Teléfono"),
        "com.samsung.android.calendar" => Some("Calendario"),
        "com.sec.android.gallery3d" => Some("Galería"),
        "com.sec.android.app.camera" => Some("Cámara"),
        "com.sec.android.app.popupcalculator" => Some("Calculadora"),
        "com.sec.android.app.clockpackage" => Some("Reloj"),
        "com.samsung.android.app.notes" => Some("Samsung Notes"),
        "com.android.settings" => Some("Ajustes"),
        "com.android.chrome" => Some("Chrome"),
        "com.brave.browser" => Some("Brave"),
        "com.chess" => Some("Chess.com"),
        "com.intsig.camscanner" => Some("CamScanner"),
        "com.azure.authenticator" => Some("Authenticator"),
        "com.ringapp" => Some("Ring"),
        "com.uber" | "com.ubercab" => Some("Uber"),
        "com.glovo" => Some("Glovo"),
        "com.wallapop" => Some("Wallapop"),
        "com.vinted" => Some("Vinted"),
        _ => None,
    };
    if let Some(name) = known {
        return name.to_string();
    }

    // Fallback: pick most meaningful segment of the Android package ID
    let parts: Vec<&str> = pkg.split('.').filter(|s| !s.is_empty()).collect();
    let skip = [
        "com", "org", "net", "io", "me", "cn", "es", "uk", "de", "fr", "www", "android", "app",
        "apps", "mobile", "client", "main", "release", "hd", "international", "sec", "samsung",
        "google",
    ];
    let candidate = parts
        .iter()
        .rev()
        .find(|seg| !skip.contains(&seg.to_ascii_lowercase().as_str()))
        .or_else(|| parts.last())
        .copied()
        .unwrap_or(pkg);

    let mut chars = candidate.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => pkg.to_string(),
    }
}

fn read_png_as_data_url(path: &Path) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    if bytes.len() < 16 || bytes.len() > 2 * 1024 * 1024 {
        return None;
    }
    Some(format!("data:image/png;base64,{}", STANDARD.encode(bytes)))
}

fn load_temp_app_icons(pkg_dir: &Path) -> HashMap<String, PathBuf> {
    let mut map = HashMap::new();
    let dir = pkg_dir.join(r"TempState\app_icons");
    let Ok(entries) = std::fs::read_dir(dir) else {
        return map;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(fname) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if !fname.to_ascii_lowercase().ends_with(".png") {
            continue;
        }
        // Format: app_icon_<package_id>_<version>.png
        if let Some(rest) = fname.strip_prefix("app_icon_") {
            if let Some(last_underscore) = rest.rfind('_') {
                let pkg_id = &rest[..last_underscore];
                if !pkg_id.is_empty() {
                    map.insert(pkg_id.to_ascii_lowercase(), path);
                }
            }
        }
    }
    map
}

fn find_local_app_icon(
    pkg_dir: &Path,
    row_id: Option<i64>,
    package_id: &str,
    temp_icons: &HashMap<String, PathBuf>,
) -> Option<String> {
    if let Some(rid) = row_id {
        let folder = pkg_dir
            .join(r"LocalState\ApplicationIcons")
            .join(format!("Microsoft.YourPhone.{}", rid));
        for fname in ["Square150x150Logo.png", "Square44x44Logo.png"] {
            let p = folder.join(fname);
            if p.exists() {
                if let Some(url) = read_png_as_data_url(&p) {
                    return Some(url);
                }
            }
        }
    }

    if let Some(p) = temp_icons.get(&package_id.to_ascii_lowercase()) {
        if let Some(url) = read_png_as_data_url(p) {
            return Some(url);
        }
    }

    None
}

fn build_remoting_uri(device_id: &str, package_id: &str) -> String {
    if device_id.is_empty() {
        format!(
            "ms-phone:remoting?packagename={}&launchsource=StartMenuCompanionFooter&scenarioId=remoting&startScenarioId=remoting",
            package_id
        )
    } else {
        format!(
            "ms-phone:remoting?deviceid={}&packagename={}&launchsource=StartMenuCompanionFooter&scenarioId=remoting&startScenarioId=remoting",
            device_id, package_id
        )
    }
}

fn read_phone_link_apps() -> Vec<PhoneAppItem> {
    let Some(pkg_dir) = your_phone_package_dir() else {
        return Vec::new();
    };
    let temp_icons = load_temp_app_icons(&pkg_dir);
    let db_path = pkg_dir.join(r"LocalCache\Indexed\FullTrust\phone_apps.db");

    let mut items: Vec<PhoneAppItem> = Vec::new();
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut fallback_device_id = String::new();

    if db_path.exists() {
        if let Ok(conn) = rusqlite::Connection::open_with_flags(
            &db_path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        ) {
            if let Ok(mut stmt) = conn.prepare(
                "SELECT row_id, package_id, device_id FROM hosted_app_ids ORDER BY row_id ASC",
            ) {
                let rows = stmt.query_map([], |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2).unwrap_or_default(),
                    ))
                });
                if let Ok(rows) = rows {
                    for row in rows.flatten() {
                        let (row_id, package_id, device_id) = row;
                        let pkg_trim = package_id.trim().to_string();
                        if pkg_trim.is_empty() {
                            continue;
                        }
                        if fallback_device_id.is_empty() && !device_id.is_empty() {
                            fallback_device_id = device_id.clone();
                        }
                        let key = pkg_trim.to_ascii_lowercase();
                        if seen.contains_key(&key) {
                            continue;
                        }
                        let icon_data_url =
                            find_local_app_icon(&pkg_dir, Some(row_id), &pkg_trim, &temp_icons);
                        let launch_uri = build_remoting_uri(&device_id, &pkg_trim);
                        let idx = items.len();
                        seen.insert(key, idx);
                        items.push(PhoneAppItem {
                            name: friendly_phone_app_name(&pkg_trim),
                            package_id: pkg_trim,
                            device_id,
                            launch_uri,
                            icon_data_url,
                        });
                    }
                }
            }
        }
    }

    // Also include any apps present in TempState/app_icons not yet in hosted_app_ids
    for (pkg_lower, icon_path) in &temp_icons {
        if seen.contains_key(pkg_lower) {
            continue;
        }
        let icon_data_url = read_png_as_data_url(icon_path);
        let launch_uri = build_remoting_uri(&fallback_device_id, pkg_lower);
        items.push(PhoneAppItem {
            name: friendly_phone_app_name(pkg_lower),
            package_id: pkg_lower.clone(),
            device_id: fallback_device_id.clone(),
            launch_uri,
            icon_data_url,
        });
    }

    // Sort: apps with real icons first, then alphabetically by friendly name
    items.sort_by(|a, b| {
        b.icon_data_url
            .is_some()
            .cmp(&a.icon_data_url.is_some())
            .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
    });

    items
}

#[tauri::command]
pub async fn get_phone_link_apps() -> Vec<PhoneAppItem> {
    tokio::task::spawn_blocking(read_phone_link_apps)
        .await
        .unwrap_or_default()
}

#[tauri::command]
pub async fn open_phone_link_uri(uri: String) -> Result<(), String> {
    #[cfg(windows)]
    {
        tokio::task::spawn_blocking(move || -> Result<(), String> {
            use std::ffi::OsStr;
            use std::os::windows::ffi::OsStrExt;
            use windows::core::PCWSTR;
            use windows::Win32::Foundation::HWND;
            use windows::Win32::UI::Shell::ShellExecuteW;
            use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

            let trimmed = uri.trim();
            if !trimmed.starts_with("ms-phone:") {
                return Err("URI de Enlace Móvil no válida".to_string());
            }

            if crate::mem_opt::explorer_shell_execute("open", trimmed, None, None) {
                return Ok(());
            }

            let op: Vec<u16> = OsStr::new("open")
                .encode_wide()
                .chain(std::iter::once(0))
                .collect();
            let target: Vec<u16> = OsStr::new(trimmed)
                .encode_wide()
                .chain(std::iter::once(0))
                .collect();

            unsafe {
                let res = ShellExecuteW(
                    HWND::default(),
                    PCWSTR(op.as_ptr()),
                    PCWSTR(target.as_ptr()),
                    PCWSTR::null(),
                    PCWSTR::null(),
                    SW_SHOWNORMAL,
                );
                if (res.0 as isize) <= 32 {
                    return Err(format!("No se pudo abrir {}", trimmed));
                }
            }
            Ok(())
        })
        .await
        .map_err(|e| e.to_string())?
    }
    #[cfg(not(windows))]
    {
        let _ = uri;
        Ok(())
    }
}
