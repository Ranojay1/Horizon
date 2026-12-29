pub mod accent;
pub mod antigravity;
pub mod audio;
pub mod autostart;
pub mod bluetooth;
pub mod calendar;
pub mod call;
pub mod discord_rpc;
pub mod hotkey;
pub mod icons;
pub mod launcher;
pub mod media;
pub mod notifications;
pub mod phone_link;
pub mod secrets;
pub mod shelf;
pub mod sqlite_win;
pub mod storage;
pub mod system_stats;
pub mod taskbar;
pub mod timers;
pub mod watchdog;
pub mod wic;
pub mod windows_mgr;

static HTTP_CLIENT: std::sync::OnceLock<Result<reqwest::Client, String>> =
    std::sync::OnceLock::new();

/// Shared, lazily initialized HTTP client with tight connection pool limits to minimize RAM/TLS state.
pub fn http_client() -> Result<&'static reqwest::Client, String> {
    let res = HTTP_CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .user_agent("Horizon-Native/0.1")
            .timeout(std::time::Duration::from_secs(10))
            .pool_max_idle_per_host(1)
            .pool_idle_timeout(std::time::Duration::from_secs(15))
            .build()
            .map_err(|e| e.to_string())
    });
    res.as_ref().map_err(Clone::clone)
}
