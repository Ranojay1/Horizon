use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use tauri::{AppHandle, Emitter};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::Mutex as AsyncMutex;

const FAST_DEFAULT_MODEL: &str = "gemini-4-hydrogen-low";
const DEEP_DEFAULT_MODEL: &str = "gemini-4-neon-high";

const HORIZON_SYSTEM_PROMPT: &str = r#"[SISTEMA HORIZON]
Eres Antigravity integrado en Horizon (asistente de escritorio de Windows 11).
Responde siempre en español, de forma directa, clara y concisa.
Cuando el usuario te pida ejecutar una acción en su PC o en Horizon (volumen, silenciar una app, música, temporizador, No molestar, abrir/cerrar apps, copiar texto, bloquear/suspender/reiniciar/apagar), responde brevemente e incluye en una línea aparte una o varias etiquetas EXACTAS con este formato (sin bloques markdown alrededor):

[[HORIZON_ACTION:{"type":"set_volume","level":40}]]
[[HORIZON_ACTION:{"type":"toggle_mute"}]]
[[HORIZON_ACTION:{"type":"set_app_volume","app":"discord","level":30}]]
[[HORIZON_ACTION:{"type":"mute_app","app":"discord"}]]
[[HORIZON_ACTION:{"type":"set_dnd","enabled":true}]]
[[HORIZON_ACTION:{"type":"media","command":"play_pause"}]]  (play_pause | next | prev)
[[HORIZON_ACTION:{"type":"timer_start","seconds":600,"label":"Estudio"}]]
[[HORIZON_ACTION:{"type":"timer_pause"}]]
[[HORIZON_ACTION:{"type":"timer_stop"}]]
[[HORIZON_ACTION:{"type":"launch_app","target":"Spotify"}]]  (nombre de app, ruta o URL https://)
[[HORIZON_ACTION:{"type":"close_app","app":"Chrome"}]]
[[HORIZON_ACTION:{"type":"copy_text","text":"contenido"}]]
[[HORIZON_ACTION:{"type":"system","action":"lock"}]]  (lock | sleep | restart | shutdown | explorer | settings | taskmgr | recycle_bin)

Usa únicamente estas etiquetas cuando el usuario pida realizar la acción. Si solo pregunta o charla, responde normal sin etiquetas."#;

#[derive(Debug, Clone, Serialize)]
pub struct AgyModel {
    pub id: String,
    pub label: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct AgyEventPayload {
    pub kind: String,
    pub conversation_id: Option<String>,
    pub text: Option<String>,
    pub tool: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SharedAgyMessage {
    pub id: String,
    pub role: String,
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

#[derive(Debug, Clone, Serialize, Default)]
pub struct PcContextPreview {
    pub active_window: Option<String>,
    pub ram_summary: String,
    pub battery_summary: Option<String>,
    pub clipboard_chars: usize,
    pub dnd_enabled: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct HorizonActionResult {
    pub ok: bool,
    pub summary: String,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct AgyLiveState {
    pub streaming: bool,
    pub conversation_id: Option<String>,
    pub status: Option<String>,
    pub tool: Option<String>,
    pub partial_text: String,
    pub started_at_ms: Option<u64>,
}

struct ActiveWorker {
    child: Child,
    stdin: ChildStdin,
    model: String,
    effort: Option<String>,
    auto_approve: bool,
    requested_conv_id: Option<String>,
    conversation_id: Arc<AsyncMutex<Option<String>>>,
    system_primed: bool,
    turn_count: usize,
    turn_pending: Arc<AtomicBool>,
    stopped: Arc<AtomicBool>,
    reader_task: tauri::async_runtime::JoinHandle<()>,
}

static WORKER: OnceLock<AsyncMutex<Option<ActiveWorker>>> = OnceLock::new();
static LIVE_STATE: OnceLock<std::sync::Mutex<AgyLiveState>> = OnceLock::new();
static SHARED_CHAT_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
static TIMER_CMD_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn worker_slot() -> &'static AsyncMutex<Option<ActiveWorker>> {
    WORKER.get_or_init(|| AsyncMutex::new(None))
}

fn live_state() -> &'static std::sync::Mutex<AgyLiveState> {
    LIVE_STATE.get_or_init(|| std::sync::Mutex::new(AgyLiveState::default()))
}

fn clear_live_state(conv_id: Option<String>) {
    if let Ok(mut st) = live_state().lock() {
        st.streaming = false;
        st.status = None;
        st.tool = None;
        st.partial_text.clear();
        st.started_at_ms = None;
        if let Some(cid) = conv_id {
            st.conversation_id = Some(cid);
        }
    }
}

fn finalize_shared_chat_on_disk(
    conv_id: Option<String>,
    target_role: &str,
    text: String,
    only_fill_placeholder: bool,
) {
    let _guard = SHARED_CHAT_LOCK.lock();
    let Some(path) = shared_chat_path() else {
        return;
    };
    let Ok(bytes) = fs::read(&path) else {
        return;
    };
    let Ok(mut chat) = serde_json::from_slice::<SharedAgyChat>(&bytes) else {
        return;
    };
    if let Some(cid) = conv_id {
        chat.conversation_id = Some(cid);
    }
    let final_text = if text.trim().is_empty() {
        "(Sin respuesta)".to_string()
    } else {
        text
    };

    let mut changed = false;
    if let Some(last) = chat.messages.last_mut() {
        if last.role == "assistant" && last.text.trim().is_empty() {
            last.role = target_role.to_string();
            last.text = final_text;
            changed = true;
        } else if !only_fill_placeholder && (last.role == "user" || target_role == "error") {
            let prefix = if target_role == "error" { "e" } else { "a" };
            chat.messages.push(SharedAgyMessage {
                id: format!("{}-{}", prefix, now_epoch_ms()),
                role: target_role.to_string(),
                text: final_text,
                actions: Vec::new(),
            });
            changed = true;
        }
    } else if !only_fill_placeholder {
        let prefix = if target_role == "error" { "e" } else { "a" };
        chat.messages.push(SharedAgyMessage {
            id: format!("{}-{}", prefix, now_epoch_ms()),
            role: target_role.to_string(),
            text: final_text,
            actions: Vec::new(),
        });
        changed = true;
    }

    if !changed {
        return;
    }

    if chat.messages.len() > 60 {
        let drop_n = chat.messages.len() - 60;
        chat.messages.drain(0..drop_n);
    }
    chat.version = now_epoch_ms().max(chat.version.saturating_add(1));
    let Ok(json) = serde_json::to_vec_pretty(&chat) else {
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

fn now_epoch_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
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

fn shared_chat_path() -> Option<PathBuf> {
    horizon_data_dir().map(|d| d.join("agy-chat.json"))
}

fn external_timer_cmd_path() -> Option<PathBuf> {
    horizon_data_dir().map(|d| d.join("zenith-timer-cmd.json"))
}

fn resolve_agy_executable() -> String {
    if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
        let candidate = PathBuf::from(local_app_data)
            .join("agy")
            .join("bin")
            .join("agy.exe");
        if candidate.exists() {
            return candidate.to_string_lossy().to_string();
        }
    }
    "agy".to_string()
}

fn model_has_embedded_effort(model: &str) -> bool {
    let lower = model.trim().to_ascii_lowercase();
    [
        "-none",
        "-low",
        "-medium",
        "-high",
        "-xhigh",
        "-max",
        "(none)",
        "(low)",
        "(medium)",
        "(high)",
        "(xhigh)",
        "(max)",
    ]
    .iter()
    .any(|suffix| lower.ends_with(suffix))
}

fn resolve_model_and_effort(model: Option<String>, mode: Option<String>) -> (String, Option<String>) {
    let mode_str = mode.unwrap_or_else(|| "fast".to_string());
    if mode_str == "deep" {
        let m = model
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| DEEP_DEFAULT_MODEL.to_string());
        let effort = if model_has_embedded_effort(&m) {
            None
        } else {
            Some("high".to_string())
        };
        (m, effort)
    } else {
        let m = model
            .map(|s| s.trim().to_string())
            .filter(|s| {
                let lower = s.to_ascii_lowercase();
                lower.ends_with("-low") || lower.ends_with("(low)")
            })
            .unwrap_or_else(|| FAST_DEFAULT_MODEL.to_string());
        let effort = if model_has_embedded_effort(&m) {
            None
        } else {
            Some("low".to_string())
        };
        (m, effort)
    }
}

fn friendly_tool_status(tool_name: &str) -> String {
    match tool_name {
        "run_command" | "command_status" | "send_command_input" => {
            "Ejecutando comando…".to_string()
        }
        "search_web" => "Buscando en la web…".to_string(),
        "read_url_content" => "Leyendo página web…".to_string(),
        "view_file" => "Analizando captura o archivo…".to_string(),
        "grep_search" | "find_by_name" | "list_dir" => "Explorando archivos…".to_string(),
        "write_to_file" | "replace_file_content" | "multi_replace_file_content" => {
            "Editando archivo…".to_string()
        }
        name if name.starts_with("browser_")
            || matches!(
                name,
                "open_browser_url" | "read_browser_page" | "capture_browser_screenshot"
            ) =>
        {
            "Usando navegador…".to_string()
        }
        other => format!("Usando {}…", other),
    }
}

fn spawn_worker(
    app: AppHandle,
    model: &str,
    effort: Option<&str>,
    auto_approve: bool,
    resume_conv_id: Option<&str>,
) -> Result<ActiveWorker, String> {
    let agy_bin = resolve_agy_executable();
    let mut cmd = Command::new(&agy_bin);
    cmd.arg("--input-format").arg("stream-json");
    cmd.arg("--output-format").arg("stream-json");
    cmd.arg("--disable-slash-commands");
    cmd.arg("--model").arg(model);
    if let Some(eff) = effort.filter(|s| !s.is_empty()) {
        cmd.arg("--effort").arg(eff);
    }
    cmd.arg("--add-dir").arg(std::env::temp_dir());

    if auto_approve {
        cmd.arg("--mode").arg("auto");
        cmd.arg("--dangerously-skip-permissions");
    }

    let clean_resume = resume_conv_id
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string());
    if let Some(ref cid) = clean_resume {
        cmd.arg("--conversation").arg(cid);
    }

    cmd.stdin(Stdio::piped());
    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());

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
        .map_err(|e| format!("No se pudo iniciar Antigravity CLI ({}): {}", agy_bin, e))?;

    let stdin = child.stdin.take().ok_or("No stdin from agy")?;
    let stdout = child.stdout.take().ok_or("No stdout from agy")?;
    let stderr = child.stderr.take();

    // Capture last stderr lines so unexpected exits surface useful diagnostics
    let stderr_lines: Arc<std::sync::Mutex<Vec<String>>> =
        Arc::new(std::sync::Mutex::new(Vec::new()));
    let stderr_writer = Arc::clone(&stderr_lines);
    if let Some(err_pipe) = stderr {
        tauri::async_runtime::spawn(async move {
            let mut err_reader = BufReader::new(err_pipe).lines();
            while let Ok(Some(line)) = err_reader.next_line().await {
                let t = line.trim();
                if !t.is_empty() {
                    if let Ok(mut buf) = stderr_writer.lock() {
                        if buf.len() >= 8 {
                            buf.remove(0);
                        }
                        buf.push(t.to_string());
                    }
                }
            }
        });
    }

    let conversation_id = Arc::new(AsyncMutex::new(clean_resume.clone()));
    let conv_ref = Arc::clone(&conversation_id);
    let turn_pending = Arc::new(AtomicBool::new(false));
    let turn_pending_ref = Arc::clone(&turn_pending);
    let stopped = Arc::new(AtomicBool::new(false));
    let stopped_ref = Arc::clone(&stopped);
    let app_ref = app.clone();

    let reader_task = tauri::async_runtime::spawn(async move {
        let mut reader = BufReader::new(stdout).lines();

        while let Ok(Some(line)) = reader.next_line().await {
            if stopped_ref.load(Ordering::SeqCst) {
                break;
            }
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let Ok(val) = serde_json::from_str::<Value>(trimmed) else {
                continue;
            };

            let event_type = val.get("event").and_then(|v| v.as_str()).unwrap_or("");
            match event_type {
                "init" => {
                    if let Some(cid) = val.get("conversation_id").and_then(|v| v.as_str()) {
                        *conv_ref.lock().await = Some(cid.to_string());
                        if let Ok(mut st) = live_state().lock() {
                            st.conversation_id = Some(cid.to_string());
                        }
                        let _ = app_ref.emit(
                            "agy-event",
                            AgyEventPayload {
                                kind: "init".to_string(),
                                conversation_id: Some(cid.to_string()),
                                text: None,
                                tool: None,
                                error: None,
                            },
                        );
                    }
                }
                "step_update" => {
                    if let Some(su) = val.get("step_update") {
                        let step_type =
                            su.get("step_type").and_then(|v| v.as_str()).unwrap_or("");
                        let state = su.get("state").and_then(|v| v.as_str()).unwrap_or("");
                        let cur_cid = conv_ref.lock().await.clone();

                        if step_type == "user_input" {
                            turn_pending_ref.store(true, Ordering::SeqCst);
                            if let Ok(mut st) = live_state().lock() {
                                st.streaming = true;
                                st.status = Some("Pensando…".to_string());
                                st.tool = None;
                                if let Some(ref c) = cur_cid {
                                    st.conversation_id = Some(c.clone());
                                }
                            }
                            let _ = app_ref.emit(
                                "agy-event",
                                AgyEventPayload {
                                    kind: "status".to_string(),
                                    conversation_id: cur_cid,
                                    text: Some("Pensando…".to_string()),
                                    tool: None,
                                    error: None,
                                },
                            );
                        } else if step_type == "tool" && state == "ACTIVE" {
                            turn_pending_ref.store(true, Ordering::SeqCst);
                            let tool_name = su
                                .get("tool_name")
                                .and_then(|v| v.as_str())
                                .unwrap_or("herramienta");
                            let friendly = friendly_tool_status(tool_name);
                            if let Ok(mut st) = live_state().lock() {
                                st.streaming = true;
                                st.status = Some(friendly.clone());
                                st.tool = Some(tool_name.to_string());
                            }
                            let _ = app_ref.emit(
                                "agy-event",
                                AgyEventPayload {
                                    kind: "status".to_string(),
                                    conversation_id: cur_cid,
                                    text: Some(friendly),
                                    tool: Some(tool_name.to_string()),
                                    error: None,
                                },
                            );
                        } else if step_type == "agent_response" {
                            turn_pending_ref.store(true, Ordering::SeqCst);
                            if let Some(delta) = su.get("text_delta").and_then(|v| v.as_str()) {
                                if !delta.is_empty() {
                                    if let Ok(mut st) = live_state().lock() {
                                        st.streaming = true;
                                        st.status = None;
                                        st.tool = None;
                                        st.partial_text.push_str(delta);
                                    }
                                    let _ = app_ref.emit(
                                        "agy-event",
                                        AgyEventPayload {
                                            kind: "delta".to_string(),
                                            conversation_id: cur_cid,
                                            text: Some(delta.to_string()),
                                            tool: None,
                                            error: None,
                                        },
                                    );
                                }
                            }
                        }
                    }
                }
                "result" => {
                    turn_pending_ref.store(false, Ordering::SeqCst);
                    let res = val.get("result");
                    let status = res
                        .and_then(|r| r.get("status"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("SUCCESS");
                    let cid = res
                        .and_then(|r| r.get("conversation_id"))
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string());
                    if let Some(ref c) = cid {
                        *conv_ref.lock().await = Some(c.clone());
                    }
                    let effective_cid = match cid {
                        Some(c) => Some(c),
                        None => conv_ref.lock().await.clone(),
                    };

                    let partial = live_state()
                        .lock()
                        .map(|st| st.partial_text.clone())
                        .unwrap_or_default();
                    clear_live_state(effective_cid.clone());

                    if status == "ERROR" {
                        let err_msg = res
                            .and_then(|r| r.get("error"))
                            .and_then(|v| v.as_str())
                            .unwrap_or("Error desconocido en Antigravity")
                            .to_string();
                        finalize_shared_chat_on_disk(
                            effective_cid.clone(),
                            "error",
                            err_msg.clone(),
                            false,
                        );
                        let _ = app_ref.emit(
                            "agy-event",
                            AgyEventPayload {
                                kind: "error".to_string(),
                                conversation_id: effective_cid,
                                text: None,
                                tool: None,
                                error: Some(err_msg),
                            },
                        );
                    } else {
                        let full_text = res
                            .and_then(|r| r.get("response"))
                            .and_then(|v| v.as_str())
                            .map(|s| s.to_string())
                            .unwrap_or_default();
                        let effective_text = if !full_text.trim().is_empty() {
                            full_text
                        } else {
                            partial
                        };
                        finalize_shared_chat_on_disk(
                            effective_cid.clone(),
                            "assistant",
                            effective_text.clone(),
                            false,
                        );
                        let _ = app_ref.emit(
                            "agy-event",
                            AgyEventPayload {
                                kind: "done".to_string(),
                                conversation_id: effective_cid,
                                text: if effective_text.trim().is_empty() {
                                    None
                                } else {
                                    Some(effective_text)
                                },
                                tool: None,
                                error: None,
                            },
                        );
                    }
                }
                _ => {}
            }
        }

        if turn_pending_ref.swap(false, Ordering::SeqCst) && !stopped_ref.load(Ordering::SeqCst) {
            let cur_cid = conv_ref.lock().await.clone();
            clear_live_state(cur_cid.clone());
            let stderr_tail = stderr_lines
                .lock()
                .ok()
                .map(|b| b.join(" | "))
                .unwrap_or_default();
            let err_msg = if stderr_tail.is_empty() {
                "La sesión de Antigravity se cerró inesperadamente".to_string()
            } else {
                let tail_short: String = stderr_tail.chars().take(240).collect();
                format!(
                    "La sesión de Antigravity se cerró inesperadamente ({})",
                    tail_short
                )
            };
            finalize_shared_chat_on_disk(cur_cid.clone(), "error", err_msg.clone(), false);
            let _ = app_ref.emit(
                "agy-event",
                AgyEventPayload {
                    kind: "error".to_string(),
                    conversation_id: cur_cid,
                    text: None,
                    tool: None,
                    error: Some(err_msg),
                },
            );
        }
    });

    Ok(ActiveWorker {
        child,
        stdin,
        model: model.to_string(),
        effort: effort.map(|s| s.to_string()),
        auto_approve,
        requested_conv_id: clean_resume,
        conversation_id,
        system_primed: false,
        turn_count: 0,
        turn_pending,
        stopped,
        reader_task,
    })
}

async fn kill_worker(mut worker: ActiveWorker) {
    worker.stopped.store(true, Ordering::SeqCst);
    worker.reader_task.abort();
    let _ = worker.child.kill().await;
    let _ = worker.child.wait().await;
}

async fn worker_matches_request(
    w: &mut ActiveWorker,
    model: &str,
    effort: Option<&str>,
    auto_approve: bool,
    req_conv: Option<&str>,
) -> bool {
    if matches!(w.child.try_wait(), Ok(Some(_)) | Err(_)) {
        return false;
    }
    if w.model != model || w.effort.as_deref() != effort || w.auto_approve != auto_approve {
        return false;
    }
    let clean_req = req_conv.map(|s| s.trim()).filter(|s| !s.is_empty());
    match clean_req {
        None => w.turn_count == 0 && w.requested_conv_id.is_none(),
        Some(target) => {
            if w.requested_conv_id.as_deref() == Some(target) {
                return true;
            }
            let active = w.conversation_id.lock().await;
            active.as_deref() == Some(target)
        }
    }
}

#[cfg(windows)]
mod pc_win {
    use super::PcContextPreview;
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::process::CommandExt;
    use std::path::{Path, PathBuf};
    use windows::core::{Interface, PCWSTR, PWSTR};
    use windows::Win32::Foundation::{CloseHandle, BOOL, HANDLE, HGLOBAL, HWND, LPARAM};
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
    use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
    use windows::Win32::Media::Audio::{
        eConsole, eRender, AudioSessionStateActive, IAudioSessionControl2, IAudioSessionManager2,
        IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED,
    };
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, GetClipboardData, IsClipboardFormatAvailable,
        OpenClipboard, SetClipboardData,
    };
    use windows::Win32::System::Memory::{
        GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
    };
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    use windows::Win32::System::Shutdown::LockWorkStation;
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetClassNameW, GetForegroundWindow, GetWindowLongW, GetWindowTextLengthW,
        GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible, PostMessageW,
        SetForegroundWindow, ShowWindow, GWL_EXSTYLE, SW_RESTORE, SW_SHOWNORMAL, WM_CLOSE,
        WS_EX_TOOLWINDOW,
    };

    const CF_UNICODETEXT_FMT: u32 = 13;
    const DETACHED: u32 = 0x0000_0008 | 0x0000_0200 | 0x0800_0000;

    fn pid_exe_path(pid: u32) -> Option<String> {
        if pid == 0 {
            return None;
        }
        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
            let mut buf = [0u16; 512];
            let mut size = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(
                handle,
                PROCESS_NAME_WIN32,
                PWSTR(buf.as_mut_ptr()),
                &mut size,
            )
            .is_ok();
            let _ = CloseHandle(handle);
            if ok && size > 0 {
                Some(String::from_utf16_lossy(&buf[..size as usize]))
            } else {
                None
            }
        }
    }

    fn is_horizon_exe(path_lower: &str) -> bool {
        path_lower.ends_with("\\zenith.exe") || path_lower.ends_with("\\harbor.exe")
    }

    fn read_window_title_if_valid(hwnd: HWND) -> Option<(String, String)> {
        unsafe {
            if hwnd.0.is_null() || !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
                return None;
            }
            let mut pid: u32 = 0;
            let _ = GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == 0 || pid == std::process::id() {
                return None;
            }
            let exe = pid_exe_path(pid).unwrap_or_default();
            let exe_lower = exe.to_ascii_lowercase();
            if is_horizon_exe(&exe_lower) {
                return None;
            }
            let mut cloaked: u32 = 0;
            if DwmGetWindowAttribute(
                hwnd,
                DWMWA_CLOAKED,
                &mut cloaked as *mut u32 as *mut _,
                std::mem::size_of::<u32>() as u32,
            )
            .is_ok()
                && cloaked != 0
            {
                return None;
            }
            let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
            if (ex_style & WS_EX_TOOLWINDOW.0) != 0 {
                return None;
            }
            let mut class_buf = [0u16; 128];
            let class_len = GetClassNameW(hwnd, &mut class_buf);
            if class_len > 0 {
                let cls = String::from_utf16_lossy(&class_buf[..class_len as usize]);
                if matches!(
                    cls.as_str(),
                    "Progman"
                        | "WorkerW"
                        | "Shell_TrayWnd"
                        | "Shell_SecondaryTrayWnd"
                        | "Windows.UI.Core.CoreWindow"
                ) {
                    return None;
                }
            }
            let len = GetWindowTextLengthW(hwnd);
            if len <= 0 {
                return None;
            }
            let mut buf = vec![0u16; (len + 1) as usize];
            let copied = GetWindowTextW(hwnd, &mut buf);
            if copied <= 0 {
                return None;
            }
            let title = String::from_utf16_lossy(&buf[..copied as usize])
                .trim()
                .to_string();
            if title.is_empty() {
                return None;
            }
            let app_name = Path::new(&exe)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("App")
                .to_string();
            Some((app_name, title))
        }
    }

    pub fn get_active_non_horizon_window() -> Option<String> {
        struct Search {
            found: Option<String>,
        }
        unsafe extern "system" fn enum_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
            unsafe {
                let s = &mut *(lparam.0 as *mut Search);
                if let Some((app, title)) = read_window_title_if_valid(hwnd) {
                    s.found = Some(format!("{} — {}", app, title));
                    return BOOL(0);
                }
                BOOL(1)
            }
        }

        unsafe {
            let fg = GetForegroundWindow();
            if let Some((app, title)) = read_window_title_if_valid(fg) {
                return Some(format!("{} — {}", app, title));
            }
            let mut search = Search { found: None };
            let _ = EnumWindows(Some(enum_cb), LPARAM(&mut search as *mut Search as isize));
            search.found
        }
    }

    pub fn read_clipboard_text(max_chars: usize) -> Option<String> {
        unsafe {
            if IsClipboardFormatAvailable(CF_UNICODETEXT_FMT).is_err() {
                return None;
            }
            if OpenClipboard(HWND::default()).is_err() {
                return None;
            }
            let result = (|| -> Option<String> {
                let handle = GetClipboardData(CF_UNICODETEXT_FMT).ok()?;
                let hmem = HGLOBAL(handle.0);
                let byte_len = GlobalSize(hmem);
                let ptr = GlobalLock(hmem) as *const u16;
                if ptr.is_null() {
                    return None;
                }
                let max_u16 = (byte_len / 2).min(16_384);
                let slice = std::slice::from_raw_parts(ptr, max_u16);
                let nul_pos = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
                let text = String::from_utf16_lossy(&slice[..nul_pos]);
                let _ = GlobalUnlock(hmem);
                let trimmed = text.trim();
                if trimmed.is_empty() {
                    return None;
                }
                if trimmed.chars().count() > max_chars {
                    let cut: String = trimmed.chars().take(max_chars).collect();
                    Some(format!("{}… [truncado]", cut))
                } else {
                    Some(trimmed.to_string())
                }
            })();
            let _ = CloseClipboard();
            result
        }
    }

    pub fn write_clipboard_text(text: &str) -> Result<(), String> {
        let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        let bytes = wide.len() * 2;
        unsafe {
            OpenClipboard(HWND::default()).map_err(|e| e.to_string())?;
            let res = (|| -> Result<(), String> {
                EmptyClipboard().map_err(|e| e.to_string())?;
                let hmem = GlobalAlloc(GMEM_MOVEABLE, bytes).map_err(|e| e.to_string())?;
                let dst = GlobalLock(hmem) as *mut u16;
                if dst.is_null() {
                    let _ = GlobalUnlock(hmem);
                    return Err("GlobalLock falló al copiar al portapapeles".to_string());
                }
                std::ptr::copy_nonoverlapping(wide.as_ptr(), dst, wide.len());
                let _ = GlobalUnlock(hmem);
                SetClipboardData(CF_UNICODETEXT_FMT, HANDLE(hmem.0)).map_err(|e| e.to_string())?;
                Ok(())
            })();
            let _ = CloseClipboard();
            res
        }
    }

    pub fn read_ram_and_battery() -> (String, Option<String>) {
        let mut mem = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        let ram = unsafe {
            if GlobalMemoryStatusEx(&mut mem).is_ok() {
                let total = mem.ullTotalPhys as f64 / (1024.0 * 1024.0 * 1024.0);
                let avail = mem.ullAvailPhys as f64 / (1024.0 * 1024.0 * 1024.0);
                let used = (total - avail).max(0.0);
                format!(
                    "{:.1}/{:.1} GB ({}%)",
                    used,
                    total,
                    mem.dwMemoryLoad.min(100)
                )
            } else {
                "N/D".to_string()
            }
        };

        let mut sps = SYSTEM_POWER_STATUS::default();
        let battery = unsafe {
            if GetSystemPowerStatus(&mut sps).is_ok()
                && (sps.BatteryFlag & 128) == 0
                && sps.BatteryLifePercent != 255
            {
                Some(format!(
                    "{}%{}",
                    sps.BatteryLifePercent.min(100),
                    if sps.ACLineStatus == 1 { " cargando" } else { "" }
                ))
            } else {
                None
            }
        };

        (ram, battery)
    }

    pub fn read_master_volume_summary() -> Option<String> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
            let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
            let ep = device.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None).ok()?;
            let vol = (ep.GetMasterVolumeLevelScalar().ok()? * 100.0).round() as u32;
            let muted = ep.GetMute().map(|b| b.as_bool()).unwrap_or(false);
            Some(if muted {
                format!("{}% (silenciado)", vol)
            } else {
                format!("{}%", vol)
            })
        }
    }

    pub fn collect_preview(dnd_enabled: bool) -> PcContextPreview {
        let active_window = get_active_non_horizon_window();
        let (ram_summary, battery_summary) = read_ram_and_battery();
        let clipboard_chars = read_clipboard_text(8000).map(|s| s.chars().count()).unwrap_or(0);
        PcContextPreview {
            active_window,
            ram_summary,
            battery_summary,
            clipboard_chars,
            dnd_enabled,
        }
    }

    pub fn set_master_volume(level: u32) -> Result<String, String> {
        let clamped = level.min(100);
        let scalar = clamped as f32 / 100.0;
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
                    .map_err(|e| e.to_string())?;
            let device = enumerator
                .GetDefaultAudioEndpoint(eRender, eConsole)
                .map_err(|e| e.to_string())?;
            let ep = device
                .Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None)
                .map_err(|e| e.to_string())?;
            ep.SetMasterVolumeLevelScalar(scalar, std::ptr::null())
                .map_err(|e| e.to_string())?;
            if clamped > 0 {
                let _ = ep.SetMute(false, std::ptr::null());
            }
        }
        Ok(format!("Volumen maestro al {}%", clamped))
    }

    pub fn toggle_master_mute() -> Result<String, String> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
                    .map_err(|e| e.to_string())?;
            let device = enumerator
                .GetDefaultAudioEndpoint(eRender, eConsole)
                .map_err(|e| e.to_string())?;
            let ep = device
                .Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None)
                .map_err(|e| e.to_string())?;
            let curr = ep.GetMute().map(|b| b.as_bool()).unwrap_or(false);
            let next = !curr;
            ep.SetMute(next, std::ptr::null())
                .map_err(|e| e.to_string())?;
            Ok(if next {
                "Audio silenciado".to_string()
            } else {
                "Audio reactivado".to_string()
            })
        }
    }

    pub fn update_app_audio(
        app_query: &str,
        level: Option<u32>,
        toggle_mute: bool,
    ) -> Result<String, String> {
        let needle = app_query.trim().to_ascii_lowercase();
        if needle.is_empty() {
            return Err("Falta el nombre de la app".to_string());
        }
        let mut updated = 0usize;
        let mut last_state_muted = false;
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
                    .map_err(|e| e.to_string())?;
            let device = enumerator
                .GetDefaultAudioEndpoint(eRender, eConsole)
                .map_err(|e| e.to_string())?;
            let mgr = device
                .Activate::<IAudioSessionManager2>(CLSCTX_ALL, None)
                .map_err(|e| e.to_string())?;
            let se = mgr.GetSessionEnumerator().map_err(|e| e.to_string())?;
            let count = se.GetCount().map_err(|e| e.to_string())?;
            for idx in 0..count {
                let Ok(ctrl) = se.GetSession(idx) else {
                    continue;
                };
                if ctrl.GetState().ok() != Some(AudioSessionStateActive) {
                    continue;
                }
                let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() else {
                    continue;
                };
                let pid = ctrl2.GetProcessId().unwrap_or(0);
                let Some(exe) = pid_exe_path(pid) else {
                    continue;
                };
                let stem = Path::new(&exe)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if !stem.contains(&needle) && !exe.to_ascii_lowercase().contains(&needle) {
                    continue;
                }
                if let Ok(simple) = ctrl.cast::<ISimpleAudioVolume>() {
                    if let Some(v) = level {
                        let clamped = v.min(100);
                        let _ = simple.SetMasterVolume(clamped as f32 / 100.0, std::ptr::null());
                        if clamped > 0 {
                            let _ = simple.SetMute(false, std::ptr::null());
                        }
                        updated += 1;
                    } else if toggle_mute {
                        let cur = simple.GetMute().map(|b| b.as_bool()).unwrap_or(false);
                        last_state_muted = !cur;
                        let _ = simple.SetMute(last_state_muted, std::ptr::null());
                        updated += 1;
                    }
                }
            }
        }
        if updated == 0 {
            return Err(format!("No hay audio activo para «{}»", app_query));
        }
        if let Some(v) = level {
            Ok(format!("Volumen de {} al {}%", app_query, v.min(100)))
        } else {
            Ok(if last_state_muted {
                format!("{} silenciado", app_query)
            } else {
                format!("{} reactivado", app_query)
            })
        }
    }

    fn find_lnk_recursive(dir: &Path, needle: &str, depth: usize) -> Option<PathBuf> {
        if depth > 4 {
            return None;
        }
        let entries = std::fs::read_dir(dir).ok()?;
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                if let Some(hit) = find_lnk_recursive(&p, needle, depth + 1) {
                    return Some(hit);
                }
            } else if let Some(ext) = p.extension() {
                if ext.eq_ignore_ascii_case("lnk") || ext.eq_ignore_ascii_case("url") {
                    let stem = p
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    if stem.contains(needle) && !stem.contains("uninstall") && !stem.contains("desinstalar")
                    {
                        return Some(p);
                    }
                }
            }
        }
        None
    }

    fn shell_open_target(target: &str) -> Result<(), String> {
        let op: Vec<u16> = std::ffi::OsStr::new("open")
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let tgt: Vec<u16> = std::ffi::OsStr::new(target)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        if crate::mem_opt::explorer_shell_execute("open", target, None, None) {
            return Ok(());
        }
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
                return Err(format!("No se pudo abrir «{}»", target));
            }
        }
        Ok(())
    }

    fn validate_launch_target(target: &str) -> Result<(), String> {
        let trimmed = target.trim();
        if trimmed.is_empty() {
            return Err("Objetivo vacío".to_string());
        }
        if trimmed.chars().any(|c| c == '\0' || c == '\r' || c == '\n') {
            return Err("El objetivo contiene caracteres no permitidos".to_string());
        }
        if trimmed.starts_with(r"\\") || trimmed.starts_with("//") {
            return Err("Rutas de red (UNC) bloqueadas por seguridad".to_string());
        }

        let lower = trimmed.to_ascii_lowercase();
        // Detect URI schemes (<scheme>: where scheme len >= 2 and starts with ASCII letter,
        // avoiding Windows drive letters like C:\...)
        if let Some(colon) = lower.find(':') {
            let prefix = &lower[..colon];
            let looks_like_scheme = prefix.len() >= 2
                && prefix.as_bytes()[0].is_ascii_alphabetic()
                && prefix
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'-' || b == b'.');
            if looks_like_scheme {
                let allowed = lower.starts_with("https://")
                    || lower.starts_with("http://")
                    || lower.starts_with("ms-settings:")
                    || lower.starts_with("spotify:")
                    || lower.starts_with("discord:");
                if !allowed {
                    return Err(format!("Esquema URI no permitido por seguridad: {}:", prefix));
                }
                return Ok(());
            }
        }

        const BLOCKED_EXTS: &[&str] = &[
            "bat", "cmd", "ps1", "psm1", "vbs", "vbe", "js", "jse", "wsf", "wsh", "hta", "scr",
            "pif", "reg", "msi", "msp", "com",
        ];
        if let Some(ext) = Path::new(trimmed).extension().and_then(|e| e.to_str()) {
            let ext_lower = ext.to_ascii_lowercase();
            if BLOCKED_EXTS.contains(&ext_lower.as_str()) {
                return Err(format!(
                    "Extensión .{} bloqueada al abrir desde el asistente",
                    ext_lower
                ));
            }
        }

        Ok(())
    }

    pub fn launch_or_focus_target(target: &str) -> Result<String, String> {
        let trimmed = target.trim();
        validate_launch_target(trimmed)?;
        let lower = trimmed.to_ascii_lowercase();

        if lower.starts_with("http://")
            || lower.starts_with("https://")
            || lower.starts_with("ms-settings:")
            || lower.starts_with("spotify:")
            || lower.starts_with("discord:")
            || Path::new(trimmed).exists()
        {
            shell_open_target(trimmed)?;
            return Ok(format!("Abriendo {}", trimmed));
        }

        // First try focusing an already open matching window
        struct FocusSearch {
            needle: String,
            focused_title: Option<String>,
        }
        unsafe extern "system" fn focus_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
            unsafe {
                let s = &mut *(lparam.0 as *mut FocusSearch);
                if let Some((app, title)) = read_window_title_if_valid(hwnd) {
                    if app.to_ascii_lowercase().contains(&s.needle)
                        || title.to_ascii_lowercase().contains(&s.needle)
                    {
                        if IsIconic(hwnd).as_bool() {
                            let _ = ShowWindow(hwnd, SW_RESTORE);
                        }
                        let _ = SetForegroundWindow(hwnd);
                        s.focused_title = Some(app);
                        return BOOL(0);
                    }
                }
                BOOL(1)
            }
        }
        let mut fsearch = FocusSearch {
            needle: lower.clone(),
            focused_title: None,
        };
        unsafe {
            let _ = EnumWindows(
                Some(focus_cb),
                LPARAM(&mut fsearch as *mut FocusSearch as isize),
            );
        }
        if let Some(app) = fsearch.focused_title {
            return Ok(format!("Enfocado {}", app));
        }

        // Common quick aliases
        let alias = match lower.as_str() {
            "calculadora" | "calc" => Some("calc.exe"),
            "bloc de notas" | "notepad" => Some("notepad.exe"),
            "terminal" | "wt" => Some("wt.exe"),
            "explorador" | "explorer" => Some("explorer.exe"),
            "cmd" => Some("cmd.exe"),
            "powershell" => Some("powershell.exe"),
            "ajustes" | "configuracion" | "configuración" | "settings" => Some("ms-settings:"),
            "spotify" => Some("spotify:"),
            "discord" => Some("discord:"),
            _ => None,
        };
        if let Some(cmd) = alias {
            if shell_open_target(cmd).is_ok() {
                return Ok(format!("Abriendo {}", trimmed));
            }
        }

        // Search Start Menu shortcuts
        let mut dirs = Vec::new();
        if let Ok(pd) = std::env::var("ProgramData") {
            dirs.push(PathBuf::from(pd).join(r"Microsoft\Windows\Start Menu\Programs"));
        }
        if let Ok(ad) = std::env::var("APPDATA") {
            dirs.push(PathBuf::from(ad).join(r"Microsoft\Windows\Start Menu\Programs"));
        }
        for dir in dirs {
            if let Some(lnk) = find_lnk_recursive(&dir, &lower, 0) {
                shell_open_target(&lnk.to_string_lossy())?;
                return Ok(format!("Abriendo {}", trimmed));
            }
        }

        shell_open_target(trimmed)?;
        Ok(format!("Abriendo {}", trimmed))
    }

    pub fn close_matching_app(app_query: &str) -> Result<String, String> {
        let needle = app_query.trim().to_ascii_lowercase();
        if needle.is_empty() {
            return Err("Falta el nombre de la aplicación".to_string());
        }

        struct CloseSearch {
            needle: String,
            closed: usize,
        }
        unsafe extern "system" fn close_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
            unsafe {
                let s = &mut *(lparam.0 as *mut CloseSearch);
                if let Some((app, title)) = read_window_title_if_valid(hwnd) {
                    if app.to_ascii_lowercase().contains(&s.needle)
                        || title.to_ascii_lowercase().contains(&s.needle)
                    {
                        let _ = PostMessageW(hwnd, WM_CLOSE, windows::Win32::Foundation::WPARAM(0), LPARAM(0));
                        s.closed += 1;
                    }
                }
                BOOL(1)
            }
        }

        let mut search = CloseSearch {
            needle,
            closed: 0,
        };
        unsafe {
            let _ = EnumWindows(
                Some(close_cb),
                LPARAM(&mut search as *mut CloseSearch as isize),
            );
        }
        if search.closed == 0 {
            Err(format!("No se encontró ninguna ventana abierta de «{}»", app_query))
        } else {
            Ok(format!("Cerrando {} ({} ventana/s)", app_query, search.closed))
        }
    }

    #[allow(dead_code)]
    pub fn set_windows_dnd(enabled: bool) -> bool {
        use core::ffi::c_void;
        use windows::core::{GUID, HRESULT, IUnknown};
        #[repr(C)]
        struct QuietHoursSettingsVtbl {
            query_interface:
                unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
            add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
            release: unsafe extern "system" fn(*mut c_void) -> u32,
            get_user_selected_profile:
                unsafe extern "system" fn(*mut c_void, *mut *mut u16) -> HRESULT,
            put_user_selected_profile: unsafe extern "system" fn(*mut c_void, PCWSTR) -> HRESULT,
        }
        const CLSID_QUIET_HOURS_SETTINGS: GUID = GUID::from_values(
            0xF533_21FA,
            0x34F8,
            0x4B7F,
            [0xB9, 0xA3, 0x36, 0x18, 0x77, 0xCB, 0x94, 0xCF],
        );
        const IID_IQUIET_HOURS_SETTINGS: GUID = GUID::from_values(
            0x6BFF_4732,
            0x81EC,
            0x4FFB,
            [0xAE, 0x67, 0xB6, 0xC1, 0xBC, 0x29, 0x63, 0x1F],
        );
        let profile: Vec<u16> = if enabled {
            "Microsoft.QuietHoursProfile.PriorityOnly\0"
        } else {
            "Microsoft.QuietHoursProfile.Unrestricted\0"
        }
        .encode_utf16()
        .collect();
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let Ok(unknown): windows::core::Result<IUnknown> =
                CoCreateInstance(&CLSID_QUIET_HOURS_SETTINGS, None, CLSCTX_ALL)
            else {
                return false;
            };
            let mut obj: *mut c_void = core::ptr::null_mut();
            if unknown.query(&IID_IQUIET_HOURS_SETTINGS, &mut obj).is_err() || obj.is_null() {
                return false;
            }
            let vtbl = *(obj as *const *const QuietHoursSettingsVtbl);
            let put_hr = ((*vtbl).put_user_selected_profile)(obj, PCWSTR(profile.as_ptr()));
            let _ = ((*vtbl).release)(obj);
            put_hr.is_ok()
        }
    }

    pub fn run_sys_action(action: &str) -> Result<String, String> {
        use std::process::Command;
        match action {
            "lock" => {
                unsafe {
                    LockWorkStation().map_err(|e| e.to_string())?;
                }
                Ok("Equipo bloqueado".to_string())
            }
            "sleep" => {
                let _ = Command::new("rundll32.exe")
                    .args(["powrprof.dll,SetSuspendState", "0,1,0"])
                    .creation_flags(DETACHED)
                    .spawn();
                Ok("Suspendiendo equipo…".to_string())
            }
            "restart" => {
                let _ = Command::new("shutdown")
                    .args(["/r", "/t", "0"])
                    .creation_flags(DETACHED)
                    .spawn();
                Ok("Reiniciando equipo…".to_string())
            }
            "shutdown" => {
                let _ = Command::new("shutdown")
                    .args(["/s", "/t", "0"])
                    .creation_flags(DETACHED)
                    .spawn();
                Ok("Apagando equipo…".to_string())
            }
            "explorer" => {
                let _ = Command::new("explorer.exe")
                    .creation_flags(DETACHED)
                    .spawn();
                Ok("Explorador abierto".to_string())
            }
            "settings" => {
                shell_open_target("ms-settings:")?;
                Ok("Configuración abierta".to_string())
            }
            "taskmgr" => {
                let _ = Command::new("explorer.exe")
                    .arg(r"C:\Windows\System32\Taskmgr.exe")
                    .creation_flags(DETACHED)
                    .spawn();
                Ok("Administrador de tareas abierto".to_string())
            }
            "recycle_bin" => {
                let _ = Command::new("explorer.exe")
                    .arg("shell:RecycleBinFolder")
                    .creation_flags(DETACHED)
                    .spawn();
                Ok("Papelera abierta".to_string())
            }
            other => Err(format!("Acción de sistema desconocida: {}", other)),
        }
    }
}

#[cfg(windows)]
fn build_pc_context_block(include_clipboard: bool, extra_context: Option<&str>) -> String {
    let dnd = crate::notifications::get_do_not_disturb();
    let active_win = pc_win::get_active_non_horizon_window();
    let (ram, battery) = pc_win::read_ram_and_battery();
    let vol = pc_win::read_master_volume_summary();

    let mut lines = vec![format!("[CONTEXTO PC]")];
    if let Some(w) = active_win {
        lines.push(format!("- Ventana activa: {}", w));
    }
    lines.push(format!("- RAM: {}", ram));
    if let Some(b) = battery {
        lines.push(format!("- Batería: {}", b));
    }
    if let Some(v) = vol {
        lines.push(format!("- Volumen maestro: {}", v));
    }
    lines.push(format!(
        "- No molestar: {}",
        if dnd { "activado" } else { "desactivado" }
    ));
    if let Some(extra) = extra_context {
        let trimmed = extra.trim();
        if !trimmed.is_empty() {
            lines.push(trimmed.to_string());
        }
    }
    if include_clipboard {
        if let Some(clip) = pc_win::read_clipboard_text(1800) {
            lines.push(format!("- Portapapeles:\n\"\"\"\n{}\n\"\"\"", clip));
        } else {
            lines.push("- Portapapeles: (vacío o sin texto)".to_string());
        }
    }
    lines.join("\n")
}

#[cfg(not(windows))]
fn build_pc_context_block(_include_clipboard: bool, extra_context: Option<&str>) -> String {
    extra_context.unwrap_or("").to_string()
}

#[tauri::command]
pub async fn list_agy_models() -> Result<Vec<AgyModel>, String> {
    let agy_bin = resolve_agy_executable();
    let mut cmd = Command::new(&agy_bin);
    cmd.arg("models");
    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());
    cmd.stdin(Stdio::null());

    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let output = cmd
        .output()
        .await
        .map_err(|e| format!("No se pudo ejecutar agy models: {}", e))?;

    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut models = Vec::new();

    for line in stdout.lines() {
        let trimmed = line.trim();
        if let Some((id, label)) = trimmed.split_once('\t') {
            let id = id.trim();
            let label = label.trim();
            if !id.is_empty() && !label.is_empty() {
                models.push(AgyModel {
                    id: id.to_string(),
                    label: label.to_string(),
                });
            }
        }
    }

    Ok(models)
}

#[tauri::command]
pub fn load_shared_agy_chat() -> SharedAgyChat {
    let _guard = SHARED_CHAT_LOCK.lock();
    let Some(path) = shared_chat_path() else {
        return SharedAgyChat::default();
    };
    let Ok(bytes) = fs::read(path) else {
        return SharedAgyChat::default();
    };
    serde_json::from_slice::<SharedAgyChat>(&bytes).unwrap_or_default()
}

#[tauri::command]
pub fn save_shared_agy_chat(mut chat: SharedAgyChat) -> Result<u64, String> {
    let _guard = SHARED_CHAT_LOCK.lock();
    let path = shared_chat_path().ok_or_else(|| "No APPDATA directory found".to_string())?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    if chat.messages.len() > 60 {
        let drop_n = chat.messages.len() - 60;
        chat.messages.drain(0..drop_n);
    }
    if chat.version == 0 {
        chat.version = now_epoch_ms();
    }
    let version = chat.version;
    let json = serde_json::to_vec_pretty(&chat).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, &json).map_err(|e| e.to_string())?;
    if fs::rename(&tmp, &path).is_err() {
        fs::write(&path, &json).map_err(|e| e.to_string())?;
        let _ = fs::remove_file(&tmp);
    }
    Ok(version)
}

#[tauri::command]
pub fn poll_external_timer_cmd() -> Option<Value> {
    let _guard = TIMER_CMD_LOCK.lock();
    let path = external_timer_cmd_path()?;
    let bytes = fs::read(&path).ok()?;
    let _ = fs::remove_file(&path);
    serde_json::from_slice::<Value>(&bytes).ok()
}

#[tauri::command]
pub fn get_agy_live_state() -> AgyLiveState {
    live_state()
        .lock()
        .map(|st| st.clone())
        .unwrap_or_default()
}

#[tauri::command]
pub async fn get_pc_context_preview() -> PcContextPreview {
    #[cfg(windows)]
    {
        let dnd = crate::notifications::get_do_not_disturb();
        tokio::task::spawn_blocking(move || pc_win::collect_preview(dnd))
            .await
            .unwrap_or_default()
    }
    #[cfg(not(windows))]
    {
        PcContextPreview::default()
    }
}

#[tauri::command]
pub async fn warm_agy_worker(
    app: AppHandle,
    conversation_id: Option<String>,
    model: Option<String>,
    mode: Option<String>,
    auto_approve: Option<bool>,
) -> Result<(), String> {
    let _ = (app, conversation_id, model, mode, auto_approve);
    Ok(())
}

pub async fn reap_idle_agy_worker() {
    let mut guard = worker_slot().lock().await;
    let is_idle = match guard.as_ref() {
        Some(w) => !w.turn_pending.load(Ordering::SeqCst),
        None => false,
    };
    if is_idle {
        if let Some(old) = guard.take() {
            kill_worker(old).await;
        }
    }
}

#[tauri::command]
pub async fn stop_agy_message(app: AppHandle) -> Result<(), String> {
    let mut guard = worker_slot().lock().await;
    let cur_cid = if let Some(old) = guard.take() {
        old.turn_pending.store(false, Ordering::SeqCst);
        let cid = old.conversation_id.lock().await.clone();
        kill_worker(old).await;
        cid
    } else {
        None
    };

    clear_live_state(cur_cid.clone());
    finalize_shared_chat_on_disk(cur_cid.clone(), "assistant", "_Detenido._".to_string(), true);

    let _ = app.emit(
        "agy-event",
        AgyEventPayload {
            kind: "stopped".to_string(),
            conversation_id: cur_cid,
            text: None,
            tool: None,
            error: None,
        },
    );
    Ok(())
}

#[tauri::command]
pub async fn reset_agy_worker(
    app: AppHandle,
    model: Option<String>,
    mode: Option<String>,
    auto_approve: Option<bool>,
) -> Result<(), String> {
    let _ = (app, model, mode, auto_approve);
    clear_live_state(None);
    if let Ok(mut st) = live_state().lock() {
        st.conversation_id = None;
    }
    let mut guard = worker_slot().lock().await;
    if let Some(old) = guard.take() {
        old.turn_pending.store(false, Ordering::SeqCst);
        kill_worker(old).await;
    }
    Ok(())
}

#[tauri::command]
pub async fn send_agy_message(
    app: AppHandle,
    prompt: String,
    conversation_id: Option<String>,
    model: Option<String>,
    mode: Option<String>,
    attachment_path: Option<String>,
    include_context: Option<bool>,
    include_clipboard: Option<bool>,
    auto_approve: Option<bool>,
    extra_context: Option<String>,
) -> Result<(), String> {
    let trimmed = prompt.trim().to_string();
    let attachment = attachment_path.filter(|s| !s.trim().is_empty());
    if trimmed.is_empty() && attachment.is_none() {
        return Err("El mensaje está vacío".to_string());
    }

    let use_ctx = include_context.unwrap_or(true);
    let use_clip = include_clipboard.unwrap_or(false);
    let eff_auto = auto_approve.unwrap_or(true);
    let (eff_model, eff_effort) = resolve_model_and_effort(model, mode);
    let clean_conv = conversation_id
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let ctx_block = if use_ctx || use_clip {
        let extra = extra_context.clone();
        tokio::task::spawn_blocking(move || build_pc_context_block(use_clip, extra.as_deref()))
            .await
            .unwrap_or_default()
    } else {
        String::new()
    };

    let mut guard = worker_slot().lock().await;
    let needs_spawn = match guard.as_mut() {
        Some(w) => {
            !worker_matches_request(
                w,
                &eff_model,
                eff_effort.as_deref(),
                eff_auto,
                clean_conv.as_deref(),
            )
            .await
        }
        None => true,
    };

    if needs_spawn {
        if let Some(old) = guard.take() {
            kill_worker(old).await;
        }
        let fresh = spawn_worker(
            app.clone(),
            &eff_model,
            eff_effort.as_deref(),
            eff_auto,
            clean_conv.as_deref(),
        )?;
        *guard = Some(fresh);
    }

    let build_payload = |primed: bool| -> String {
        let mut sections: Vec<String> = Vec::new();
        if !primed {
            sections.push(HORIZON_SYSTEM_PROMPT.to_string());
        }
        if !ctx_block.is_empty() {
            sections.push(ctx_block.clone());
        }
        let user_body = if let Some(ref img_path) = attachment {
            let user_q = if trimmed.is_empty() {
                "Describe qué ves en esta captura y ayúdame con ello."
            } else {
                trimmed.as_str()
            };
            format!(
                "El usuario ha adjuntado una captura de pantalla en: {}\nUsa view_file para verla y responde:\n\n{}",
                img_path, user_q
            )
        } else {
            trimmed.clone()
        };
        sections.push(format!("[USUARIO]\n{}", user_body));
        let full = sections.join("\n\n");
        let json = serde_json::json!({
            "event": "user",
            "message": { "content": full }
        });
        format!("{}\n", json)
    };

    if let Ok(mut st) = live_state().lock() {
        st.streaming = true;
        st.status = Some("Conectando…".to_string());
        st.tool = None;
        st.partial_text.clear();
        st.started_at_ms = Some(now_epoch_ms());
        if let Some(ref cid) = clean_conv {
            st.conversation_id = Some(cid.clone());
        }
    }

    let write_res = {
        let w = guard.as_mut().ok_or("Worker no disponible")?;
        w.turn_pending.store(true, Ordering::SeqCst);
        let line = build_payload(w.system_primed);
        match w.stdin.write_all(line.as_bytes()).await {
            Ok(()) => w.stdin.flush().await,
            Err(e) => Err(e),
        }
    };

    if write_res.is_err() {
        // Worker died mid-idle; respawn once cleanly and retry
        if let Some(old) = guard.take() {
            old.turn_pending.store(false, Ordering::SeqCst);
            kill_worker(old).await;
        }
        let mut fresh = match spawn_worker(
            app,
            &eff_model,
            eff_effort.as_deref(),
            eff_auto,
            clean_conv.as_deref(),
        ) {
            Ok(w) => w,
            Err(e) => {
                clear_live_state(None);
                return Err(e);
            }
        };
        fresh.turn_pending.store(true, Ordering::SeqCst);
        let line = build_payload(false);
        if let Err(e) = fresh.stdin.write_all(line.as_bytes()).await {
            fresh.turn_pending.store(false, Ordering::SeqCst);
            clear_live_state(None);
            return Err(format!("No se pudo escribir al worker agy: {}", e));
        }
        if let Err(e) = fresh.stdin.flush().await {
            fresh.turn_pending.store(false, Ordering::SeqCst);
            clear_live_state(None);
            return Err(format!("Error enviando turno a agy: {}", e));
        }
        fresh.system_primed = true;
        fresh.turn_count += 1;
        *guard = Some(fresh);
    } else if let Some(w) = guard.as_mut() {
        w.system_primed = true;
        w.turn_count += 1;
    }

    Ok(())
}

#[tauri::command]
pub async fn execute_horizon_action(
    app: AppHandle,
    action: Value,
) -> Result<HorizonActionResult, String> {
    let action_type = action
        .get("type")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    match action_type.as_str() {
        "media" => {
            let cmd = action
                .get("command")
                .and_then(|v| v.as_str())
                .unwrap_or("play_pause")
                .to_string();
            let label = match cmd.as_str() {
                "next" => "Siguiente canción",
                "prev" => "Canción anterior",
                _ => "Reproducir / Pausar música",
            };
            crate::media::media_control(cmd).await?;
            Ok(HorizonActionResult {
                ok: true,
                summary: label.to_string(),
            })
        }
        "set_dnd" => {
            let enabled = action
                .get("enabled")
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            let effective = crate::notifications::set_do_not_disturb(app, enabled)?;
            Ok(HorizonActionResult {
                ok: true,
                summary: if effective {
                    "No molestar de Horizon activado".to_string()
                } else {
                    "No molestar de Horizon desactivado".to_string()
                },
            })
        }
        "timer_start" => {
            let secs = action.get("seconds").and_then(|v| v.as_u64()).unwrap_or(300);
            let mins = secs / 60;
            let rem = secs % 60;
            Ok(HorizonActionResult {
                ok: true,
                summary: if rem == 0 && mins > 0 {
                    format!("Temporizador {} min iniciado", mins)
                } else {
                    format!("Temporizador {}s iniciado", secs)
                },
            })
        }
        "timer_pause" => Ok(HorizonActionResult {
            ok: true,
            summary: "Temporizador pausado".to_string(),
        }),
        "timer_stop" => Ok(HorizonActionResult {
            ok: true,
            summary: "Temporizador detenido".to_string(),
        }),
        #[cfg(windows)]
        other => {
            let other = other.to_string();
            let action_clone = action.clone();
            tokio::task::spawn_blocking(move || -> Result<HorizonActionResult, String> {
                let summary = match other.as_str() {
                    "set_volume" => {
                        let lvl = action_clone
                            .get("level")
                            .and_then(|v| v.as_u64())
                            .unwrap_or(50) as u32;
                        pc_win::set_master_volume(lvl)?
                    }
                    "toggle_mute" => pc_win::toggle_master_mute()?,
                    "set_app_volume" => {
                        let target = action_clone
                            .get("app")
                            .and_then(|v| v.as_str())
                            .unwrap_or("");
                        let lvl = action_clone
                            .get("level")
                            .and_then(|v| v.as_u64())
                            .unwrap_or(50) as u32;
                        pc_win::update_app_audio(target, Some(lvl), false)?
                    }
                    "mute_app" => {
                        let target = action_clone
                            .get("app")
                            .and_then(|v| v.as_str())
                            .unwrap_or("");
                        pc_win::update_app_audio(target, None, true)?
                    }
                    "launch_app" => {
                        let target = action_clone
                            .get("target")
                            .and_then(|v| v.as_str())
                            .unwrap_or("");
                        pc_win::launch_or_focus_target(target)?
                    }
                    "close_app" => {
                        let target = action_clone
                            .get("app")
                            .and_then(|v| v.as_str())
                            .unwrap_or("");
                        pc_win::close_matching_app(target)?
                    }
                    "copy_text" => {
                        let text = action_clone
                            .get("text")
                            .and_then(|v| v.as_str())
                            .unwrap_or("");
                        pc_win::write_clipboard_text(text)?;
                        "Texto copiado al portapapeles".to_string()
                    }
                    "system" => {
                        let sys_act = action_clone
                            .get("action")
                            .and_then(|v| v.as_str())
                            .unwrap_or("");
                        pc_win::run_sys_action(sys_act)?
                    }
                    _ => return Err(format!("Acción no soportada: {}", other)),
                };
                Ok(HorizonActionResult { ok: true, summary })
            })
            .await
            .map_err(|e| e.to_string())?
        }
        #[cfg(not(windows))]
        other => Err(format!("Acción no soportada en este SO: {}", other)),
    }
}
