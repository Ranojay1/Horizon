use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::{Mutex as AsyncMutex, mpsc};

const FAST_DEFAULT_MODEL: &str = "gemini-4-hydrogen-low";
const DEEP_DEFAULT_MODEL: &str = "gemini-4-neon-high";

const HORIZON_SYSTEM_PROMPT: &str = r#"[SISTEMA HORIZON]
Eres Antigravity integrado en Horizon (asistente nativo de escritorio de Windows 11).
Responde siempre en español, de forma directa, clara y concisa.
Cuando el usuario te pida ejecutar una acción en su PC o en Horizon, responde brevemente e incluye en una línea aparte una etiqueta EXACTA:
[[HORIZON_ACTION:{"type":"set_volume","level":40}]]
[[HORIZON_ACTION:{"type":"toggle_mute"}]]
[[HORIZON_ACTION:{"type":"set_dnd","enabled":true}]]
[[HORIZON_ACTION:{"type":"media","command":"play_pause"}]] (play_pause | next | prev)
[[HORIZON_ACTION:{"type":"timer_start","seconds":600,"label":"Estudio"}]]
[[HORIZON_ACTION:{"type":"timer_pause"}]]
[[HORIZON_ACTION:{"type":"timer_stop"}]]
[[HORIZON_ACTION:{"type":"launch_app","target":"Spotify"}]]
[[HORIZON_ACTION:{"type":"copy_text","text":"contenido"}]]
[[HORIZON_ACTION:{"type":"system","action":"lock"}]] (lock | sleep | restart | shutdown | explorer | settings | taskmgr | recycle_bin)
Usa únicamente estas etiquetas cuando el usuario pida realizar la acción."#;

#[derive(Debug, Clone)]
pub enum AgyStreamEvent {
    Init { conversation_id: String },
    Status { text: String },
    Delta { text: String },
    Done { full_text: String, conversation_id: Option<String> },
    Error { message: String },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AgyAction {
    pub raw: Value,
    pub label: String,
    #[serde(default)]
    pub executed: bool,
    #[serde(default)]
    pub needs_confirm: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SharedAgyMessage {
    pub id: String,
    pub role: String, // "user" | "assistant" | "error"
    pub text: String,
    #[serde(default)]
    pub actions: Vec<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SharedAgyChat {
    #[serde(default)]
    pub version: u64,
    #[serde(default)]
    pub conversation_id: Option<String>,
    #[serde(default = "default_mode")]
    pub mode: String,
    #[serde(default)]
    pub messages: Vec<SharedAgyMessage>,
}

fn default_mode() -> String {
    "fast".to_string()
}

impl Default for SharedAgyChat {
    fn default() -> Self {
        Self {
            version: 0,
            conversation_id: None,
            mode: default_mode(),
            messages: Vec::new(),
        }
    }
}

struct ActiveWorker {
    child: Child,
    stdin: ChildStdin,
    model: String,
    conversation_id: Arc<AsyncMutex<Option<String>>>,
    active_tx: Arc<Mutex<mpsc::UnboundedSender<AgyStreamEvent>>>,
    system_primed: bool,
    stopped: Arc<AtomicBool>,
}

static WORKER: OnceLock<AsyncMutex<Option<ActiveWorker>>> = OnceLock::new();
static SHARED_CHAT_LOCK: Mutex<()> = Mutex::new(());

fn worker_slot() -> &'static AsyncMutex<Option<ActiveWorker>> {
    WORKER.get_or_init(|| AsyncMutex::new(None))
}

fn now_epoch_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn shared_chat_path() -> Option<PathBuf> {
    Some(crate::storage::horizon_data_dir()?.join("agy-chat.json"))
}

pub fn load_shared_chat() -> SharedAgyChat {
    let _guard = SHARED_CHAT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let Some(path) = shared_chat_path() else {
        return SharedAgyChat::default();
    };
    let Ok(bytes) = fs::read(path) else {
        return SharedAgyChat::default();
    };
    serde_json::from_slice(&bytes).unwrap_or_default()
}

pub fn save_shared_chat(chat: &SharedAgyChat) {
    let _guard = SHARED_CHAT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let Some(path) = shared_chat_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let Ok(json) = serde_json::to_vec_pretty(chat) else {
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

pub fn extract_horizon_actions(text: &str) -> Vec<AgyAction> {
    const PREFIX: &str = "[[HORIZON_ACTION:";
    const SUFFIX: &str = "]]";
    let mut actions = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find(PREFIX) {
        let after = &rest[start + PREFIX.len()..];
        let Some(end) = after.find(SUFFIX) else {
            break;
        };
        let json_str = after[..end].trim();
        if let Ok(val) = serde_json::from_str::<Value>(json_str) {
            let kind = val.get("type").and_then(|v| v.as_str()).unwrap_or("");
            let needs_confirm = matches!(kind, "launch_app" | "system" | "copy_text");
            let label = describe_action(&val);
            actions.push(AgyAction {
                raw: val,
                label,
                executed: false,
                needs_confirm,
            });
        }
        rest = &after[end + SUFFIX.len()..];
    }
    actions
}

pub fn strip_action_tags(text: &str) -> String {
    const PREFIX: &str = "[[HORIZON_ACTION:";
    const SUFFIX: &str = "]]";
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find(PREFIX) {
        out.push_str(&rest[..start]);
        let after = &rest[start + PREFIX.len()..];
        let Some(end) = after.find(SUFFIX) else {
            out.push_str(&rest[start..]);
            return out.trim().to_string();
        };
        rest = &after[end + SUFFIX.len()..];
    }
    out.push_str(rest);
    out.lines()
        .map(str::trim_end)
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string()
}

pub fn describe_action(val: &Value) -> String {
    let kind = val.get("type").and_then(|v| v.as_str()).unwrap_or("");
    match kind {
        "set_volume" => format!(
            "Volumen {}%",
            val.get("level").and_then(|v| v.as_u64()).unwrap_or(50)
        ),
        "toggle_mute" => "Silenciar / Activar audio".to_string(),
        "set_dnd" => {
            if val.get("enabled").and_then(|v| v.as_bool()).unwrap_or(true) {
                "Activar No molestar".to_string()
            } else {
                "Desactivar No molestar".to_string()
            }
        }
        "media" => format!(
            "Música: {}",
            val.get("command").and_then(|v| v.as_str()).unwrap_or("play_pause")
        ),
        "timer_start" => format!(
            "Temporizador {}s",
            val.get("seconds").and_then(|v| v.as_u64()).unwrap_or(60)
        ),
        "timer_pause" => "Pausar temporizador".to_string(),
        "timer_stop" => "Detener temporizador".to_string(),
        "launch_app" => format!(
            "Abrir {}",
            val.get("target").and_then(|v| v.as_str()).unwrap_or("app")
        ),
        "copy_text" => "Copiar texto al portapapeles".to_string(),
        "system" => format!(
            "Sistema: {}",
            val.get("action").and_then(|v| v.as_str()).unwrap_or("")
        ),
        other => format!("Acción: {}", other),
    }
}

pub fn execute_horizon_action(val: &Value) -> Result<String, String> {
    let kind = val.get("type").and_then(|v| v.as_str()).unwrap_or("");
    match kind {
        "set_volume" => {
            let lvl = val.get("level").and_then(|v| v.as_u64()).unwrap_or(50) as u32;
            let applied = crate::audio::set_master_volume(lvl)?;
            Ok(format!("Volumen ajustado a {}%", applied))
        }
        "toggle_mute" => {
            let m = crate::audio::toggle_master_mute()?;
            Ok(if m { "Audio silenciado" } else { "Audio activado" }.to_string())
        }
        "set_dnd" => {
            let en = val.get("enabled").and_then(|v| v.as_bool()).unwrap_or(true);
            crate::notifications::set_dnd(en)?;
            Ok(if en {
                "No molestar activado"
            } else {
                "No molestar desactivado"
            }
            .to_string())
        }
        "media" => {
            let cmd = val
                .get("command")
                .and_then(|v| v.as_str())
                .unwrap_or("play_pause");
            let mapped = if cmd == "prev" { "previous" } else { cmd };
            crate::media::media_control(mapped)?;
            Ok(format!("Control multimedia: {}", mapped))
        }
        "timer_start" => {
            let secs = val.get("seconds").and_then(|v| v.as_u64()).unwrap_or(60);
            let lbl = val.get("label").and_then(|v| v.as_str());
            crate::timers::write_external_timer_command("start", Some(secs), lbl)?;
            Ok(format!("Temporizador iniciado ({}s)", secs))
        }
        "timer_pause" => {
            crate::timers::write_external_timer_command("pause", None, None)?;
            Ok("Temporizador en pausa".to_string())
        }
        "timer_stop" => {
            crate::timers::write_external_timer_command("stop", None, None)?;
            Ok("Temporizador detenido".to_string())
        }
        "launch_app" => {
            let target = val.get("target").and_then(|v| v.as_str()).unwrap_or("");
            crate::windows_mgr::launch_app(target, false)?;
            Ok(format!("Abierto: {}", target))
        }
        "copy_text" => {
            let txt = val.get("text").and_then(|v| v.as_str()).unwrap_or("");
            crate::launcher::write_clipboard_text(txt)?;
            Ok("Texto copiado".to_string())
        }
        "system" => {
            let act = val.get("action").and_then(|v| v.as_str()).unwrap_or("");
            crate::launcher::run_system_action(act)?;
            Ok(format!("Comando ejecutado: {}", act))
        }
        _ => Err(format!("Acción desconocida: {}", kind)),
    }
}

fn resolve_agy_executable() -> String {
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        let candidate = PathBuf::from(local).join("agy").join("bin").join("agy.exe");
        if candidate.exists() {
            return candidate.to_string_lossy().to_string();
        }
    }
    "agy".to_string()
}

pub fn resolve_model(mode: &str, custom_model: &str) -> String {
    let trimmed = custom_model.trim();
    if !trimmed.is_empty() {
        return trimmed.to_string();
    }
    if mode == "deep" {
        DEEP_DEFAULT_MODEL.to_string()
    } else {
        FAST_DEFAULT_MODEL.to_string()
    }
}

fn friendly_tool_status(tool_name: &str) -> String {
    match tool_name {
        "run_command" => "Ejecutando comando…".to_string(),
        "search_web" => "Buscando en la web…".to_string(),
        "read_url_content" => "Leyendo página web…".to_string(),
        other => format!("Usando {}…", other),
    }
}

pub async fn reset_session() {
    let mut slot = worker_slot().lock().await;
    if let Some(mut w) = slot.take() {
        w.stopped.store(true, Ordering::SeqCst);
        let _ = w.child.kill().await;
    }
}

pub fn build_stream_input_message(content: &str) -> Value {
    serde_json::json!({
        "event": "user",
        "message": { "content": content }
    })
}

async fn spawn_worker(
    model: &str,
    tx: mpsc::UnboundedSender<AgyStreamEvent>,
) -> Result<ActiveWorker, String> {
    let bin = resolve_agy_executable();
    let mut cmd = Command::new(&bin);
    cmd.arg("--input-format")
        .arg("stream-json")
        .arg("--output-format")
        .arg("stream-json")
        .arg("--disable-slash-commands")
        .arg("--model")
        .arg(model)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    if let Some(home) = std::env::var_os("USERPROFILE") {
        cmd.current_dir(home);
    }
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("No se pudo iniciar Antigravity CLI ({}): {}", bin, e))?;
    let stdin = child.stdin.take().ok_or("No stdin from agy")?;
    let stdout = child.stdout.take().ok_or("No stdout from agy")?;
    let conv_id = Arc::new(AsyncMutex::new(None));
    let conv_ref = Arc::clone(&conv_id);
    let active_tx = Arc::new(Mutex::new(tx));
    let tx_ref = Arc::clone(&active_tx);
    let stopped = Arc::new(AtomicBool::new(false));
    let stopped_ref = Arc::clone(&stopped);

    let emit = move |ev: AgyStreamEvent| {
        if let Ok(sender) = tx_ref.lock() {
            let _ = sender.send(ev);
        }
    };

    tokio::spawn(async move {
        let mut reader = BufReader::new(stdout).lines();
        let mut partial = String::new();
        while let Ok(Some(line)) = reader.next_line().await {
            if stopped_ref.load(Ordering::SeqCst) {
                break;
            }
            let Ok(val) = serde_json::from_str::<Value>(line.trim()) else {
                continue;
            };
            match val.get("event").and_then(|v| v.as_str()).unwrap_or("") {
                "init" => {
                    if let Some(cid) = val.get("conversation_id").and_then(|v| v.as_str()) {
                        *conv_ref.lock().await = Some(cid.to_string());
                        emit(AgyStreamEvent::Init {
                            conversation_id: cid.to_string(),
                        });
                    }
                }
                "step_update" => {
                    if let Some(su) = val.get("step_update") {
                        let st = su.get("step_type").and_then(|v| v.as_str()).unwrap_or("");
                        let state = su.get("state").and_then(|v| v.as_str()).unwrap_or("");
                        if st == "user_input" {
                            partial.clear();
                            emit(AgyStreamEvent::Status {
                                text: "Pensando…".to_string(),
                            });
                        } else if st == "tool" && state == "ACTIVE" {
                            let tool = su
                                .get("tool_name")
                                .and_then(|v| v.as_str())
                                .unwrap_or("herramienta");
                            emit(AgyStreamEvent::Status {
                                text: friendly_tool_status(tool),
                            });
                        } else if st == "agent_response"
                            && let Some(delta) = su.get("text_delta").and_then(|v| v.as_str())
                            && !delta.is_empty()
                        {
                            partial.push_str(delta);
                            emit(AgyStreamEvent::Delta {
                                text: delta.to_string(),
                            });
                        }
                    }
                }
                "result" => {
                    let res = val.get("result");
                    let status = res
                        .and_then(|r| r.get("status"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("SUCCESS");
                    let cid = res
                        .and_then(|r| r.get("conversation_id"))
                        .and_then(|v| v.as_str())
                        .map(ToString::to_string)
                        .or(conv_ref.lock().await.clone());
                    if status == "ERROR" {
                        let msg = res
                            .and_then(|r| r.get("error"))
                            .and_then(|v| v.as_str())
                            .unwrap_or("Error en Antigravity")
                            .to_string();
                        emit(AgyStreamEvent::Error { message: msg });
                    } else {
                        let full = res
                            .and_then(|r| r.get("response"))
                            .and_then(|v| v.as_str())
                            .map(ToString::to_string)
                            .filter(|s| !s.trim().is_empty())
                            .unwrap_or_else(|| std::mem::take(&mut partial));
                        emit(AgyStreamEvent::Done {
                            full_text: full,
                            conversation_id: cid,
                        });
                    }
                    partial.clear();
                }
                _ => {}
            }
        }
    });

    Ok(ActiveWorker {
        child,
        stdin,
        model: model.to_string(),
        conversation_id: conv_id,
        active_tx,
        system_primed: false,
        stopped,
    })
}

/// Sends a prompt to the persistent `agy` CLI worker and streams events back via `tx`.
pub async fn send_prompt(
    prompt: String,
    mode: String,
    custom_model: String,
    tx: mpsc::UnboundedSender<AgyStreamEvent>,
) -> Result<(), String> {
    let model = resolve_model(&mode, &custom_model);
    let mut slot = worker_slot().lock().await;

    let need_spawn = match slot.as_mut() {
        Some(w) => w.model != model || matches!(w.child.try_wait(), Ok(Some(_)) | Err(_)),
        None => true,
    };

    if need_spawn {
        if let Some(mut old) = slot.take() {
            old.stopped.store(true, Ordering::SeqCst);
            let _ = old.child.kill().await;
        }
        *slot = Some(spawn_worker(&model, tx.clone()).await?);
    }

    let write_res = {
        let worker = slot.as_mut().ok_or("No agy worker")?;
        if let Ok(mut sender) = worker.active_tx.lock() {
            *sender = tx.clone();
        }
        let content = if !worker.system_primed {
            worker.system_primed = true;
            format!("{}\n\nUsuario: {}", HORIZON_SYSTEM_PROMPT, prompt)
        } else {
            prompt.clone()
        };
        let line = build_stream_input_message(&content);
        let mut bytes = serde_json::to_vec(&line).map_err(|e| e.to_string())?;
        bytes.push(b'\n');
        match worker.stdin.write_all(&bytes).await {
            Ok(()) => worker.stdin.flush().await,
            Err(e) => Err(e),
        }
    };

    if write_res.is_err() {
        if let Some(mut old) = slot.take() {
            old.stopped.store(true, Ordering::SeqCst);
            let _ = old.child.kill().await;
        }
        let mut fresh = spawn_worker(&model, tx).await?;
        let content = format!("{}\n\nUsuario: {}", HORIZON_SYSTEM_PROMPT, prompt);
        fresh.system_primed = true;
        let line = build_stream_input_message(&content);
        let mut bytes = serde_json::to_vec(&line).map_err(|e| e.to_string())?;
        bytes.push(b'\n');
        fresh
            .stdin
            .write_all(&bytes)
            .await
            .map_err(|e| format!("No se pudo escribir al worker agy: {}", e))?;
        fresh
            .stdin
            .flush()
            .await
            .map_err(|e| format!("Error enviando turno a agy: {}", e))?;
        *slot = Some(fresh);
    } else if let Some(worker) = slot.as_ref() {
        let _ = &worker.conversation_id;
    }

    let _ = now_epoch_ms();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stream_input_message_contains_event_field() {
        let msg = build_stream_input_message("hola");
        assert_eq!(msg.get("event").and_then(|v| v.as_str()), Some("user"));
        assert_eq!(
            msg.get("message")
                .and_then(|m| m.get("content"))
                .and_then(|v| v.as_str()),
            Some("hola")
        );
    }

    #[test]
    fn parses_and_strips_horizon_action_tags() {
        let raw = "Subiendo el volumen ahora.\n[[HORIZON_ACTION:{\"type\":\"set_volume\",\"level\":75}]]\n[[HORIZON_ACTION:{\"type\":\"launch_app\",\"target\":\"Spotify\"}]]";
        let actions = extract_horizon_actions(raw);
        assert_eq!(actions.len(), 2);
        assert!(!actions[0].needs_confirm);
        assert_eq!(actions[0].label, "Volumen 75%");
        assert!(actions[1].needs_confirm);
        assert_eq!(strip_action_tags(raw), "Subiendo el volumen ahora.");
    }

    #[test]
    fn resolves_models_and_describes_system_actions() {
        assert_eq!(resolve_model("fast", ""), FAST_DEFAULT_MODEL);
        assert_eq!(resolve_model("deep", ""), DEEP_DEFAULT_MODEL);
        assert_eq!(resolve_model("fast", "custom-model"), "custom-model");
        let v = serde_json::json!({"type": "system", "action": "lock"});
        assert_eq!(describe_action(&v), "Sistema: lock");
        let dnd = serde_json::json!({"type": "set_dnd", "enabled": true});
        assert_eq!(describe_action(&dnd), "Activar No molestar");
    }
}
