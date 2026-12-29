use crate::sqlite_win::SqliteDb;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

static NOTIFICATIONS_ENABLED: AtomicBool = AtomicBool::new(true);
static SUPPRESS_INCOMING_CALL_UNTIL_MS: AtomicU64 = AtomicU64::new(0);
static DND_LOCK: Mutex<()> = Mutex::new(());
static DISMISSED_CACHE: OnceLock<Mutex<Option<DismissedNotifs>>> = OnceLock::new();
const MAX_DISMISSED_IDS: usize = 256;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct DismissedNotifs {
    #[serde(default)]
    cleared_before_id: i64,
    #[serde(default)]
    dismissed_ids: Vec<i64>,
}

fn dismissed_cache() -> &'static Mutex<Option<DismissedNotifs>> {
    DISMISSED_CACHE.get_or_init(|| Mutex::new(None))
}

fn dismissed_file_path() -> Option<PathBuf> {
    Some(crate::storage::horizon_data_dir()?.join("dismissed-notifications.json"))
}

fn load_dismissed_locked(slot: &mut Option<DismissedNotifs>) -> &mut DismissedNotifs {
    if slot.is_none() {
        let loaded = dismissed_file_path()
            .and_then(|p| fs::read(p).ok())
            .and_then(|bytes| serde_json::from_slice::<DismissedNotifs>(&bytes).ok())
            .unwrap_or_default();
        *slot = Some(loaded);
    }
    slot.as_mut().unwrap()
}

fn save_dismissed_state(state: &DismissedNotifs) {
    let Some(path) = dismissed_file_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let Ok(json) = serde_json::to_vec_pretty(state) else {
        return;
    };
    let tmp = path.with_extension("json.tmp");
    if fs::write(&tmp, &json).is_ok() {
        if fs::rename(&tmp, &path).is_err() {
            let _ = fs::write(&path, &json);
            let _ = fs::remove_file(&tmp);
        }
    } else {
        let _ = fs::write(&path, &json);
    }
}

fn is_dismissed_by(state: &DismissedNotifs, id: i64) -> bool {
    id <= state.cleared_before_id || state.dismissed_ids.contains(&id)
}

#[cfg(test)]
fn filter_dismissed(
    list: Vec<WindowsNotification>,
    state: &DismissedNotifs,
) -> Vec<WindowsNotification> {
    list.into_iter()
        .filter(|n| !is_dismissed_by(state, n.id))
        .collect()
}

pub fn is_notification_dismissed(id: i64) -> bool {
    let mut guard = dismissed_cache().lock().unwrap_or_else(|e| e.into_inner());
    let state = load_dismissed_locked(&mut guard);
    is_dismissed_by(state, id)
}

pub fn dismiss_notification(id: i64) {
    let snapshot = {
        let mut guard = dismissed_cache().lock().unwrap_or_else(|e| e.into_inner());
        let state = load_dismissed_locked(&mut guard);
        if id > state.cleared_before_id && !state.dismissed_ids.contains(&id) {
            state.dismissed_ids.push(id);
            if state.dismissed_ids.len() > MAX_DISMISSED_IDS {
                let excess = state.dismissed_ids.len() - MAX_DISMISSED_IDS;
                state.dismissed_ids.drain(0..excess);
            }
        }
        state.clone()
    };
    save_dismissed_state(&snapshot);
}

pub fn clear_all_notifications(max_id: i64) {
    let snapshot = {
        let mut guard = dismissed_cache().lock().unwrap_or_else(|e| e.into_inner());
        let state = load_dismissed_locked(&mut guard);
        if max_id > state.cleared_before_id {
            state.cleared_before_id = max_id;
        }
        state.dismissed_ids.retain(|&id| id > state.cleared_before_id);
        state.clone()
    };
    save_dismissed_state(&snapshot);
}

const WINDOWS_TO_UNIX_EPOCH_100NS: i64 = 116_444_736_000_000_000;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct WindowsNotification {
    pub id: i64,
    pub app: String,
    pub app_id: String,
    pub title: String,
    pub body: String,
    /// Cache key in `crate::icons` for the decoded `BgraBitmap` avatar/icon.
    pub avatar_key: Option<String>,
    pub timestamp_ms: i64,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct IncomingCallEvent {
    pub id: i64,
    pub app: String,
    pub app_id: String,
    pub caller: String,
    pub subtitle: String,
    pub avatar_key: Option<String>,
    pub is_video: bool,
    pub accept_label: Option<String>,
    pub decline_label: Option<String>,
    pub accept_protocol: Option<String>,
    pub decline_protocol: Option<String>,
    pub persistent_toast: bool,
    pub timestamp_ms: i64,
}

#[derive(Debug, Clone)]
pub enum PolledNotification {
    Standard(WindowsNotification),
    IncomingCall(IncomingCallEvent),
}

pub fn set_notifications_enabled(enabled: bool) {
    NOTIFICATIONS_ENABLED.store(enabled, Ordering::Relaxed);
}

pub fn notifications_enabled() -> bool {
    NOTIFICATIONS_ENABLED.load(Ordering::Relaxed)
}

fn dnd_file_path() -> Option<PathBuf> {
    Some(crate::storage::horizon_data_dir()?.join("dnd-state.json"))
}

pub fn get_dnd() -> bool {
    let _guard = DND_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let Some(path) = dnd_file_path() else {
        return false;
    };
    let Ok(bytes) = fs::read(path) else {
        return false;
    };
    serde_json::from_slice::<serde_json::Value>(&bytes)
        .ok()
        .and_then(|v| v.get("enabled").and_then(|b| b.as_bool()))
        .unwrap_or(false)
}

pub fn set_dnd(enabled: bool) -> Result<bool, String> {
    let _guard = DND_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let path = dnd_file_path().ok_or_else(|| "No config directory found".to_string())?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let payload = serde_json::json!({ "enabled": enabled });
    let json = serde_json::to_vec_pretty(&payload).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, &json).map_err(|e| e.to_string())?;
    if fs::rename(&tmp, &path).is_err() {
        fs::write(&path, &json).map_err(|e| e.to_string())?;
        let _ = fs::remove_file(&tmp);
    }
    Ok(enabled)
}

fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn suppress_incoming_calls_for_ms(ms: u64) {
    let until = now_epoch_ms().saturating_add(ms.clamp(1_000, 30_000));
    let prev = SUPPRESS_INCOMING_CALL_UNTIL_MS.load(Ordering::Relaxed);
    if until > prev {
        SUPPRESS_INCOMING_CALL_UNTIL_MS.store(until, Ordering::Relaxed);
    }
}

pub fn incoming_calls_suppressed() -> bool {
    now_epoch_ms() < SUPPRESS_INCOMING_CALL_UNTIL_MS.load(Ordering::Relaxed)
}

fn filetime_to_unix_ms(filetime: i64) -> i64 {
    if filetime > WINDOWS_TO_UNIX_EPOCH_100NS {
        (filetime - WINDOWS_TO_UNIX_EPOCH_100NS) / 10_000
    } else {
        now_epoch_ms() as i64
    }
}

fn wpn_db_path() -> Option<PathBuf> {
    let local = std::env::var("LOCALAPPDATA").ok()?;
    let path = PathBuf::from(local)
        .join("Microsoft")
        .join("Windows")
        .join("Notifications")
        .join("wpndatabase.db");
    path.exists().then_some(path)
}

pub fn unescape_xml(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&#39;", "'")
        .trim()
        .to_string()
}

pub fn extract_toast_texts(xml: &str) -> Vec<String> {
    let mut results = Vec::new();
    let mut rest = xml;
    while let Some(start_tag) = rest.find("<text") {
        rest = &rest[start_tag + 5..];
        let Some(tag_end) = rest.find('>') else {
            break;
        };
        if rest[..tag_end].trim_end().ends_with('/') {
            rest = &rest[tag_end + 1..];
            continue;
        }
        rest = &rest[tag_end + 1..];
        let Some(close_idx) = rest.find("</text>") else {
            break;
        };
        let clean = unescape_xml(&rest[..close_idx]);
        if !clean.is_empty() {
            results.push(clean);
        }
        rest = &rest[close_idx + 7..];
    }
    results
}

fn extract_xml_attr(tag: &str, attr: &str) -> Option<String> {
    let double_pat = format!("{}=\"", attr);
    if let Some(idx) = tag.find(&double_pat) {
        let rest = &tag[idx + double_pat.len()..];
        if let Some(end) = rest.find('"') {
            return Some(unescape_xml(&rest[..end]));
        }
    }
    let single_pat = format!("{}='", attr);
    if let Some(idx) = tag.find(&single_pat) {
        let rest = &tag[idx + single_pat.len()..];
        if let Some(end) = rest.find('\'') {
            return Some(unescape_xml(&rest[..end]));
        }
    }
    None
}

pub fn extract_toast_image_src(xml: &str) -> Option<String> {
    let mut rest = xml;
    let mut fallback = None;
    while let Some(start) = rest.find("<image") {
        rest = &rest[start + 6..];
        let Some(end) = rest.find('>') else {
            break;
        };
        let tag = &rest[..end];
        if let Some(src) = extract_xml_attr(tag, "src")
            && !src.is_empty()
        {
            if tag.contains("appLogoOverride") {
                return Some(src);
            }
            if fallback.is_none() {
                fallback = Some(src);
            }
        }
        rest = &rest[end + 1..];
    }
    fallback
}

pub fn extract_toast_scenario(xml: &str) -> Option<String> {
    let start = xml.find("<toast")?;
    let rest = &xml[start..];
    let end = rest.find('>')?;
    extract_xml_attr(&rest[..end], "scenario")
}

pub fn extract_toast_audio_src(xml: &str) -> Option<String> {
    let start = xml.find("<audio")?;
    let rest = &xml[start..];
    let end = rest.find('>')?;
    extract_xml_attr(&rest[..end], "src")
}

pub fn extract_toast_actions(xml: &str) -> Vec<(String, String, String)> {
    let mut actions = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find("<action") {
        rest = &rest[start + 7..];
        let Some(end) = rest.find('>') else {
            break;
        };
        let tag = &rest[..end];
        let content = extract_xml_attr(tag, "content").unwrap_or_default();
        let arguments = extract_xml_attr(tag, "arguments").unwrap_or_default();
        let activation_type = extract_xml_attr(tag, "activationType").unwrap_or_default();
        actions.push((content, arguments, activation_type));
        rest = &rest[end + 1..];
    }
    actions
}

fn is_decline_label(lower: &str) -> bool {
    const TERMS: &[&str] = &[
        "rechazar",
        "colgar",
        "ignorar",
        "descartar",
        "decline",
        "reject",
        "hang up",
        "hangup",
        "end call",
        "ignore",
        "dismiss",
    ];
    TERMS.iter().any(|t| lower.contains(t))
}

fn is_accept_label(lower: &str) -> bool {
    if is_decline_label(lower) {
        return false;
    }
    const TERMS: &[&str] = &[
        "aceptar",
        "contestar",
        "responder",
        "coger",
        "unirse",
        "accept",
        "answer",
        "pick up",
        "pickup",
        "join",
        "audio",
        "video",
        "vídeo",
    ];
    TERMS.iter().any(|t| lower.contains(t))
}

fn is_known_call_app(app: &str, app_id: &str) -> bool {
    let hay = format!("{} {}", app, app_id).to_ascii_lowercase();
    const CALL_APPS: &[&str] = &[
        "discord",
        "vesktop",
        "whatsapp",
        "yourphone",
        "enlace móvil",
        "enlace movil",
        "phoneexperience",
        "teams",
        "telegram",
        "slack",
        "zoom",
        "skype",
        "messenger",
        "signal",
        "viber",
        "meet",
        "facetime",
        "phone",
    ];
    CALL_APPS.iter().any(|k| hay.contains(k))
}

pub fn detect_incoming_call_from_xml(
    notif: &WindowsNotification,
    xml: &str,
) -> Option<IncomingCallEvent> {
    let combined = format!("{} {}", notif.title, notif.body).to_ascii_lowercase();
    const ENDED_MARKERS: &[&str] = &[
        "llamada perdida",
        "missed call",
        "finalizada",
        "call ended",
        "terminó",
        "termino",
        "rechazada",
        "declined",
        "cancelada",
        "cancelled",
        "no contestada",
        "unanswered",
        "dejó de llamar",
    ];
    if ENDED_MARKERS.iter().any(|m| combined.contains(m)) {
        return None;
    }

    let is_incoming_scenario = extract_toast_scenario(xml)
        .map(|s| s.eq_ignore_ascii_case("incomingcall"))
        .unwrap_or(false);
    let audio_src = extract_toast_audio_src(xml)
        .unwrap_or_default()
        .to_ascii_lowercase();
    let has_ringtone_audio = audio_src.contains("looping.call") || audio_src.contains("ringtone");

    let mut accept_label = None;
    let mut accept_protocol = None;
    let mut decline_label = None;
    let mut decline_protocol = None;
    for (content, arguments, activation_type) in extract_toast_actions(xml) {
        let lower_content = content.trim().to_ascii_lowercase();
        let lower_args = arguments.trim().to_ascii_lowercase();
        let proto = if activation_type.eq_ignore_ascii_case("protocol")
            && !arguments.trim().is_empty()
        {
            Some(arguments)
        } else {
            None
        };
        if decline_label.is_none()
            && (is_decline_label(&lower_content) || is_decline_label(&lower_args))
        {
            decline_label = (!content.trim().is_empty()).then(|| content.trim().to_string());
            decline_protocol = proto;
            continue;
        }
        if accept_label.is_none()
            && (is_accept_label(&lower_content) || is_accept_label(&lower_args))
        {
            accept_label = (!content.trim().is_empty()).then(|| content.trim().to_string());
            accept_protocol = proto;
        }
    }

    let has_call_actions = accept_label.is_some() && decline_label.is_some();
    let has_call_phrase = if is_known_call_app(&notif.app, &notif.app_id) {
        const PHRASES: &[&str] = &[
            "llamada entrante",
            "incoming call",
            "incoming voice",
            "incoming video",
            "te está llamando",
            "te esta llamando",
            "está llamando",
            "esta llamando",
            "is calling",
            "calling you",
            "llamando...",
            "llamada de voz",
            "videollamada entrante",
            "voice call",
            "video call",
            "llamada grupal",
            "ringing",
        ];
        PHRASES.iter().any(|p| combined.contains(p))
    } else {
        false
    };

    if !(is_incoming_scenario || has_ringtone_audio || has_call_actions || has_call_phrase) {
        return None;
    }

    let title_lower = notif.title.trim().to_ascii_lowercase();
    let generic_titles = [
        "llamada entrante",
        "incoming call",
        "llamada de voz",
        "videollamada entrante",
        "voice call",
        "video call",
    ];
    let (caller, subtitle) = if generic_titles.iter().any(|g| title_lower.contains(g))
        && !notif.body.trim().is_empty()
    {
        (notif.body.trim().to_string(), notif.title.trim().to_string())
    } else {
        (notif.title.trim().to_string(), notif.body.trim().to_string())
    };

    Some(IncomingCallEvent {
        id: notif.id,
        app: notif.app.clone(),
        app_id: notif.app_id.clone(),
        caller,
        subtitle,
        avatar_key: notif.avatar_key.clone(),
        is_video: combined.contains("video") || combined.contains("vídeo"),
        accept_label,
        decline_label,
        accept_protocol,
        decline_protocol,
        persistent_toast: is_incoming_scenario,
        timestamp_ms: notif.timestamp_ms,
    })
}

pub fn format_app_name(primary_id: &str) -> String {
    let lower = primary_id.to_ascii_lowercase();
    if lower.contains("yourphone") {
        return if lower.contains("whatsapp") {
            "WhatsApp (Móvil)".to_string()
        } else {
            "Enlace Móvil".to_string()
        };
    }
    for (needle, label) in [
        ("vesktop", "Vesktop"),
        ("screensketch", "Recortes"),
        ("discord", "Discord"),
        ("whatsapp", "WhatsApp"),
        ("telegram", "Telegram"),
        ("spotify", "Spotify"),
        ("brave", "Brave"),
        ("chrome", "Chrome"),
        ("msedge", "Edge"),
        ("edge", "Edge"),
        ("firefox", "Firefox"),
        ("slack", "Slack"),
        ("teams", "Teams"),
        ("outlook", "Correo"),
        ("windowscommunicationsapps", "Correo"),
        ("steam", "Steam"),
    ] {
        if lower.contains(needle) {
            return label.to_string();
        }
    }
    if lower.contains("code") && lower.contains("visual") {
        return "VS Code".to_string();
    }
    let before_bang = primary_id.split('!').next().unwrap_or(primary_id);
    let before_underscore = before_bang.split('_').next().unwrap_or(before_bang);
    let last_seg = before_underscore
        .rsplit(['.', '\\', '/'])
        .next()
        .unwrap_or(before_underscore)
        .trim();
    if last_seg.is_empty() {
        "Windows".to_string()
    } else {
        last_seg.to_string()
    }
}

fn percent_decode_path(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(hex_str) = std::str::from_utf8(&bytes[i + 1..i + 3])
            && let Ok(val) = u8::from_str_radix(hex_str, 16)
        {
            out.push(val);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

fn cache_avatar_from_src(src: &str) -> Option<String> {
    let trimmed = src.trim();
    if trimmed.is_empty() || trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        return None;
    }
    let raw_path = if let Some(rest) = trimmed.strip_prefix("file:///") {
        percent_decode_path(rest)
    } else if let Some(rest) = trimmed.strip_prefix("file://") {
        percent_decode_path(rest)
    } else {
        percent_decode_path(trimmed)
    };
    let key = format!("notif_img::{}", raw_path.to_ascii_lowercase());
    if crate::icons::get_cached_icon(&key).is_some() {
        return Some(key);
    }
    let bmp = crate::wic::decode_file_to_bgra(&raw_path, 96)?;
    crate::icons::put_cached_icon(&key, bmp);
    Some(key)
}

fn lookup_handler_icon_key(db: &SqliteDb, handler_id: i64) -> Option<String> {
    let stmt = db.prepare(
        "SELECT AssetValue FROM HandlerAssets WHERE HandlerId = ?1 AND AssetKey IN ('IconUri', 'Square44x44Logo') LIMIT 2",
    )?;
    if !stmt.bind_i64(1, handler_id) {
        return None;
    }
    while stmt.step() {
        if let Some(val) = stmt.col_text(0)
            && let Some(key) = cache_avatar_from_src(&val)
        {
            return Some(key);
        }
    }
    None
}

fn parse_row(
    db: &SqliteDb,
    id: i64,
    handler_id: i64,
    primary_id: String,
    payload_bytes: Vec<u8>,
    arrival_time: i64,
) -> Option<(WindowsNotification, String)> {
    let xml = String::from_utf8_lossy(&payload_bytes).to_string();
    let texts = extract_toast_texts(&xml);
    if texts.is_empty() {
        return None;
    }
    let app = format_app_name(&primary_id);
    let title = texts[0].clone();
    let body = if texts.len() > 1 {
        texts[1..].join(" · ")
    } else {
        String::new()
    };
    let avatar_key = extract_toast_image_src(&xml)
        .and_then(|src| cache_avatar_from_src(&src))
        .or_else(|| lookup_handler_icon_key(db, handler_id));

    Some((
        WindowsNotification {
            id,
            app,
            app_id: primary_id,
            title,
            body,
            avatar_key,
            timestamp_ms: filetime_to_unix_ms(arrival_time),
        },
        xml,
    ))
}

pub fn get_latest_notification_id() -> i64 {
    let Some(path) = wpn_db_path() else {
        return 0;
    };
    let Some(db) = SqliteDb::open_readonly(&path) else {
        return 0;
    };
    let Some(stmt) = db.prepare(
        "SELECT COALESCE(MAX(Id), 0) FROM Notification WHERE Type IN ('toast', 'toastCondensed')",
    ) else {
        return 0;
    };
    if stmt.step() { stmt.col_i64(0) } else { 0 }
}

pub fn notification_exists(id: i64) -> bool {
    let Some(path) = wpn_db_path() else {
        return true;
    };
    let Some(db) = SqliteDb::open_readonly(&path) else {
        return true;
    };
    let Some(stmt) = db.prepare("SELECT 1 FROM Notification WHERE Id = ?1 LIMIT 1") else {
        return true;
    };
    stmt.bind_i64(1, id) && stmt.step()
}

pub fn poll_new_notifications(last_id: i64) -> Vec<PolledNotification> {
    let Some(path) = wpn_db_path() else {
        return Vec::new();
    };
    let Some(db) = SqliteDb::open_readonly(&path) else {
        return Vec::new();
    };
    let Some(stmt) = db.prepare(
        "SELECT n.Id, n.HandlerId, COALESCE(h.PrimaryId, 'Windows'), n.Payload, COALESCE(n.ArrivalTime, 0) \
         FROM Notification n \
         LEFT JOIN NotificationHandler h ON n.HandlerId = h.RecordId \
         WHERE n.Type IN ('toast', 'toastCondensed') AND n.Id > ?1 \
         ORDER BY n.Id ASC LIMIT 8",
    ) else {
        return Vec::new();
    };
    if !stmt.bind_i64(1, last_id) {
        return Vec::new();
    }
    let mut out = Vec::new();
    while stmt.step() {
        let id = stmt.col_i64(0);
        if is_notification_dismissed(id) {
            continue;
        }
        let handler_id = stmt.col_i64(1);
        let primary_id = stmt.col_text(2).unwrap_or_else(|| "Windows".to_string());
        let payload = stmt.col_blob(3);
        let arrival = stmt.col_i64(4);
        if let Some((notif, xml)) = parse_row(&db, id, handler_id, primary_id, payload, arrival) {
            if let Some(call_ev) = detect_incoming_call_from_xml(&notif, &xml) {
                out.push(PolledNotification::IncomingCall(call_ev));
            } else {
                out.push(PolledNotification::Standard(notif));
            }
        }
    }
    out
}

pub fn get_notification_history(limit: usize) -> Vec<WindowsNotification> {
    let Some(path) = wpn_db_path() else {
        return Vec::new();
    };
    let Some(db) = SqliteDb::open_readonly(&path) else {
        return Vec::new();
    };
    let Some(stmt) = db.prepare(
        "SELECT n.Id, n.HandlerId, COALESCE(h.PrimaryId, 'Windows'), n.Payload, COALESCE(n.ArrivalTime, 0) \
         FROM Notification n \
         LEFT JOIN NotificationHandler h ON n.HandlerId = h.RecordId \
         WHERE n.Type IN ('toast', 'toastCondensed') \
         ORDER BY n.Id DESC LIMIT ?1",
    ) else {
        return Vec::new();
    };
    let desired = limit.clamp(1, 80);
    let fetch_limit = (desired + 32).min(120) as i64;
    if !stmt.bind_i64(1, fetch_limit) {
        return Vec::new();
    }
    let mut out = Vec::new();
    while stmt.step() && out.len() < desired {
        let id = stmt.col_i64(0);
        if is_notification_dismissed(id) {
            continue;
        }
        let handler_id = stmt.col_i64(1);
        let primary_id = stmt.col_text(2).unwrap_or_else(|| "Windows".to_string());
        let payload = stmt.col_blob(3);
        let arrival = stmt.col_i64(4);
        if let Some((notif, _)) = parse_row(&db, id, handler_id, primary_id, payload, arrival) {
            out.push(notif);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_toast_texts_and_avatar() {
        let xml = r#"<toast><visual><binding template="ToastGeneric"><image placement="appLogoOverride" src="file:///C:/a/pic.png"/><text>Ana</text><text>Hola &amp; qué tal</text></binding></visual></toast>"#;
        assert_eq!(extract_toast_texts(xml), vec!["Ana", "Hola & qué tal"]);
        assert_eq!(
            extract_toast_image_src(xml).as_deref(),
            Some("file:///C:/a/pic.png")
        );
    }

    #[test]
    fn detects_incoming_call_and_ignores_missed() {
        let xml_call = r#"<toast scenario="incomingCall"><actions><action content="Aceptar" arguments="accept"/><action content="Rechazar" arguments="decline"/></actions></toast>"#;
        let notif = WindowsNotification {
            id: 1,
            app: "WhatsApp".into(),
            app_id: "whatsapp".into(),
            title: "Llamada entrante".into(),
            body: "Carlos".into(),
            avatar_key: None,
            timestamp_ms: 0,
        };
        let call = detect_incoming_call_from_xml(&notif, xml_call).expect("should detect call");
        assert_eq!(call.caller, "Carlos");
        assert_eq!(call.accept_label.as_deref(), Some("Aceptar"));
        assert_eq!(call.decline_label.as_deref(), Some("Rechazar"));

        let missed = WindowsNotification {
            title: "Llamada perdida".into(),
            body: "Carlos".into(),
            ..notif
        };
        assert!(detect_incoming_call_from_xml(&missed, xml_call).is_none());
    }

    #[test]
    fn formats_known_app_names() {
        assert_eq!(format_app_name("com.squirrel.Discord.Discord"), "Discord");
        assert_eq!(format_app_name("Microsoft.YourPhone_8wekyb3d8bbwe!App"), "Enlace Móvil");
        assert_eq!(format_app_name("App.WhatsApp.Desktop"), "WhatsApp");
    }

    #[test]
    fn filters_dismissed_and_cleared_notifications() {
        let make = |id: i64| WindowsNotification {
            id,
            app: "Test".into(),
            app_id: "test".into(),
            title: format!("N{}", id),
            body: String::new(),
            avatar_key: None,
            timestamp_ms: 0,
        };
        let state = DismissedNotifs {
            cleared_before_id: 10,
            dismissed_ids: vec![12],
        };
        let filtered = filter_dismissed(vec![make(9), make(10), make(11), make(12), make(13)], &state);
        let ids: Vec<i64> = filtered.into_iter().map(|n| n.id).collect();
        assert_eq!(ids, vec![11, 13]);
    }
}
