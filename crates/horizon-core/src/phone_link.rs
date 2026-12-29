use crate::sqlite_win::SqliteDb;
use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct PhoneAppItem {
    pub package_id: String,
    pub name: String,
    pub device_id: String,
    pub launch_uri: String,
    pub icon_key: Option<String>,
}

#[derive(Debug, Clone, Serialize, Default, PartialEq, Eq)]
pub struct PhoneLinkState {
    pub available: bool,
    pub device_name: String,
    pub connected: bool,
    pub status_text: String,
    pub battery_percent: Option<u8>,
    pub charging: bool,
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

fn walk_json(val: &Value, state: &mut PhoneLinkState) {
    match val {
        Value::Object(map) => {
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
            if map.get("type").and_then(|v| v.as_str()) == Some("TextBlock")
                && let Some(text) = map.get("text").and_then(|v| v.as_str())
            {
                let trimmed = text.trim();
                if state.device_name.is_empty()
                    && map.get("weight").and_then(|v| v.as_str()) == Some("Bolder")
                    && map.get("horizontalAlignment").and_then(|v| v.as_str()) == Some("Center")
                    && !trimmed.is_empty()
                {
                    state.device_name = trimmed.to_string();
                }
                if state.battery_percent.is_none()
                    && trimmed.ends_with('%')
                    && let Some(pct) = extract_first_percent(trimmed)
                {
                    state.battery_percent = Some(pct);
                }
            }
            if let Some(url) = map.get("url").and_then(|v| v.as_str())
                && url.starts_with("ms-phone:")
            {
                let lower = url.to_ascii_lowercase();
                if lower.contains("packagename=yourphone.phonescreen") && state.screen_url.is_none() {
                    state.screen_url = Some(url.to_string());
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

pub fn get_phone_link_state() -> PhoneLinkState {
    let Some(pkg) = your_phone_package_dir() else {
        return PhoneLinkState::default();
    };
    let path = pkg.join(r"LocalState\StartMenu\StartMenuCompanion.json");
    let Ok(raw) = std::fs::read_to_string(path) else {
        return PhoneLinkState::default();
    };
    let Ok(json) = serde_json::from_str::<Value>(&raw) else {
        return PhoneLinkState::default();
    };
    let mut state = PhoneLinkState {
        available: true,
        ..Default::default()
    };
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

fn friendly_phone_app_name(pkg: &str) -> String {
    match pkg.to_ascii_lowercase().as_str() {
        "com.whatsapp" => "WhatsApp".to_string(),
        "com.instagram.android" => "Instagram".to_string(),
        "org.telegram.messenger" => "Telegram".to_string(),
        "com.discord" => "Discord".to_string(),
        "com.spotify.music" => "Spotify".to_string(),
        "com.google.android.youtube" => "YouTube".to_string(),
        "com.google.android.gm" => "Gmail".to_string(),
        "com.google.android.apps.maps" => "Maps".to_string(),
        "com.google.android.apps.photos" => "Fotos".to_string(),
        "com.openai.chatgpt" => "ChatGPT".to_string(),
        _ => {
            let seg = pkg
                .split('.')
                .rfind(|s| !s.is_empty())
                .unwrap_or(pkg);
            let mut ch = seg.chars();
            match ch.next() {
                Some(f) => f.to_uppercase().collect::<String>() + ch.as_str(),
                None => pkg.to_string(),
            }
        }
    }
}

fn cache_png_icon(key_prefix: &str, path: &Path) -> Option<String> {
    let key = format!("phone::{}::{}", key_prefix, path.to_string_lossy().to_ascii_lowercase());
    if crate::icons::get_cached_icon(&key).is_some() {
        return Some(key);
    }
    let bmp = crate::wic::decode_file_to_bgra(&path.to_string_lossy(), 64)?;
    crate::icons::put_cached_icon(&key, bmp);
    Some(key)
}

pub fn get_phone_link_apps() -> Vec<PhoneAppItem> {
    let Some(pkg_dir) = your_phone_package_dir() else {
        return Vec::new();
    };
    let mut temp_icons: HashMap<String, PathBuf> = HashMap::new();
    if let Ok(entries) = std::fs::read_dir(pkg_dir.join(r"TempState\app_icons")) {
        for entry in entries.flatten() {
            let p = entry.path();
            if let Some(fname) = p.file_name().and_then(|s| s.to_str())
                && fname.to_ascii_lowercase().ends_with(".png")
                && let Some(rest) = fname.strip_prefix("app_icon_")
                && let Some(u) = rest.rfind('_')
            {
                temp_icons.insert(rest[..u].to_ascii_lowercase(), p);
            }
        }
    }

    let mut items = Vec::new();
    let db_path = pkg_dir.join(r"LocalCache\Indexed\FullTrust\phone_apps.db");
    if let Some(db) = SqliteDb::open_readonly(&db_path)
        && let Some(stmt) =
            db.prepare("SELECT row_id, package_id, device_id FROM hosted_app_ids ORDER BY row_id ASC")
    {
        while stmt.step() {
            let rid = stmt.col_i64(0);
            let pkg = stmt.col_text(1).unwrap_or_default().trim().to_string();
            let dev = stmt.col_text(2).unwrap_or_default();
            if pkg.is_empty() {
                continue;
            }
            let icon_dir = pkg_dir
                .join(r"LocalState\ApplicationIcons")
                .join(format!("Microsoft.YourPhone.{}", rid));
            let icon_key = ["Square150x150Logo.png", "Square44x44Logo.png"]
                .iter()
                .map(|f| icon_dir.join(f))
                .find(|p| p.exists())
                .and_then(|p| cache_png_icon(&pkg, &p))
                .or_else(|| {
                    temp_icons
                        .get(&pkg.to_ascii_lowercase())
                        .and_then(|p| cache_png_icon(&pkg, p))
                });
            let launch_uri = if dev.is_empty() {
                format!("ms-phone:remoting?packagename={}&scenarioId=remoting", pkg)
            } else {
                format!(
                    "ms-phone:remoting?deviceid={}&packagename={}&scenarioId=remoting",
                    dev, pkg
                )
            };
            items.push(PhoneAppItem {
                name: friendly_phone_app_name(&pkg),
                package_id: pkg,
                device_id: dev,
                launch_uri,
                icon_key,
            });
        }
    }
    items.sort_by(|a, b| {
        b.icon_key
            .is_some()
            .cmp(&a.icon_key.is_some())
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    items
}

pub fn open_phone_link_uri(uri: &str) -> Result<(), String> {
    let trimmed = uri.trim();
    if !trimmed.starts_with("ms-phone:") {
        return Err("URI de Enlace Móvil no válida".to_string());
    }
    crate::windows_mgr::launch_app(trimmed, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_percent_and_friendly_app_names() {
        assert_eq!(extract_first_percent("Batería al 84% (cargando)"), Some(84));
        assert_eq!(extract_first_percent("150%"), Some(100));
        assert_eq!(extract_first_percent("sin numero"), None);
        assert_eq!(friendly_phone_app_name("com.whatsapp"), "WhatsApp");
        assert_eq!(friendly_phone_app_name("com.example.reader"), "Reader");
    }

    #[test]
    fn walks_companion_json_metadata() {
        let json: Value = serde_json::json!({
            "body": [
                { "type": "TextBlock", "text": "Pixel 9", "weight": "Bolder", "horizontalAlignment": "Center" },
                { "type": "ImageSet", "tooltip": "Batería 73% cargando" },
                { "type": "Action.OpenUrl", "url": "ms-phone:remoting?scenarioId=feature_messages" }
            ]
        });
        let mut st = PhoneLinkState::default();
        walk_json(&json, &mut st);
        assert_eq!(st.device_name, "Pixel 9");
        assert_eq!(st.battery_percent, Some(73));
        assert!(st.charging);
        assert!(st.messages_url.is_some());
    }
}
