use crate::calendar::CalendarSource;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;

static CONFIG_LOCK: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct EnabledWidgets {
    pub clock: bool,
    pub music: bool,
    pub timers: bool,
    pub system: bool,
    pub notifications: bool,
    pub shelf: bool,
    pub chat: bool,
}

impl Default for EnabledWidgets {
    fn default() -> Self {
        Self {
            clock: true,
            music: true,
            timers: true,
            system: true,
            notifications: true,
            shelf: true,
            chat: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct HorizonConfig {
    pub hide_native_taskbar: bool,
    pub smart_auto_hide: bool,
    pub auto_hide_fullscreen: bool,
    pub show_zenith: bool,
    pub show_harbor: bool,
    pub glass_opacity: f32,
    pub theme_mode: String,
    pub real_backdrop_blur: bool,
    pub album_tint: f32,
    pub spring_preset: String,
    pub pill_size_mode: String,
    pub pill_manual_width: f32,
    pub use_24h: bool,
    pub show_seconds: bool,
    pub weather_city: String,
    pub hotkey_preset: String,
    pub icon_size: String,
    pub show_hover_labels: bool,
    pub show_volume_control: bool,
    pub show_dnd_control: bool,
    pub show_phone_link: bool,
    pub quick_kill_enabled: bool,
    pub minimize_on_click: bool,
    pub show_notifications: bool,
    pub dnd_enabled: bool,
    pub hud_lyrics: bool,
    pub show_call_hud: bool,
    pub show_discord_call_hud: bool,
    pub show_bluetooth_hud: bool,
    pub discord_client_id: String,
    pub agy_mode: String,
    pub agy_model: String,
    pub calendars: Vec<CalendarSource>,
    pub enabled_widgets: EnabledWidgets,
    pub frecency: HashMap<String, u32>,
    pub pinned_apps: Vec<String>,
    pub custom_pins: Vec<String>,
}

impl Default for HorizonConfig {
    fn default() -> Self {
        Self {
            hide_native_taskbar: true,
            smart_auto_hide: true,
            auto_hide_fullscreen: true,
            show_zenith: true,
            show_harbor: true,
            glass_opacity: 0.80,
            theme_mode: "auto".to_string(),
            real_backdrop_blur: true,
            album_tint: 0.16,
            spring_preset: "gelatina".to_string(),
            pill_size_mode: "auto".to_string(),
            pill_manual_width: 380.0,
            use_24h: true,
            show_seconds: true,
            weather_city: String::new(),
            hotkey_preset: "alt_space".to_string(),
            icon_size: "estandar".to_string(),
            show_hover_labels: true,
            show_volume_control: true,
            show_dnd_control: true,
            show_phone_link: true,
            quick_kill_enabled: false,
            minimize_on_click: true,
            show_notifications: true,
            dnd_enabled: false,
            hud_lyrics: true,
            show_call_hud: true,
            show_discord_call_hud: true,
            show_bluetooth_hud: true,
            discord_client_id: String::new(),
            agy_mode: "fast".to_string(),
            agy_model: String::new(),
            calendars: Vec::new(),
            enabled_widgets: EnabledWidgets::default(),
            frecency: HashMap::new(),
            pinned_apps: Vec::new(),
            custom_pins: Vec::new(),
        }
    }
}

pub fn horizon_data_dir() -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("LOCALAPPDATA").map(PathBuf::from))
        .or_else(|| {
            std::env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join("AppData\\Roaming"))
        })?;
    Some(base.join("Horizon"))
}

fn config_file_path() -> Option<PathBuf> {
    Some(horizon_data_dir()?.join("horizon-native.json"))
}

pub fn load_config() -> HorizonConfig {
    let _guard = CONFIG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let Some(path) = config_file_path() else {
        return HorizonConfig::default();
    };
    let Ok(bytes) = fs::read(path) else {
        return HorizonConfig::default();
    };
    serde_json::from_slice(&bytes).unwrap_or_default()
}

pub fn save_config(cfg: &HorizonConfig) -> Result<(), String> {
    let _guard = CONFIG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let path = config_file_path().ok_or_else(|| "No config directory found".to_string())?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let json = serde_json::to_vec_pretty(cfg).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, &json).map_err(|e| e.to_string())?;
    if fs::rename(&tmp, &path).is_err() {
        fs::write(&path, &json).map_err(|e| e.to_string())?;
        let _ = fs::remove_file(&tmp);
    }
    Ok(())
}

pub fn record_launch_frecency(cfg: &mut HorizonConfig, key: &str) {
    let norm = key.trim().to_ascii_lowercase();
    if norm.is_empty() {
        return;
    }
    let entry = cfg.frecency.entry(norm).or_insert(0);
    *entry = entry.saturating_add(1);
    let _ = save_config(cfg);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_roundtrips_json() {
        let cfg = HorizonConfig::default();
        let json = serde_json::to_string(&cfg).expect("serialize");
        let back: HorizonConfig = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back.spring_preset, "gelatina");
        assert!(back.hide_native_taskbar);
        assert!(back.smart_auto_hide);
        assert!(!back.quick_kill_enabled);
        assert!(back.hud_lyrics);
        assert!((back.glass_opacity - 0.80).abs() < f32::EPSILON);
        assert_eq!(back.theme_mode, "auto");
        assert!(back.real_backdrop_blur);
    }

    #[test]
    fn partial_legacy_json_deserializes_with_defaults() {
        let legacy = r#"{"hide_native_taskbar":false,"spring_preset":"suave"}"#;
        let back: HorizonConfig = serde_json::from_str(legacy).expect("deserialize legacy");
        assert!(!back.hide_native_taskbar);
        assert_eq!(back.spring_preset, "suave");
        assert_eq!(back.theme_mode, "auto");
        assert!(back.real_backdrop_blur);
        assert!(back.enabled_widgets.clock);
        assert!(back.show_phone_link);
        assert_eq!(back.icon_size, "estandar");
    }
}
