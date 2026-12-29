use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::sync::Mutex;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct DiscordParticipant {
    pub id: String,
    pub username: String,
    pub avatar_url: String,
    pub avatar_key: String,
    pub muted: bool,
    pub deafened: bool,
}

#[derive(Debug, Clone, Serialize, Default, PartialEq, Eq)]
pub struct DiscordVoiceState {
    pub connected: bool,
    pub username: Option<String>,
    pub channel_name: Option<String>,
    pub participants: Vec<DiscordParticipant>,
    pub self_mute: bool,
    pub self_deaf: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct DiscordAuthResult {
    pub username: String,
}

struct RpcConnection {
    pipe: File,
    nonce: u64,
    username: String,
}

static RPC_CLIENT: Mutex<Option<RpcConnection>> = Mutex::new(None);

impl RpcConnection {
    fn open_pipe() -> Result<File, String> {
        for i in 0..10 {
            let path = format!(r"\\.\pipe\discord-ipc-{}", i);
            if let Ok(file) = OpenOptions::new().read(true).write(true).open(&path) {
                return Ok(file);
            }
        }
        Err("Discord Desktop no está abierto (pipe discord-ipc no disponible).".to_string())
    }

    fn write_frame(&mut self, opcode: u32, payload: &Value) -> Result<(), String> {
        let body = serde_json::to_vec(payload).map_err(|e| e.to_string())?;
        let mut header = [0u8; 8];
        header[0..4].copy_from_slice(&opcode.to_le_bytes());
        header[4..8].copy_from_slice(&(body.len() as u32).to_le_bytes());
        self.pipe.write_all(&header).map_err(|e| e.to_string())?;
        self.pipe.write_all(&body).map_err(|e| e.to_string())?;
        self.pipe.flush().map_err(|e| e.to_string())?;
        Ok(())
    }

    fn read_frame(&mut self) -> Result<(u32, Value), String> {
        let mut header = [0u8; 8];
        self.pipe
            .read_exact(&mut header)
            .map_err(|e| format!("Error leyendo respuesta de Discord: {}", e))?;
        let opcode = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
        let len = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
        if len > 4_000_000 {
            return Err("Frame IPC demasiado grande".to_string());
        }
        let mut buf = vec![0u8; len];
        self.pipe
            .read_exact(&mut buf)
            .map_err(|e| format!("Error leyendo payload de Discord: {}", e))?;
        let val: Value = serde_json::from_slice(&buf).map_err(|e| e.to_string())?;
        Ok((opcode, val))
    }

    fn send_command(&mut self, cmd: &str, args: Value) -> Result<Value, String> {
        self.nonce += 1;
        let nonce_str = format!("horizon-{}", self.nonce);
        self.write_frame(1, &json!({ "cmd": cmd, "args": args, "nonce": nonce_str }))?;
        for _ in 0..16 {
            let (op, val) = self.read_frame()?;
            if op == 2 {
                return Err("Discord cerró la conexión RPC".to_string());
            }
            if val.get("nonce").and_then(|v| v.as_str()) == Some(nonce_str.as_str()) {
                if val.get("evt").and_then(|v| v.as_str()) == Some("ERROR") {
                    let msg = val
                        .get("data")
                        .and_then(|d| d.get("message"))
                        .and_then(|m| m.as_str())
                        .unwrap_or("Error RPC de Discord");
                    return Err(msg.to_string());
                }
                return Ok(val);
            }
        }
        Err("Tiempo de espera agotado esperando respuesta de Discord".to_string())
    }
}

#[derive(Deserialize)]
struct OAuthTokenResponse {
    access_token: String,
    #[serde(default)]
    refresh_token: Option<String>,
}

fn try_ipc_authenticate(cid: &str, token: &str) -> Result<String, String> {
    let pipe = RpcConnection::open_pipe()?;
    let mut conn = RpcConnection {
        pipe,
        nonce: 0,
        username: String::new(),
    };
    conn.write_frame(0, &json!({ "v": 1, "client_id": cid }))?;
    let (_, ready) = conn.read_frame()?;
    if ready.get("evt").and_then(|v| v.as_str()) == Some("ERROR") {
        return Err("Error en handshake con Discord".to_string());
    }
    let resp = conn.send_command("AUTHENTICATE", json!({ "access_token": token }))?;
    let user = resp
        .get("data")
        .and_then(|d| d.get("user"))
        .and_then(|u| u.get("username"))
        .and_then(|n| n.as_str())
        .unwrap_or("Discord")
        .to_string();
    conn.username = user.clone();
    if let Ok(mut guard) = RPC_CLIENT.lock() {
        *guard = Some(conn);
    }
    Ok(user)
}

pub async fn connect_discord_rpc(
    client_id: &str,
    client_secret: Option<&str>,
) -> Result<DiscordAuthResult, String> {
    let cid = client_id.trim().to_string();
    let existing = crate::secrets::load_discord_secrets();
    let secret = client_secret
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .unwrap_or(existing.client_secret);
    if cid.is_empty() || secret.is_empty() {
        return Err("Introduce tu Client ID y Client Secret de Discord.".to_string());
    }

    let cid_c = cid.clone();
    let (mut conn, code) = tokio::task::spawn_blocking(move || -> Result<(RpcConnection, String), String> {
        let pipe = RpcConnection::open_pipe()?;
        let mut conn = RpcConnection {
            pipe,
            nonce: 0,
            username: String::new(),
        };
        conn.write_frame(0, &json!({ "v": 1, "client_id": cid_c }))?;
        let (_, ready) = conn.read_frame()?;
        if ready.get("evt").and_then(|v| v.as_str()) == Some("ERROR") {
            let msg = ready
                .get("data")
                .and_then(|d| d.get("message"))
                .and_then(|m| m.as_str())
                .unwrap_or("Error en handshake con Discord");
            return Err(msg.to_string());
        }
        let auth_resp = conn.send_command(
            "AUTHORIZE",
            json!({
                "client_id": cid_c,
                "scopes": ["rpc", "rpc.voice.read", "rpc.voice.write", "identify"],
            }),
        )?;
        let code = auth_resp
            .get("data")
            .and_then(|d| d.get("code"))
            .and_then(|c| c.as_str())
            .ok_or("Discord no devolvió código de autorización.")?
            .to_string();
        Ok((conn, code))
    })
    .await
    .map_err(|e| e.to_string())??;

    let http = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(12))
        .build()
        .map_err(|e| e.to_string())?;
    let token_resp = http
        .post("https://discord.com/api/oauth2/token")
        .form(&[
            ("client_id", cid.as_str()),
            ("client_secret", secret.as_str()),
            ("grant_type", "authorization_code"),
            ("code", code.as_str()),
            ("redirect_uri", "http://127.0.0.1"),
        ])
        .send()
        .await
        .map_err(|e| format!("Error al pedir token OAuth2: {}", e))?;
    if !token_resp.status().is_success() {
        return Err(format!("Discord OAuth2 rechazó el intercambio (HTTP {})", token_resp.status()));
    }
    let token_data: OAuthTokenResponse = token_resp
        .json()
        .await
        .map_err(|e| format!("Respuesta OAuth2 inválida: {}", e))?;

    let access_token = token_data.access_token;
    let refresh_token = token_data.refresh_token;
    let at_c = access_token.clone();
    let username = tokio::task::spawn_blocking(move || -> Result<String, String> {
        let resp = conn.send_command("AUTHENTICATE", json!({ "access_token": at_c }))?;
        let user = resp
            .get("data")
            .and_then(|d| d.get("user"))
            .and_then(|u| u.get("username"))
            .and_then(|n| n.as_str())
            .unwrap_or("Discord")
            .to_string();
        conn.username = user.clone();
        if let Ok(mut guard) = RPC_CLIENT.lock() {
            *guard = Some(conn);
        }
        Ok(user)
    })
    .await
    .map_err(|e| e.to_string())??;

    crate::secrets::save_discord_secrets(&crate::secrets::DiscordSecrets {
        client_secret: secret,
        access_token,
        refresh_token,
    })?;
    Ok(DiscordAuthResult { username })
}

pub async fn reconnect_discord_rpc(client_id: &str) -> Result<DiscordAuthResult, String> {
    let cid = client_id.trim().to_string();
    let mut saved = crate::secrets::load_discord_secrets();
    let token = saved.access_token.trim().to_string();
    let secret = saved.client_secret.trim().to_string();
    let rtoken = saved.refresh_token.as_deref().unwrap_or("").trim().to_string();
    if cid.is_empty() || (token.is_empty() && rtoken.is_empty()) {
        return Err("Faltan credenciales guardadas".to_string());
    }

    if !token.is_empty() {
        let cid_c = cid.clone();
        let tok_c = token.clone();
        let attempt = tokio::task::spawn_blocking(move || try_ipc_authenticate(&cid_c, &tok_c))
            .await
            .map_err(|e| e.to_string())?;
        match attempt {
            Ok(username) => return Ok(DiscordAuthResult { username }),
            Err(err) => {
                if err.contains("pipe discord-ipc") || rtoken.is_empty() || secret.is_empty() {
                    return Err(err);
                }
            }
        }
    }

    let http = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(12))
        .build()
        .map_err(|e| e.to_string())?;
    let refresh_resp = http
        .post("https://discord.com/api/oauth2/token")
        .form(&[
            ("client_id", cid.as_str()),
            ("client_secret", secret.as_str()),
            ("grant_type", "refresh_token"),
            ("refresh_token", rtoken.as_str()),
        ])
        .send()
        .await
        .map_err(|e| format!("Error al refrescar token OAuth2: {}", e))?;
    if !refresh_resp.status().is_success() {
        return Err(format!("Discord rechazó el refresh_token (HTTP {})", refresh_resp.status()));
    }
    let refreshed: OAuthTokenResponse = refresh_resp
        .json()
        .await
        .map_err(|e| format!("Respuesta OAuth2 inválida: {}", e))?;
    let new_access = refreshed.access_token;
    let new_refresh = refreshed.refresh_token.or(Some(rtoken));
    let cid_c = cid.clone();
    let na_c = new_access.clone();
    let username = tokio::task::spawn_blocking(move || try_ipc_authenticate(&cid_c, &na_c))
        .await
        .map_err(|e| e.to_string())??;

    saved.access_token = new_access;
    saved.refresh_token = new_refresh;
    crate::secrets::save_discord_secrets(&saved)?;
    Ok(DiscordAuthResult { username })
}

pub fn disconnect_discord_rpc() {
    if let Ok(mut guard) = RPC_CLIENT.lock() {
        *guard = None;
    }
    let _ = crate::secrets::clear_discord_tokens();
}

pub fn is_discord_connected() -> bool {
    RPC_CLIENT.lock().map(|g| g.is_some()).unwrap_or(false)
}

pub async fn get_discord_voice_state() -> DiscordVoiceState {
    let state = tokio::task::spawn_blocking(|| {
        let mut guard = match RPC_CLIENT.lock() {
            Ok(g) => g,
            Err(_) => return DiscordVoiceState::default(),
        };
        let Some(conn) = guard.as_mut() else {
            return DiscordVoiceState::default();
        };
        let username_self = (!conn.username.is_empty()).then(|| conn.username.clone());
        let resp = match conn.send_command("GET_SELECTED_VOICE_CHANNEL", json!({})) {
            Ok(v) => v,
            Err(_) => {
                *guard = None;
                return DiscordVoiceState::default();
            }
        };
        let data = resp.get("data");
        let channel_name = data
            .and_then(|d| d.get("name"))
            .and_then(|n| n.as_str())
            .map(ToString::to_string);
        let mut participants = Vec::new();
        if let Some(states) = data.and_then(|d| d.get("voice_states")).and_then(|v| v.as_array()) {
            for vs in states {
                let Some(user) = vs.get("user") else {
                    continue;
                };
                let id = user.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string();
                let username = vs
                    .get("nick")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                    .or_else(|| user.get("global_name").and_then(|v| v.as_str()))
                    .or_else(|| user.get("username").and_then(|v| v.as_str()))
                    .unwrap_or("Usuario")
                    .to_string();
                let avatar_url = match user.get("avatar").and_then(|v| v.as_str()) {
                    Some(hash) if !hash.is_empty() && !id.is_empty() => {
                        format!("https://cdn.discordapp.com/avatars/{}/{}.png?size=64", id, hash)
                    }
                    _ => "https://cdn.discordapp.com/embed/avatars/0.png".to_string(),
                };
                let avatar_key = format!("discord_avatar::{}", id);
                let state_obj = vs.get("voice_state");
                let muted = state_obj
                    .and_then(|s| s.get("self_mute").and_then(|v| v.as_bool()))
                    .unwrap_or(false)
                    || state_obj
                        .and_then(|s| s.get("mute").and_then(|v| v.as_bool()))
                        .unwrap_or(false);
                let deafened = state_obj
                    .and_then(|s| s.get("self_deaf").and_then(|v| v.as_bool()))
                    .unwrap_or(false)
                    || state_obj
                        .and_then(|s| s.get("deaf").and_then(|v| v.as_bool()))
                        .unwrap_or(false);
                participants.push(DiscordParticipant {
                    id,
                    username,
                    avatar_url,
                    avatar_key,
                    muted,
                    deafened,
                });
            }
        }
        let (self_mute, self_deaf) = conn
            .send_command("GET_VOICE_SETTINGS", json!({}))
            .ok()
            .map(|v| {
                let d = v.get("data");
                (
                    d.and_then(|x| x.get("mute")).and_then(|b| b.as_bool()).unwrap_or(false),
                    d.and_then(|x| x.get("deaf")).and_then(|b| b.as_bool()).unwrap_or(false),
                )
            })
            .unwrap_or((false, false));
        DiscordVoiceState {
            connected: true,
            username: username_self,
            channel_name,
            participants,
            self_mute,
            self_deaf,
        }
    })
    .await
    .unwrap_or_default();

    // Fetch missing participant avatars into GPU cache via WIC
    let missing: Vec<(String, String)> = state
        .participants
        .iter()
        .filter(|p| !p.id.is_empty() && crate::icons::get_cached_icon(&p.avatar_key).is_none())
        .take(6)
        .map(|p| (p.avatar_key.clone(), p.avatar_url.clone()))
        .collect();
    if !missing.is_empty()
        && let Ok(http) = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(5))
            .build()
    {
        for (key, url) in missing {
            if let Ok(resp) = http.get(&url).send().await
                && resp.status().is_success()
                && let Ok(bytes) = resp.bytes().await
                && let Some(bmp) = crate::wic::decode_image_to_bgra(&bytes, 64)
            {
                crate::icons::put_cached_icon(&key, bmp);
            }
        }
    }

    state
}

pub fn discord_toggle_mute() -> Result<(bool, bool), String> {
    let mut guard = RPC_CLIENT.lock().map_err(|e| e.to_string())?;
    let conn = guard.as_mut().ok_or("Discord RPC no está conectado")?;
    let cur = conn.send_command("GET_VOICE_SETTINGS", json!({}))?;
    let cur_mute = cur
        .get("data")
        .and_then(|d| d.get("mute"))
        .and_then(|b| b.as_bool())
        .unwrap_or(false);
    let updated = conn.send_command("SET_VOICE_SETTINGS", json!({ "mute": !cur_mute }))?;
    let d = updated.get("data");
    Ok((
        d.and_then(|x| x.get("mute")).and_then(|b| b.as_bool()).unwrap_or(!cur_mute),
        d.and_then(|x| x.get("deaf")).and_then(|b| b.as_bool()).unwrap_or(false),
    ))
}

pub fn discord_toggle_deafen() -> Result<(bool, bool), String> {
    let mut guard = RPC_CLIENT.lock().map_err(|e| e.to_string())?;
    let conn = guard.as_mut().ok_or("Discord RPC no está conectado")?;
    let cur = conn.send_command("GET_VOICE_SETTINGS", json!({}))?;
    let cur_deaf = cur
        .get("data")
        .and_then(|d| d.get("deaf"))
        .and_then(|b| b.as_bool())
        .unwrap_or(false);
    let updated = conn.send_command("SET_VOICE_SETTINGS", json!({ "deaf": !cur_deaf }))?;
    let d = updated.get("data");
    Ok((
        d.and_then(|x| x.get("mute")).and_then(|b| b.as_bool()).unwrap_or(false),
        d.and_then(|x| x.get("deaf")).and_then(|b| b.as_bool()).unwrap_or(!cur_deaf),
    ))
}
