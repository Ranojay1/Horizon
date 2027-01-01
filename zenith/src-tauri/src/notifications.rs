use base64::{engine::general_purpose::STANDARD, Engine as _};
use rusqlite::{Connection, OpenFlags};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    Mutex,
};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter};

static NOTIFICATIONS_ENABLED: AtomicBool = AtomicBool::new(true);
static SUPPRESS_INCOMING_CALL_UNTIL_MS: AtomicU64 = AtomicU64::new(0);
static DND_LOCK: Mutex<()> = Mutex::new(());

fn dnd_file_path() -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("LOCALAPPDATA").map(PathBuf::from))
        .or_else(|| {
            std::env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join("AppData\\Roaming"))
        })?;
    Some(base.join("Horizon").join("dnd-state.json"))
}

#[cfg(windows)]
#[allow(dead_code)]
fn read_windows_dnd_state() -> bool {
    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn NtQueryWnfStateData(
            state_name: *const [u32; 2],
            type_id: *const core::ffi::c_void,
            explicit_scope: *const core::ffi::c_void,
            change_stamp: *mut u32,
            buffer: *mut u8,
            buffer_size: *mut u32,
        ) -> i32;
    }

    // WNF_SHEL_QUIETHOURS_ACTIVE_PROFILE_CHANGED (0 = Off, 1 = Priority/DND, 2 = Alarms)
    const WNF_QUIET_HOURS: [u32; 2] = [0xA3BF_1C75, 0x0D83_063E];
    let mut change_stamp: u32 = 0;
    let mut buf = [0u8; 16];
    let mut buf_size: u32 = buf.len() as u32;
    let status = unsafe {
        NtQueryWnfStateData(
            &WNF_QUIET_HOURS,
            core::ptr::null(),
            core::ptr::null(),
            &mut change_stamp,
            buf.as_mut_ptr(),
            &mut buf_size,
        )
    };
    if status == 0 && buf_size >= 4 {
        u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]) != 0
    } else {
        false
    }
}

#[cfg(not(windows))]
fn read_windows_dnd_state() -> bool {
    false
}

fn read_horizon_dnd_file() -> bool {
    let _guard = DND_LOCK.lock();
    let Some(path) = dnd_file_path() else {
        return false;
    };
    let Ok(bytes) = std::fs::read(&path) else {
        return false;
    };
    serde_json::from_slice::<serde_json::Value>(&bytes)
        .ok()
        .and_then(|v| v.get("enabled").and_then(|b| b.as_bool()))
        .unwrap_or(false)
}

fn read_dnd_state() -> bool {
    read_horizon_dnd_file()
}

#[tauri::command]
pub fn get_do_not_disturb() -> bool {
    read_dnd_state()
}

#[tauri::command]
pub fn set_do_not_disturb(app: AppHandle, enabled: bool) -> Result<bool, String> {
    {
        let _guard = DND_LOCK.lock();
        let path = dnd_file_path().ok_or_else(|| "No APPDATA directory found".to_string())?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let payload = serde_json::json!({ "enabled": enabled });
        let json = serde_json::to_vec_pretty(&payload).map_err(|e| e.to_string())?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, &json).map_err(|e| e.to_string())?;
        if std::fs::rename(&tmp, &path).is_err() {
            std::fs::write(&path, &json).map_err(|e| e.to_string())?;
            let _ = std::fs::remove_file(&tmp);
        }
    }
    let effective = read_dnd_state();
    let _ = app.emit("dnd-changed", effective);
    Ok(effective)
}

fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn suppress_incoming_calls_for_ms(ms: u64) {
    let until = now_epoch_ms().saturating_add(ms);
    let prev = SUPPRESS_INCOMING_CALL_UNTIL_MS.load(Ordering::Relaxed);
    if until > prev {
        SUPPRESS_INCOMING_CALL_UNTIL_MS.store(until, Ordering::Relaxed);
    }
}

#[tauri::command]
pub fn suppress_incoming_call_alerts(ms: Option<u64>) {
    suppress_incoming_calls_for_ms(ms.unwrap_or(10_000).clamp(1_000, 30_000));
}

#[derive(Debug, Clone, Serialize)]
pub struct WindowsNotification {
    pub id: i64,
    pub app: String,
    pub app_id: String,
    pub title: String,
    pub body: String,
    pub icon: Option<String>,
    pub timestamp_ms: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct IncomingCallEvent {
    pub id: i64,
    pub app: String,
    pub app_id: String,
    pub caller: String,
    pub subtitle: String,
    pub icon: Option<String>,
    pub is_video: bool,
    pub accept_label: Option<String>,
    pub decline_label: Option<String>,
    pub accept_protocol: Option<String>,
    pub decline_protocol: Option<String>,
    pub persistent_toast: bool,
    pub timestamp_ms: i64,
}

const WINDOWS_TO_UNIX_EPOCH_100NS: i64 = 116_444_736_000_000_000;

fn filetime_to_unix_ms(filetime: i64) -> i64 {
    if filetime > WINDOWS_TO_UNIX_EPOCH_100NS {
        (filetime - WINDOWS_TO_UNIX_EPOCH_100NS) / 10_000
    } else {
        chrono_like_id()
    }
}

fn wpn_db_path() -> Option<PathBuf> {
    let local = std::env::var("LOCALAPPDATA").ok()?;
    let path = PathBuf::from(local)
        .join("Microsoft")
        .join("Windows")
        .join("Notifications")
        .join("wpndatabase.db");
    if path.exists() {
        Some(path)
    } else {
        None
    }
}

fn unescape_xml(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&#39;", "'")
        .trim()
        .to_string()
}

/// Extracts all `<text ...>...</text>` nodes from a Windows Toast XML payload.
fn extract_toast_texts(xml: &str) -> Vec<String> {
    let mut results = Vec::new();
    let mut rest = xml;

    while let Some(start_tag) = rest.find("<text") {
        rest = &rest[start_tag + 5..];
        let Some(tag_end) = rest.find('>') else {
            break;
        };
        // Skip self-closing <text ... />
        if rest[..tag_end].trim_end().ends_with('/') {
            rest = &rest[tag_end + 1..];
            continue;
        }
        rest = &rest[tag_end + 1..];
        let Some(close_idx) = rest.find("</text>") else {
            break;
        };
        let raw_text = &rest[..close_idx];
        let clean = unescape_xml(raw_text);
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

/// Extracts the best image `src` from a Windows Toast XML payload
/// (prefers `placement="appLogoOverride"`, which Discord/WhatsApp use for sender avatars).
fn extract_toast_image_src(xml: &str) -> Option<String> {
    let mut rest = xml;
    let mut fallback: Option<String> = None;

    while let Some(start) = rest.find("<image") {
        rest = &rest[start + 6..];
        let Some(end) = rest.find('>') else {
            break;
        };
        let tag = &rest[..end];
        if let Some(src) = extract_xml_attr(tag, "src") {
            if !src.is_empty() {
                if tag.contains("appLogoOverride") {
                    return Some(src);
                }
                if fallback.is_none() {
                    fallback = Some(src);
                }
            }
        }
        rest = &rest[end + 1..];
    }

    fallback
}

fn extract_toast_scenario(xml: &str) -> Option<String> {
    let start = xml.find("<toast")?;
    let rest = &xml[start..];
    let end = rest.find('>')?;
    extract_xml_attr(&rest[..end], "scenario")
}

fn extract_toast_audio_src(xml: &str) -> Option<String> {
    let start = xml.find("<audio")?;
    let rest = &xml[start..];
    let end = rest.find('>')?;
    extract_xml_attr(&rest[..end], "src")
}

/// Extracts `(content, arguments, activation_type)` tuples from all `<action ...>` tags.
fn extract_toast_actions(xml: &str) -> Vec<(String, String, String)> {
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

fn detect_incoming_call_from_xml(notif: &WindowsNotification, xml: &str) -> Option<IncomingCallEvent> {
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

    let scenario = extract_toast_scenario(xml).unwrap_or_default();
    let is_incoming_scenario = scenario.eq_ignore_ascii_case("incomingcall");

    let audio_src = extract_toast_audio_src(xml).unwrap_or_default().to_ascii_lowercase();
    let has_ringtone_audio =
        audio_src.contains("looping.call") || audio_src.contains("ringtone");

    let actions = extract_toast_actions(xml);
    let mut accept_label: Option<String> = None;
    let mut accept_protocol: Option<String> = None;
    let mut decline_label: Option<String> = None;
    let mut decline_protocol: Option<String> = None;

    for (content, arguments, activation_type) in actions {
        let lower_content = content.trim().to_ascii_lowercase();
        let lower_args = arguments.trim().to_ascii_lowercase();
        let proto = if activation_type.eq_ignore_ascii_case("protocol")
            && !arguments.trim().is_empty()
        {
            Some(arguments.clone())
        } else {
            None
        };

        if decline_label.is_none()
            && (is_decline_label(&lower_content) || is_decline_label(&lower_args))
        {
            decline_label = if content.trim().is_empty() {
                None
            } else {
                Some(content.trim().to_string())
            };
            decline_protocol = proto;
            continue;
        }

        if accept_label.is_none()
            && (is_accept_label(&lower_content) || is_accept_label(&lower_args))
        {
            accept_label = if content.trim().is_empty() {
                None
            } else {
                Some(content.trim().to_string())
            };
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

    let is_video = combined.contains("video") || combined.contains("vídeo");

    Some(IncomingCallEvent {
        id: notif.id,
        app: notif.app.clone(),
        app_id: notif.app_id.clone(),
        caller,
        subtitle,
        icon: notif.icon.clone(),
        is_video,
        accept_label,
        decline_label,
        accept_protocol,
        decline_protocol,
        persistent_toast: is_incoming_scenario,
        timestamp_ms: notif.timestamp_ms,
    })
}

fn percent_decode_path(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex_str) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex_str, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

fn load_image_as_data_uri(src: &str) -> Option<String> {
    let trimmed = src.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.starts_with("https://") || trimmed.starts_with("data:") {
        return Some(trimmed.to_string());
    }
    if trimmed.starts_with("http://") {
        return None;
    }

    let raw_path = if let Some(rest) = trimmed.strip_prefix("file:///") {
        percent_decode_path(rest)
    } else if let Some(rest) = trimmed.strip_prefix("file://") {
        percent_decode_path(rest)
    } else {
        percent_decode_path(trimmed)
    };

    let path = PathBuf::from(&raw_path);
    let bytes = std::fs::read(&path).ok()?;
    if bytes.is_empty() || bytes.len() > 2_000_000 {
        return None;
    }

    let mime = if bytes.starts_with(&[0x89, 0x50, 0x4E, 0x47]) {
        "image/png"
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        "image/jpeg"
    } else if bytes.len() > 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        "image/webp"
    } else if bytes.starts_with(&[0x47, 0x49, 0x46]) {
        "image/gif"
    } else {
        "image/png"
    };

    Some(format!("data:{};base64,{}", mime, STANDARD.encode(&bytes)))
}

fn lookup_handler_icon(conn: &Connection, handler_id: i64) -> Option<String> {
    let mut stmt = conn
        .prepare(
            "SELECT AssetValue FROM HandlerAssets \
             WHERE HandlerId = ?1 AND AssetKey IN ('IconUri', 'Square44x44Logo') \
             LIMIT 2",
        )
        .ok()?;
    let rows = stmt
        .query_map([handler_id], |row| row.get::<_, String>(0))
        .ok()?;
    for val in rows.flatten() {
        if let Some(uri) = load_image_as_data_uri(&val) {
            return Some(uri);
        }
    }
    None
}

/// Turns a Windows NotificationHandler PrimaryId into a clean display name.
fn format_app_name(primary_id: &str) -> String {
    let lower = primary_id.to_ascii_lowercase();
    if lower.contains("yourphone") {
        if lower.contains("whatsapp") {
            return "WhatsApp (Móvil)".to_string();
        }
        return "Enlace Móvil".to_string();
    }
    if lower.contains("vesktop") {
        return "Vesktop".to_string();
    }
    if lower.contains("screensketch") {
        return "Recortes".to_string();
    }
    if lower.contains("discord") {
        return "Discord".to_string();
    }
    if lower.contains("whatsapp") {
        return "WhatsApp".to_string();
    }
    if lower.contains("telegram") {
        return "Telegram".to_string();
    }
    if lower.contains("spotify") {
        return "Spotify".to_string();
    }
    if lower.contains("brave") {
        return "Brave".to_string();
    }
    if lower.contains("chrome") {
        return "Chrome".to_string();
    }
    if lower.contains("msedge") || lower.contains("edge") {
        return "Edge".to_string();
    }
    if lower.contains("firefox") {
        return "Firefox".to_string();
    }
    if lower.contains("slack") {
        return "Slack".to_string();
    }
    if lower.contains("teams") {
        return "Teams".to_string();
    }
    if lower.contains("outlook") || lower.contains("windowscommunicationsapps") {
        return "Correo".to_string();
    }
    if lower.contains("steam") {
        return "Steam".to_string();
    }
    if lower.contains("code") && lower.contains("visual") {
        return "VS Code".to_string();
    }

    // Fallback: take the last readable segment before `!` or `_`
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

fn open_wpn_readonly(path: &PathBuf) -> Option<Connection> {
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .ok()?;
    let _ = conn.busy_timeout(Duration::from_millis(200));
    Some(conn)
}

fn get_latest_notification_id(path: &PathBuf) -> i64 {
    let Some(conn) = open_wpn_readonly(path) else {
        return 0;
    };
    conn.query_row(
        "SELECT COALESCE(MAX(Id), 0) FROM Notification WHERE Type IN ('toast', 'toastCondensed')",
        [],
        |row| row.get::<_, i64>(0),
    )
    .unwrap_or(0)
}

fn parse_notification_with_xml(
    conn: &Connection,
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

    let icon = extract_toast_image_src(&xml)
        .and_then(|src| load_image_as_data_uri(&src))
        .or_else(|| lookup_handler_icon(conn, handler_id));

    Some((
        WindowsNotification {
            id,
            app,
            app_id: primary_id,
            title,
            body,
            icon,
            timestamp_ms: filetime_to_unix_ms(arrival_time),
        },
        xml,
    ))
}

fn parse_notification_row(
    conn: &Connection,
    id: i64,
    handler_id: i64,
    primary_id: String,
    payload_bytes: Vec<u8>,
    arrival_time: i64,
) -> Option<WindowsNotification> {
    parse_notification_with_xml(conn, id, handler_id, primary_id, payload_bytes, arrival_time)
        .map(|(notif, _)| notif)
}

enum PolledItem {
    Standard(WindowsNotification),
    IncomingCall(IncomingCallEvent),
}

fn notification_row_exists(path: &PathBuf, id: i64) -> bool {
    let Some(conn) = open_wpn_readonly(path) else {
        return true;
    };
    conn.query_row("SELECT 1 FROM Notification WHERE Id = ?1 LIMIT 1", [id], |_| Ok(()))
        .is_ok()
}

fn poll_new_notifications(path: &PathBuf, last_id: i64) -> Vec<PolledItem> {
    let Some(conn) = open_wpn_readonly(path) else {
        return Vec::new();
    };

    let Ok(mut stmt) = conn.prepare(
        "SELECT n.Id, n.HandlerId, COALESCE(h.PrimaryId, 'Windows'), n.Payload, COALESCE(n.ArrivalTime, 0) \
         FROM Notification n \
         LEFT JOIN NotificationHandler h ON n.HandlerId = h.RecordId \
         WHERE n.Type IN ('toast', 'toastCondensed') AND n.Id > ?1 \
         ORDER BY n.Id ASC \
         LIMIT 5",
    ) else {
        return Vec::new();
    };

    let Ok(rows) = stmt.query_map([last_id], |row| {
        let id: i64 = row.get(0)?;
        let handler_id: i64 = row.get(1).unwrap_or(0);
        let primary_id: String = row.get(2)?;
        let payload_bytes: Vec<u8> = row.get(3).unwrap_or_default();
        let arrival_time: i64 = row.get(4).unwrap_or(0);
        Ok((id, handler_id, primary_id, payload_bytes, arrival_time))
    }) else {
        return Vec::new();
    };

    let mut out = Vec::new();
    for (id, handler_id, primary_id, payload_bytes, arrival_time) in rows.flatten() {
        if let Some((notif, xml)) =
            parse_notification_with_xml(&conn, id, handler_id, primary_id, payload_bytes, arrival_time)
        {
            if let Some(call_ev) = detect_incoming_call_from_xml(&notif, &xml) {
                out.push(PolledItem::IncomingCall(call_ev));
            } else {
                out.push(PolledItem::Standard(notif));
            }
        }
    }

    out
}

fn query_notification_history(path: &PathBuf, limit: usize) -> Vec<WindowsNotification> {
    let Some(conn) = open_wpn_readonly(path) else {
        return Vec::new();
    };

    let capped = limit.clamp(1, 80) as i64;
    let Ok(mut stmt) = conn.prepare(
        "SELECT n.Id, n.HandlerId, COALESCE(h.PrimaryId, 'Windows'), n.Payload, COALESCE(n.ArrivalTime, 0) \
         FROM Notification n \
         LEFT JOIN NotificationHandler h ON n.HandlerId = h.RecordId \
         WHERE n.Type IN ('toast', 'toastCondensed') \
         ORDER BY n.Id DESC \
         LIMIT ?1",
    ) else {
        return Vec::new();
    };

    let Ok(rows) = stmt.query_map([capped], |row| {
        let id: i64 = row.get(0)?;
        let handler_id: i64 = row.get(1).unwrap_or(0);
        let primary_id: String = row.get(2)?;
        let payload_bytes: Vec<u8> = row.get(3).unwrap_or_default();
        let arrival_time: i64 = row.get(4).unwrap_or(0);
        Ok((id, handler_id, primary_id, payload_bytes, arrival_time))
    }) else {
        return Vec::new();
    };

    let mut out = Vec::new();
    for (id, handler_id, primary_id, payload_bytes, arrival_time) in rows.flatten() {
        if let Some(notif) =
            parse_notification_row(&conn, id, handler_id, primary_id, payload_bytes, arrival_time)
        {
            out.push(notif);
        }
    }

    out
}

#[tauri::command]
pub async fn get_notification_history(limit: Option<usize>) -> Vec<WindowsNotification> {
    let Some(db_path) = wpn_db_path() else {
        return Vec::new();
    };
    let max_items = limit.unwrap_or(40);
    tokio::task::spawn_blocking(move || query_notification_history(&db_path, max_items))
        .await
        .unwrap_or_default()
}

pub fn start_notification_watcher(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let db_path = wpn_db_path();

        let mut last_seen_id = if let Some(ref db) = db_path {
            tokio::task::spawn_blocking({
                let p = db.clone();
                move || get_latest_notification_id(&p)
            })
            .await
            .unwrap_or(0)
        } else {
            0
        };

        const POPUP_END_GRACE: Duration = Duration::from_secs(5);
        let mut active_persistent_call_id: Option<i64> = None;
        let mut active_popup_hwnd: Option<isize> = None;
        let mut popup_last_seen_at: Option<Instant> = None;
        let mut last_toast_call: Option<(String, Instant)> = None;
        let mut last_dnd: Option<bool> = None;

        loop {
            tokio::time::sleep(Duration::from_millis(1500)).await;
            let suppressed = now_epoch_ms() < SUPPRESS_INCOMING_CALL_UNTIL_MS.load(Ordering::Relaxed);
            let dnd = read_dnd_state();
            if last_dnd != Some(dnd) {
                last_dnd = Some(dnd);
                let _ = app.emit("dnd-changed", dnd);
            }

            if let Some(ref db) = db_path {
                if let Some(call_id) = active_persistent_call_id {
                    let p = db.clone();
                    let still_exists =
                        tokio::task::spawn_blocking(move || notification_row_exists(&p, call_id))
                            .await
                            .unwrap_or(true);
                    if !still_exists {
                        active_persistent_call_id = None;
                        let _ = app.emit("incoming-call-ended", call_id);
                    }
                }

                let p = db.clone();
                let current_last = last_seen_id;
                let new_items =
                    tokio::task::spawn_blocking(move || poll_new_notifications(&p, current_last))
                        .await
                        .unwrap_or_default();

                for item in new_items {
                    match item {
                        PolledItem::IncomingCall(call_ev) => {
                            if call_ev.id > last_seen_id {
                                last_seen_id = call_ev.id;
                            }
                            if !suppressed {
                                if call_ev.persistent_toast {
                                    active_persistent_call_id = Some(call_ev.id);
                                }
                                last_toast_call =
                                    Some((call_ev.app.to_ascii_lowercase(), Instant::now()));
                                let _ = app.emit("incoming-call", call_ev);
                            }
                        }
                        PolledItem::Standard(notif) => {
                            if notif.id > last_seen_id {
                                last_seen_id = notif.id;
                            }
                            if !dnd && NOTIFICATIONS_ENABLED.load(Ordering::Relaxed) {
                                let _ = app.emit("windows-notification", notif);
                            }
                        }
                    }
                }
            }

            #[cfg(windows)]
            {
                let popup = tokio::task::spawn_blocking(detect_incoming_call_popup_window)
                    .await
                    .ok()
                    .flatten();
                match (active_popup_hwnd, popup) {
                    (Some(prev_hwnd), None) => {
                        let timed_out = popup_last_seen_at
                            .map(|t| t.elapsed() >= POPUP_END_GRACE)
                            .unwrap_or(true);
                        if timed_out {
                            active_popup_hwnd = None;
                            popup_last_seen_at = None;
                            let _ = app.emit("incoming-call-ended", -(prev_hwnd as i64));
                        }
                    }
                    (Some(prev_hwnd), Some((cur_hwnd, _))) if prev_hwnd == cur_hwnd => {
                        popup_last_seen_at = Some(Instant::now());
                    }
                    (Some(prev_hwnd), Some((cur_hwnd, mut call_ev))) => {
                        popup_last_seen_at = Some(Instant::now());
                        if !suppressed {
                            let _ = app.emit("incoming-call-ended", -(prev_hwnd as i64));
                        }
                        active_popup_hwnd = Some(cur_hwnd);
                        if !suppressed {
                            if let Ok(Some(caller)) = tokio::task::spawn_blocking(move || {
                                extract_caller_name_from_uia_raw(cur_hwnd)
                            })
                            .await
                            {
                                call_ev.caller = caller;
                            }
                            let _ = app.emit("incoming-call", call_ev);
                        }
                    }
                    (None, Some((cur_hwnd, mut call_ev))) => {
                        popup_last_seen_at = Some(Instant::now());
                        let recently_emitted_toast = last_toast_call
                            .as_ref()
                            .map(|(a, t)| {
                                *a == call_ev.app.to_ascii_lowercase()
                                    && t.elapsed() < Duration::from_secs(4)
                            })
                            .unwrap_or(false);
                        active_popup_hwnd = Some(cur_hwnd);
                        if !suppressed && !recently_emitted_toast {
                            if let Ok(Some(caller)) = tokio::task::spawn_blocking(move || {
                                extract_caller_name_from_uia_raw(cur_hwnd)
                            })
                            .await
                            {
                                call_ev.caller = caller;
                            }
                            let _ = app.emit("incoming-call", call_ev);
                        }
                    }
                    (None, None) => {}
                }
            }
        }
    });
}

#[tauri::command]
pub fn set_notifications_enabled(enabled: bool) {
    NOTIFICATIONS_ENABLED.store(enabled, Ordering::Relaxed);
}

#[tauri::command]
pub fn trigger_test_notification(app: AppHandle) {
    let now_ms = chrono_like_id();
    let _ = app.emit(
        "windows-notification",
        WindowsNotification {
            id: now_ms,
            app: "Discord".to_string(),
            app_id: "com.squirrel.Discord.Discord".to_string(),
            title: "Notificación de prueba".to_string(),
            body: "Así aparecerán las notificaciones de Windows en Zenith.".to_string(),
            icon: None,
            timestamp_ms: now_ms,
        },
    );
}

#[tauri::command]
pub fn trigger_test_incoming_call(app: AppHandle) {
    let now_ms = chrono_like_id();
    let _ = app.emit(
        "incoming-call",
        IncomingCallEvent {
            id: now_ms,
            app: "Discord".to_string(),
            app_id: "com.squirrel.Discord.Discord".to_string(),
            caller: "Alex".to_string(),
            subtitle: "Llamada de voz entrante".to_string(),
            icon: None,
            is_video: false,
            accept_label: None,
            decline_label: None,
            accept_protocol: None,
            decline_protocol: None,
            persistent_toast: false,
            timestamp_ms: now_ms,
        },
    );
}

fn chrono_like_id() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(1)
}

#[cfg(windows)]
fn build_match_needles(app_name: &str, app_id: Option<&str>) -> Vec<String> {
    let mut needles = Vec::new();
    let mut push_unique = |s: &str| {
        let low = s.trim().to_ascii_lowercase();
        if low.len() >= 2 && !needles.contains(&low) {
            needles.push(low);
        }
    };

    let lower_id = app_id.unwrap_or("").to_ascii_lowercase();
    let lower_name = app_name.to_ascii_lowercase();

    if lower_id.contains("yourphone") {
        push_unique("phoneexperiencehost");
        push_unique("enlace móvil");
        push_unique("phone link");
        return needles;
    }

    if lower_id.contains("visualstudiocode") || lower_name == "vs code" {
        push_unique("visual studio code");
        push_unique("code.exe");
        push_unique("antigravity");
    } else if lower_id.contains("vesktop") || lower_name.contains("vesktop") {
        push_unique("vesktop");
        push_unique("discord");
    } else if lower_id.contains("screensketch") {
        push_unique("snippingtool");
        push_unique("recortes");
        push_unique("screensketch");
    } else {
        push_unique(app_name);
        if let Some(id) = app_id {
            let before_bang = id.split('!').next().unwrap_or(id);
            let before_under = before_bang.split('_').next().unwrap_or(before_bang);
            if let Some(seg) = before_under.rsplit(['.', '\\', '/']).next() {
                push_unique(seg);
            }
        }
    }

    needles
}

#[cfg(windows)]
fn get_process_exe_lower(pid: u32) -> Option<String> {
    use windows::core::PWSTR;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_FORMAT,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };

    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 520];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_FORMAT(0),
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(handle);
        if ok && len > 0 {
            Some(String::from_utf16_lossy(&buf[..len as usize]).to_ascii_lowercase())
        } else {
            None
        }
    }
}

#[cfg(windows)]
fn force_focus_hwnd(hwnd: windows::Win32::Foundation::HWND) {
    use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
    use windows::Win32::UI::WindowsAndMessaging::{
        AllowSetForegroundWindow, BringWindowToTop, GetForegroundWindow, GetWindowThreadProcessId,
        IsIconic, SetForegroundWindow, ShowWindow, ASFW_ANY, SW_RESTORE, SW_SHOW,
    };

    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let fg = GetForegroundWindow();
        let fg_thread = if !fg.0.is_null() {
            GetWindowThreadProcessId(fg, None)
        } else {
            0
        };
        let cur_thread = GetCurrentThreadId();
        let target_thread = GetWindowThreadProcessId(hwnd, None);

        if fg_thread != 0 && fg_thread != cur_thread {
            let _ = AttachThreadInput(cur_thread, fg_thread, true);
        }
        if target_thread != 0 && target_thread != cur_thread {
            let _ = AttachThreadInput(cur_thread, target_thread, true);
        }

        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        } else {
            let _ = ShowWindow(hwnd, SW_SHOW);
        }
        let _ = BringWindowToTop(hwnd);
        let _ = SetForegroundWindow(hwnd);

        if target_thread != 0 && target_thread != cur_thread {
            let _ = AttachThreadInput(cur_thread, target_thread, false);
        }
        if fg_thread != 0 && fg_thread != cur_thread {
            let _ = AttachThreadInput(cur_thread, fg_thread, false);
        }
    }
}

#[cfg(windows)]
fn focus_window_by_needles(needles: &[String]) -> bool {
    use windows::Win32::Foundation::{BOOL, HWND, LPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId,
        IsWindowVisible,
    };

    struct Search<'a> {
        needles: &'a [String],
        found: Option<HWND>,
    }

    unsafe extern "system" fn cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        unsafe {
            let s = &mut *(lparam.0 as *mut Search);
            if !IsWindowVisible(hwnd).as_bool() {
                return BOOL(1);
            }
            let len = GetWindowTextLengthW(hwnd);
            if len <= 0 {
                return BOOL(1);
            }
            let mut buf = vec![0u16; (len + 1) as usize];
            let copied = GetWindowTextW(hwnd, &mut buf);
            let title = if copied > 0 {
                String::from_utf16_lossy(&buf[..copied as usize]).to_ascii_lowercase()
            } else {
                String::new()
            };
            if title.contains("zenith")
                || title.contains("harbor")
                || title.contains("freenusa")
                || title.contains("freedock")
            {
                return BOOL(1);
            }

            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            let exe = if pid != 0 {
                get_process_exe_lower(pid).unwrap_or_default()
            } else {
                String::new()
            };

            for needle in s.needles {
                if title.contains(needle.as_str()) || exe.contains(needle.as_str()) {
                    s.found = Some(hwnd);
                    return BOOL(0);
                }
            }
            BOOL(1)
        }
    }

    if needles.is_empty() {
        return false;
    }

    let mut search = Search {
        needles,
        found: None,
    };

    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut search as *mut Search as isize));
        if let Some(hwnd) = search.found {
            force_focus_hwnd(hwnd);
            return true;
        }
    }
    false
}

#[cfg(windows)]
fn find_start_menu_shortcut(needles: &[String]) -> Option<PathBuf> {
    fn walk(dir: &std::path::Path, needles: &[String], depth: usize) -> Option<PathBuf> {
        if depth > 4 {
            return None;
        }
        let entries = std::fs::read_dir(dir).ok()?;
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if let Some(found) = walk(&path, needles, depth + 1) {
                    return Some(found);
                }
            } else if path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("lnk"))
                .unwrap_or(false)
            {
                let stem = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if needles.iter().any(|n| stem.contains(n.as_str())) {
                    return Some(path);
                }
            }
        }
        None
    }

    let mut roots = Vec::new();
    if let Ok(appdata) = std::env::var("APPDATA") {
        roots.push(PathBuf::from(appdata).join("Microsoft\\Windows\\Start Menu\\Programs"));
    }
    if let Ok(progdata) = std::env::var("ProgramData") {
        roots.push(PathBuf::from(progdata).join("Microsoft\\Windows\\Start Menu\\Programs"));
    }

    for root in roots {
        if let Some(found) = walk(&root, needles, 0) {
            return Some(found);
        }
    }
    None
}

#[cfg(windows)]
fn shell_open_uri(uri: &str) {
    if crate::mem_opt::explorer_shell_execute("open", uri, None, None) {
        return;
    }
    use windows::core::PCWSTR;
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let verb: Vec<u16> = "open\0".encode_utf16().collect();
    let target: Vec<u16> = uri.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let _ = ShellExecuteW(
            None,
            PCWSTR(verb.as_ptr()),
            PCWSTR(target.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

#[tauri::command]
pub async fn open_notification_app(app_name: String, app_id: Option<String>) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;

        let id_clone = app_id.clone();
        let name_clone = app_name.clone();
        let focused = tokio::task::spawn_blocking(move || {
            let needles = build_match_needles(&name_clone, id_clone.as_deref());
            focus_window_by_needles(&needles)
        })
        .await
        .unwrap_or(false);

        if focused {
            return Ok(());
        }

        // Special case: Phone Link notification sub-handlers (e.g. Microsoft.YourPhone_...!YourPhoneNotifications_...)
        if let Some(ref aumid) = app_id {
            let trimmed = aumid.trim();
            if trimmed.to_ascii_lowercase().contains("yourphone") {
                shell_open_uri("ms-phone:");
                return Ok(());
            }
            if trimmed.contains('!') {
                let _ = std::process::Command::new("explorer.exe")
                    .arg(format!("shell:AppsFolder\\{}", trimmed))
                    .creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW)
                    .spawn();
                return Ok(());
            }
            if std::path::Path::new(trimmed).exists() {
                let _ = std::process::Command::new("explorer.exe")
                    .arg(trimmed)
                    .creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW)
                    .spawn();
                return Ok(());
            }
        }

        // Fallback: find matching Start Menu shortcut (handles Squirrel/Electron apps like Vesktop, Discord, VS Code, etc.)
        let name_for_lnk = app_name.clone();
        let id_for_lnk = app_id.clone();
        let shortcut = tokio::task::spawn_blocking(move || {
            let needles = build_match_needles(&name_for_lnk, id_for_lnk.as_deref());
            find_start_menu_shortcut(&needles)
        })
        .await
        .ok()
        .flatten();

        if let Some(lnk) = shortcut {
            let _ = std::process::Command::new("explorer.exe")
                .arg(lnk)
                .creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW)
                .spawn();
        }
    }
    Ok(())
}

#[cfg(windows)]
fn classify_call_app_from_exe(exe_lower: &str) -> Option<(&'static str, &'static str)> {
    if exe_lower.contains("vesktop") {
        Some(("Vesktop", "dev.vencord.vesktop"))
    } else if exe_lower.contains("discord") {
        Some(("Discord", "com.squirrel.Discord.Discord"))
    } else if exe_lower.contains("whatsapp") {
        Some(("WhatsApp", "5319275A.WhatsAppDesktop_cv1g1gvanyjgm!App"))
    } else if exe_lower.contains("phoneexperience") || exe_lower.contains("yourphone") {
        Some(("Enlace Móvil", "Microsoft.YourPhone_8wekyb3d8bbwe!App"))
    } else if exe_lower.contains("teams") {
        Some(("Teams", "Teams"))
    } else if exe_lower.contains("telegram") {
        Some(("Telegram", "Telegram"))
    } else if exe_lower.contains("slack") {
        Some(("Slack", "Slack"))
    } else if exe_lower.contains("zoom") {
        Some(("Zoom", "Zoom"))
    } else if exe_lower.contains("skype") {
        Some(("Skype", "Skype"))
    } else {
        None
    }
}

#[cfg(windows)]
fn detect_incoming_call_popup_window() -> Option<(isize, IncomingCallEvent)> {
    use windows::Win32::Foundation::{BOOL, HWND, LPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId,
        IsWindowVisible,
    };

    struct PopupMatch {
        hwnd: isize,
        app: String,
        app_id: String,
        title: String,
    }

    unsafe extern "system" fn cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        unsafe {
            if !IsWindowVisible(hwnd).as_bool() {
                return BOOL(1);
            }
            let len = GetWindowTextLengthW(hwnd);
            if len <= 0 || len > 256 {
                return BOOL(1);
            }
            let mut buf = vec![0u16; (len + 1) as usize];
            let copied = GetWindowTextW(hwnd, &mut buf);
            if copied <= 0 {
                return BOOL(1);
            }
            let title = String::from_utf16_lossy(&buf[..copied as usize]);
            let title_lower = title.to_ascii_lowercase();
            if title_lower.contains("zenith") || title_lower.contains("harbor") {
                return BOOL(1);
            }

            const POPUP_KEYWORDS: &[&str] = &[
                "llamada entrante",
                "incoming call",
                "incoming voice call",
                "incoming video call",
                "videollamada entrante",
            ];
            if !POPUP_KEYWORDS.iter().any(|k| title_lower.contains(k)) {
                return BOOL(1);
            }

            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == 0 {
                return BOOL(1);
            }
            let exe = get_process_exe_lower(pid).unwrap_or_default();
            let Some((app, app_id)) = classify_call_app_from_exe(&exe) else {
                return BOOL(1);
            };

            let out = &mut *(lparam.0 as *mut Option<PopupMatch>);
            *out = Some(PopupMatch {
                hwnd: hwnd.0 as isize,
                app: app.to_string(),
                app_id: app_id.to_string(),
                title,
            });
            BOOL(0)
        }
    }

    let mut found: Option<PopupMatch> = None;
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut found as *mut Option<PopupMatch> as isize));
    }

    let m = found?;
    let now_ms = chrono_like_id();
    let title_lower = m.title.to_ascii_lowercase();
    let is_video = title_lower.contains("video") || title_lower.contains("vídeo");
    Some((
        m.hwnd,
        IncomingCallEvent {
            id: -(m.hwnd as i64),
            app: m.app.clone(),
            app_id: m.app_id,
            caller: m.app,
            subtitle: m.title,
            icon: None,
            is_video,
            accept_label: None,
            decline_label: None,
            accept_protocol: None,
            decline_protocol: None,
            persistent_toast: false,
            timestamp_ms: now_ms,
        },
    ))
}

#[cfg(windows)]
fn extract_caller_name_from_uia_raw(hwnd_raw: isize) -> Option<String> {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED,
    };
    use windows::Win32::UI::Accessibility::{
        CUIAutomation, IUIAutomation, TreeScope_Descendants, UIA_ControlTypePropertyId,
        UIA_TextControlTypeId,
    };

    let hwnd = HWND(hwnd_raw as *mut core::ffi::c_void);
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_ALL).ok()?;
        let cond_val = windows::core::VARIANT::from(UIA_TextControlTypeId.0);
        let cond = uia
            .CreatePropertyCondition(UIA_ControlTypePropertyId, &cond_val)
            .ok()?;
        let root = uia.ElementFromHandle(hwnd).ok()?;
        let arr = root.FindAll(TreeScope_Descendants, &cond).ok()?;
        let len = arr.Length().ok()?;
        if len <= 0 {
            return None;
        }

        let start = (len - 40).max(0);
        let mut texts = Vec::with_capacity((len - start) as usize);
        for i in start..len {
            if let Ok(el) = arr.GetElement(i) {
                if let Ok(bstr) = el.CurrentName() {
                    let s = bstr.to_string().trim().to_string();
                    if !s.is_empty() && s.len() <= 80 {
                        texts.push(s);
                    }
                }
            }
        }

        for i in (1..texts.len()).rev() {
            let low = texts[i].to_ascii_lowercase();
            let is_call_marker = low.contains("llamada entrante")
                || low.contains("incoming call")
                || low.contains("te está llamando")
                || low.contains("te esta llamando")
                || low.contains("videollamada entrante")
                || low == "calling"
                || low.contains("calling...");
            if is_call_marker {
                let candidate = texts[i - 1].trim();
                let cand_low = candidate.to_ascii_lowercase();
                if !candidate.is_empty()
                    && candidate.len() <= 64
                    && cand_low != "discord"
                    && cand_low != "whatsapp"
                    && !cand_low.contains("llamada")
                    && !cand_low.contains("incoming")
                {
                    return Some(candidate.to_string());
                }
            }
        }
    }
    None
}

#[cfg(windows)]
fn collect_windows_by_needles(needles: &[String]) -> Vec<windows::Win32::Foundation::HWND> {
    use windows::Win32::Foundation::{BOOL, HWND, LPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId,
        IsWindowVisible,
    };

    struct Search<'a> {
        needles: &'a [String],
        entries: Vec<(bool, HWND)>,
    }

    unsafe extern "system" fn cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        unsafe {
            let s = &mut *(lparam.0 as *mut Search);
            if !IsWindowVisible(hwnd).as_bool() {
                return BOOL(1);
            }
            let len = GetWindowTextLengthW(hwnd);
            if len <= 0 {
                return BOOL(1);
            }
            let mut buf = vec![0u16; (len + 1) as usize];
            let copied = GetWindowTextW(hwnd, &mut buf);
            if copied <= 0 {
                return BOOL(1);
            }
            let title = String::from_utf16_lossy(&buf[..copied as usize]).to_ascii_lowercase();
            if title.contains("zenith")
                || title.contains("harbor")
                || title.contains("freenusa")
                || title.contains("freedock")
            {
                return BOOL(1);
            }

            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            let exe = if pid != 0 {
                get_process_exe_lower(pid).unwrap_or_default()
            } else {
                String::new()
            };

            for needle in s.needles {
                if title.contains(needle.as_str()) || exe.contains(needle.as_str()) {
                    let is_call_popup = title.contains("llamada entrante")
                        || title.contains("incoming call")
                        || title.contains("videollamada");
                    s.entries.push((is_call_popup, hwnd));
                    break;
                }
            }
            BOOL(1)
        }
    }

    let mut search = Search {
        needles,
        entries: Vec::new(),
    };
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut search as *mut Search as isize));
    }
    search.entries.sort_by_key(|(is_popup, _)| !*is_popup);
    search.entries.into_iter().map(|(_, h)| h).collect()
}

#[cfg(windows)]
fn collect_toast_windows() -> Vec<windows::Win32::Foundation::HWND> {
    use windows::Win32::Foundation::{BOOL, HWND, LPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetClassNameW, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId,
        IsWindowVisible,
    };

    unsafe extern "system" fn cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        unsafe {
            if !IsWindowVisible(hwnd).as_bool() {
                return BOOL(1);
            }
            let mut class_buf = [0u16; 128];
            let clen = GetClassNameW(hwnd, &mut class_buf);
            if clen <= 0 {
                return BOOL(1);
            }
            let class_name = String::from_utf16_lossy(&class_buf[..clen as usize]);
            if class_name != "Windows.UI.Core.CoreWindow" {
                return BOOL(1);
            }

            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            let exe = if pid != 0 {
                get_process_exe_lower(pid).unwrap_or_default()
            } else {
                String::new()
            };

            let len = GetWindowTextLengthW(hwnd);
            let title = if len > 0 {
                let mut buf = vec![0u16; (len + 1) as usize];
                let copied = GetWindowTextW(hwnd, &mut buf);
                if copied > 0 {
                    String::from_utf16_lossy(&buf[..copied as usize]).to_ascii_lowercase()
                } else {
                    String::new()
                }
            } else {
                String::new()
            };

            if exe.contains("shellexperiencehost")
                || title.contains("notification")
                || title.contains("notificación")
                || title.contains("notificacion")
            {
                let list = &mut *(lparam.0 as *mut Vec<HWND>);
                list.push(hwnd);
            }
            BOOL(1)
        }
    }

    let mut hwnds = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut hwnds as *mut Vec<HWND> as isize));
    }
    hwnds
}

#[cfg(windows)]
fn invoke_uia_button_in_hwnd(
    hwnd: windows::Win32::Foundation::HWND,
    preferred_label: Option<&str>,
    terms: &[&str],
    forbidden_terms: &[&str],
) -> bool {
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED,
    };
    use windows::Win32::UI::Accessibility::{
        CUIAutomation, IUIAutomation, IUIAutomationInvokePattern, TreeScope_Descendants,
        UIA_ButtonControlTypeId, UIA_ControlTypePropertyId, UIA_InvokePatternId,
    };

    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let Ok(uia): windows::core::Result<IUIAutomation> =
            CoCreateInstance(&CUIAutomation, None, CLSCTX_ALL)
        else {
            return false;
        };
        let cond_val = windows::core::VARIANT::from(UIA_ButtonControlTypeId.0);
        let Ok(cond) = uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &cond_val) else {
            return false;
        };
        let Ok(root) = uia.ElementFromHandle(hwnd) else {
            return false;
        };
        let Ok(arr) = root.FindAll(TreeScope_Descendants, &cond) else {
            return false;
        };
        let len = arr.Length().unwrap_or(0).min(500);
        let pref_lower = preferred_label
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty());

        let mut buttons = Vec::new();
        for i in (0..len).rev() {
            let Ok(el) = arr.GetElement(i) else {
                continue;
            };
            let name = el
                .CurrentName()
                .map(|b| b.to_string())
                .unwrap_or_default()
                .trim()
                .to_ascii_lowercase();
            if name.is_empty()
                || name == "cerrar"
                || name == "close"
                || name == "responder"
                || name == "reply"
                || name.contains("configuración")
                || name.contains("settings")
            {
                continue;
            }
            if forbidden_terms.iter().any(|f| name.contains(f)) {
                continue;
            }
            buttons.push((el, name));
        }

        if let Some(ref pref) = pref_lower {
            for (el, name) in &buttons {
                if name == pref || name.contains(pref.as_str()) {
                    if let Ok(pat) =
                        el.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
                    {
                        if pat.Invoke().is_ok() {
                            return true;
                        }
                    }
                }
            }
        }

        for term in terms {
            for (el, name) in &buttons {
                if name.contains(term) {
                    if let Ok(pat) =
                        el.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
                    {
                        if pat.Invoke().is_ok() {
                            return true;
                        }
                    }
                }
            }
        }
    }
    false
}

#[cfg(windows)]
fn send_vk_combo(keys: &[windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY]) {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        MapVirtualKeyW, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS,
        KEYEVENTF_KEYUP, MAPVK_VK_TO_VSC,
    };

    if keys.is_empty() {
        return;
    }

    let make_input = |vk: windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY, flags: KEYBD_EVENT_FLAGS| unsafe {
        let scan = MapVirtualKeyW(vk.0 as u32, MAPVK_VK_TO_VSC) as u16;
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: scan,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        }
    };

    let (modifiers, main_key) = (&keys[..keys.len() - 1], keys[keys.len() - 1]);
    if !modifiers.is_empty() {
        let mod_downs: Vec<INPUT> = modifiers
            .iter()
            .map(|&vk| make_input(vk, KEYBD_EVENT_FLAGS(0)))
            .collect();
        unsafe {
            let _ = SendInput(&mod_downs, std::mem::size_of::<INPUT>() as i32);
        }
        std::thread::sleep(Duration::from_millis(25));
    }

    let key_pair = [
        make_input(main_key, KEYBD_EVENT_FLAGS(0)),
        make_input(main_key, KEYEVENTF_KEYUP),
    ];
    unsafe {
        let _ = SendInput(&key_pair, std::mem::size_of::<INPUT>() as i32);
    }

    if !modifiers.is_empty() {
        std::thread::sleep(Duration::from_millis(20));
        let mod_ups: Vec<INPUT> = modifiers
            .iter()
            .rev()
            .map(|&vk| make_input(vk, KEYEVENTF_KEYUP))
            .collect();
        unsafe {
            let _ = SendInput(&mod_ups, std::mem::size_of::<INPUT>() as i32);
        }
    }
}

#[tauri::command]
pub async fn respond_incoming_call(
    app_name: String,
    app_id: Option<String>,
    action: String,
    accept_label: Option<String>,
    decline_label: Option<String>,
    protocol_uri: Option<String>,
) -> Result<String, String> {
    suppress_incoming_calls_for_ms(10_000);
    #[cfg(windows)]
    {
        use windows::Win32::UI::Input::KeyboardAndMouse::{
            VK_A, VK_CONTROL, VK_D, VK_ESCAPE, VK_RETURN, VK_SHIFT,
        };

        let is_accept = action.eq_ignore_ascii_case("accept");

        let result = tokio::task::spawn_blocking(move || -> String {
            // 1. Direct protocol URI from Toast XML if available
            if let Some(ref uri) = protocol_uri {
                let trimmed = uri.trim();
                if trimmed.contains(':') {
                    shell_open_uri(trimmed);
                    return "protocol".to_string();
                }
            }

            let preferred = if is_accept {
                accept_label.as_deref()
            } else {
                decline_label.as_deref()
            };

            const TOAST_ACCEPT_TERMS: &[&str] = &[
                "aceptar llamada",
                "aceptar",
                "contestar",
                "responder",
                "coger",
                "unirse a la llamada",
                "unirse",
                "answer call",
                "answer",
                "accept",
                "pick up",
                "join call",
                "join",
                "audio",
                "video",
            ];
            const TOAST_DECLINE_TERMS: &[&str] = &[
                "rechazar llamada",
                "rechazar",
                "colgar",
                "ignorar",
                "descartar",
                "decline call",
                "decline",
                "reject",
                "hang up",
                "end call",
                "ignore",
                "dismiss",
            ];

            // 2. Native UI Automation click inside live Windows Toast window
            let (toast_terms, toast_forbidden) = if is_accept {
                (TOAST_ACCEPT_TERMS, TOAST_DECLINE_TERMS)
            } else {
                (TOAST_DECLINE_TERMS, TOAST_ACCEPT_TERMS)
            };
            for hwnd in collect_toast_windows() {
                if invoke_uia_button_in_hwnd(hwnd, preferred, toast_terms, toast_forbidden) {
                    return "uia_toast".to_string();
                }
            }

            // 3. Native UI Automation click inside the calling app's own visible windows
            let lower_app = app_name.to_ascii_lowercase();
            let lower_id = app_id.as_deref().unwrap_or("").to_ascii_lowercase();
            let is_discord = lower_app.contains("discord")
                || lower_app.contains("vesktop")
                || lower_id.contains("discord")
                || lower_id.contains("vesktop");

            const DISCORD_ACCEPT_TERMS: &[&str] = &[
                "unirse a la llamada",
                "join call",
                "unirse con voz",
                "join with voice",
                "contestar llamada",
                "answer call",
                "aceptar llamada",
                "accept call",
                "contestar",
            ];
            const DISCORD_DECLINE_TERMS: &[&str] = &[
                "rechazar llamada",
                "decline call",
                "rechazar",
                "decline",
                "ignorar llamada",
                "ignore call",
            ];

            const APP_ACCEPT_TERMS: &[&str] = &[
                "aceptar llamada",
                "contestar",
                "unirse a la llamada",
                "answer call",
                "accept call",
                "pick up",
                "join call",
                "aceptar",
                "accept",
                "answer",
            ];
            const APP_DECLINE_TERMS: &[&str] = &[
                "rechazar llamada",
                "rechazar",
                "colgar",
                "decline",
                "reject",
                "hang up",
                "ignorar",
                "ignore",
            ];

            let needles = build_match_needles(&app_name, app_id.as_deref());
            let app_hwnds = collect_windows_by_needles(&needles);
            let (app_terms, app_forbidden) = if is_discord {
                if is_accept {
                    (DISCORD_ACCEPT_TERMS, DISCORD_DECLINE_TERMS)
                } else {
                    (DISCORD_DECLINE_TERMS, DISCORD_ACCEPT_TERMS)
                }
            } else if is_accept {
                (APP_ACCEPT_TERMS, APP_DECLINE_TERMS)
            } else {
                (APP_DECLINE_TERMS, APP_ACCEPT_TERMS)
            };
            for hwnd in &app_hwnds {
                if invoke_uia_button_in_hwnd(*hwnd, preferred, app_terms, app_forbidden) {
                    return "uia_app".to_string();
                }
            }

            // 4. Focus app window & send app keyboard shortcut (Discord Ctrl+Enter / Esc, Teams Ctrl+Shift+A/D)
            if let Some(&first_hwnd) = app_hwnds.first() {
                force_focus_hwnd(first_hwnd);
                std::thread::sleep(Duration::from_millis(220));

                if is_discord {
                    if is_accept {
                        send_vk_combo(&[VK_CONTROL, VK_RETURN]);
                    } else {
                        send_vk_combo(&[VK_ESCAPE]);
                    }
                    return "shortcut_discord".to_string();
                }
                if lower_app.contains("teams") || lower_id.contains("teams") {
                    if is_accept {
                        send_vk_combo(&[VK_CONTROL, VK_SHIFT, VK_A]);
                    } else {
                        send_vk_combo(&[VK_CONTROL, VK_SHIFT, VK_D]);
                    }
                    return "shortcut_teams".to_string();
                }
                return "focused".to_string();
            }

            if app_id
                .as_deref()
                .map(|id| id.to_ascii_lowercase().contains("yourphone"))
                .unwrap_or(false)
            {
                shell_open_uri("ms-phone:");
                return "phone_link".to_string();
            }

            "not_found".to_string()
        })
        .await
        .map_err(|e| e.to_string())?;

        Ok(result)
    }
    #[cfg(not(windows))]
    {
        Ok("unsupported".to_string())
    }
}
