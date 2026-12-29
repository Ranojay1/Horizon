use horizon_core::accent::WindowsAccent;
use horizon_core::audio::{AudioState, PowerStatus};
use horizon_core::bluetooth::BluetoothDevice;
use horizon_core::calendar::CalendarEvent;
use horizon_core::call::CallState;
use horizon_core::discord_rpc::DiscordVoiceState;
use horizon_core::launcher::{LauncherApp, PinnedApp};
use horizon_core::media::{MediaState, ParsedLyrics};
use horizon_core::notifications::{IncomingCallEvent, WindowsNotification};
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
    pub shelf_items: Arc<Vec<ShelfItem>>,
    pub zenith_hide_mode: HideMode,
    pub harbor_hide_mode: HideMode,
    pub harbor_overlapped: bool,
}
