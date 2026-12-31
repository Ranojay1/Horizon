use horizon_core::accent::WindowsAccent;
use horizon_core::antigravity::AgyAction;
use horizon_core::audio::{AudioState, PowerStatus};
use horizon_core::bluetooth::BluetoothDevice;
use horizon_core::calendar::CalendarEvent;
use horizon_core::call::CallState;
use horizon_core::discord_rpc::DiscordVoiceState;
use horizon_core::launcher::{LauncherApp, PinnedApp};
use horizon_core::media::{MediaState, ParsedLyrics};
use horizon_core::notifications::{IncomingCallEvent, WindowsNotification};
use horizon_core::phone_link::{PhoneAppItem, PhoneLinkState};
use horizon_core::shelf::ShelfItem;
use horizon_core::storage::HorizonConfig;
use horizon_core::system_stats::{SystemStats, WeatherData};
use horizon_core::timers::TimerState;
use horizon_core::windows_mgr::{HideMode, WindowItem};
use std::sync::Arc;
use std::time::Instant;

#[derive(Debug, Clone)]
pub struct LiveBanner {
    pub notif: WindowsNotification,
    pub expires_at: Instant,
}

#[derive(Debug, Clone)]
pub struct ChatMessage {
    pub role: String, // "user" | "assistant" | "error"
    pub text: String,
    pub actions: Vec<AgyAction>,
}

#[derive(Debug, Clone, Default)]
pub struct AgyUiState {
    pub messages: Vec<ChatMessage>,
    pub streaming: bool,
    pub status: Option<String>,
    pub partial_text: String,
    pub quick_reply: String,
    pub quick_streaming: bool,
}

#[derive(Debug, Clone, Default)]
pub struct AppSnapshot {
    pub config: HorizonConfig,
    pub accent: WindowsAccent,
    pub windows: Arc<Vec<WindowItem>>,
    pub pinned: Arc<Vec<PinnedApp>>,
    pub installed_apps: Arc<Vec<LauncherApp>>,
    pub audio: Arc<AudioState>,
    pub power: PowerStatus,
    pub media: Arc<MediaState>,
    pub lyrics: Arc<ParsedLyrics>,
    pub stats: SystemStats,
    pub weather: Option<Arc<WeatherData>>,
    pub bluetooth: Arc<Vec<BluetoothDevice>>,
    pub calendar_events: Arc<Vec<CalendarEvent>>,
    pub timer: TimerState,
    pub notifications: Arc<Vec<WindowsNotification>>,
    pub unread_notifs: u32,
    pub live_banner: Option<LiveBanner>,
    pub incoming_call: Option<IncomingCallEvent>,
    pub call_state: CallState,
    pub discord_voice: Arc<DiscordVoiceState>,
    pub discord_status: Option<String>,
    pub shelf_items: Arc<Vec<ShelfItem>>,
    pub phone_state: PhoneLinkState,
    pub phone_apps: Arc<Vec<PhoneAppItem>>,
    pub agy: AgyUiState,
    pub autostart_enabled: bool,
    pub zenith_hide_mode: HideMode,
    pub harbor_hide_mode: HideMode,
    pub harbor_overlapped: bool,
}

impl AppSnapshot {
    pub fn resolve_is_light(&self) -> bool {
        match self.config.theme_mode.as_str() {
            "light" => true,
            "dark" => false,
            _ => self.accent.is_light_theme,
        }
    }
}
