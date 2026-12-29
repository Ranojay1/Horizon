use horizon_core::accent::WindowsAccent;
use horizon_core::audio::{AudioState, PowerStatus};
use horizon_core::bluetooth::BluetoothDevice;
use horizon_core::calendar::CalendarEvent;
use horizon_core::launcher::{LauncherApp, PinnedApp};
use horizon_core::media::{MediaState, ParsedLyrics};
use horizon_core::storage::HorizonConfig;
use horizon_core::system_stats::{SystemStats, WeatherData};
use horizon_core::timers::TimerState;
use horizon_core::windows_mgr::{HideMode, WindowItem};
use std::sync::Arc;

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
    pub zenith_hide_mode: HideMode,
    pub harbor_hide_mode: HideMode,
    pub harbor_overlapped: bool,
}
