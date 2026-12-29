use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

static TIMER_CMD_LOCK: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TimerMode {
    #[default]
    Countdown,
    Stopwatch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TimerStatus {
    #[default]
    Idle,
    Running,
    Paused,
    Finished,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TimerPreset {
    pub label: String,
    pub seconds: u64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ExternalTimerCommand {
    pub action: String, // "start" | "pause" | "stop"
    #[serde(default)]
    pub seconds: Option<u64>,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub issued_at_ms: Option<u64>,
}

#[derive(Debug, Clone, Default)]
pub struct StopwatchState {
    pub running: bool,
    pub elapsed_ms: u64,
    pub last_tick_ms: Option<u64>,
    pub laps: Vec<u64>,
}

#[derive(Debug, Clone)]
pub struct TimerState {
    pub mode: TimerMode,
    pub status: TimerStatus,
    pub label: String,
    pub total_ms: u64,
    pub remaining_ms: u64,
    pub end_at_ms: Option<u64>,
    pub presets: Vec<TimerPreset>,
    pub stopwatch: StopwatchState,
    pub last_cmd_issued_ms: u64,
}

impl Default for TimerState {
    fn default() -> Self {
        Self {
            mode: TimerMode::Countdown,
            status: TimerStatus::Idle,
            label: "Pomodoro".to_string(),
            total_ms: 25 * 60 * 1000,
            remaining_ms: 25 * 60 * 1000,
            end_at_ms: None,
            presets: vec![
                TimerPreset {
                    label: "5m".into(),
                    seconds: 5 * 60,
                },
                TimerPreset {
                    label: "15m".into(),
                    seconds: 15 * 60,
                },
                TimerPreset {
                    label: "25m".into(),
                    seconds: 25 * 60,
                },
                TimerPreset {
                    label: "45m".into(),
                    seconds: 45 * 60,
                },
            ],
            stopwatch: StopwatchState::default(),
            last_cmd_issued_ms: 0,
        }
    }
}

pub fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

impl TimerState {
    pub fn is_active(&self) -> bool {
        self.status == TimerStatus::Running || self.stopwatch.running
    }

    pub fn progress_fraction(&self) -> f32 {
        if self.total_ms == 0 {
            0.0
        } else {
            (self.remaining_ms as f32 / self.total_ms as f32).clamp(0.0, 1.0)
        }
    }

    pub fn set_duration_seconds(&mut self, secs: u64) {
        let clamped = secs.clamp(1, 86_399);
        let ms = clamped * 1000;
        self.total_ms = ms;
        self.remaining_ms = ms;
        self.end_at_ms = None;
        if self.status != TimerStatus::Idle {
            self.status = TimerStatus::Idle;
        }
    }

    pub fn adjust_unit(&mut self, unit: char, delta: i64) {
        if self.status == TimerStatus::Running {
            return;
        }
        let secs = self.remaining_ms.div_ceil(1000);
        let mut h = (secs / 3600) as i64;
        let mut m = ((secs % 3600) / 60) as i64;
        let mut s = (secs % 60) as i64;
        match unit {
            'h' => h = (h + delta).rem_euclid(24),
            'm' => m = (m + delta).rem_euclid(60),
            's' => s = (s + delta).rem_euclid(60),
            _ => return,
        }
        let next = (h * 3600 + m * 60 + s).max(1) as u64;
        self.set_duration_seconds(next);
    }

    pub fn start_with_preset(&mut self, secs: u64, label: &str) {
        self.mode = TimerMode::Countdown;
        self.label = label.to_string();
        self.set_duration_seconds(secs);
        self.start(now_epoch_ms());
    }

    pub fn start(&mut self, now_ms: u64) {
        if self.remaining_ms == 0 {
            self.remaining_ms = self.total_ms.max(1000);
        }
        self.end_at_ms = Some(now_ms.saturating_add(self.remaining_ms));
        self.status = TimerStatus::Running;
    }

    pub fn pause(&mut self, now_ms: u64) {
        if self.status == TimerStatus::Running {
            if let Some(end) = self.end_at_ms {
                self.remaining_ms = end.saturating_sub(now_ms);
            }
            self.end_at_ms = None;
            self.status = TimerStatus::Paused;
        }
    }

    pub fn toggle(&mut self, now_ms: u64) {
        match self.status {
            TimerStatus::Running => self.pause(now_ms),
            TimerStatus::Idle | TimerStatus::Paused => self.start(now_ms),
            TimerStatus::Finished => {
                self.reset();
                self.start(now_ms);
            }
        }
    }

    pub fn reset(&mut self) {
        self.remaining_ms = self.total_ms.max(1000);
        self.end_at_ms = None;
        self.status = TimerStatus::Idle;
    }

    pub fn stopwatch_toggle(&mut self, now_ms: u64) {
        if self.stopwatch.running {
            if let Some(prev) = self.stopwatch.last_tick_ms {
                self.stopwatch.elapsed_ms = self
                    .stopwatch
                    .elapsed_ms
                    .saturating_add(now_ms.saturating_sub(prev));
            }
            self.stopwatch.running = false;
            self.stopwatch.last_tick_ms = None;
        } else {
            self.stopwatch.running = true;
            self.stopwatch.last_tick_ms = Some(now_ms);
        }
    }

    pub fn stopwatch_reset(&mut self) {
        self.stopwatch = StopwatchState::default();
    }

    pub fn stopwatch_lap(&mut self) {
        if self.stopwatch.elapsed_ms > 0 {
            self.stopwatch.laps.insert(0, self.stopwatch.elapsed_ms);
            if self.stopwatch.laps.len() > 20 {
                self.stopwatch.laps.truncate(20);
            }
        }
    }

    /// Advances running countdown and stopwatch. Returns `true` if the countdown just finished.
    pub fn tick(&mut self, now_ms: u64) -> bool {
        let mut just_finished = false;
        if self.status == TimerStatus::Running
            && let Some(end) = self.end_at_ms
        {
            if now_ms >= end {
                self.remaining_ms = 0;
                self.end_at_ms = None;
                self.status = TimerStatus::Finished;
                just_finished = true;
            } else {
                self.remaining_ms = end - now_ms;
            }
        }
        if self.stopwatch.running {
            if let Some(prev) = self.stopwatch.last_tick_ms {
                self.stopwatch.elapsed_ms = self
                    .stopwatch
                    .elapsed_ms
                    .saturating_add(now_ms.saturating_sub(prev));
            }
            self.stopwatch.last_tick_ms = Some(now_ms);
        }
        just_finished
    }

    pub fn apply_external_command(&mut self, cmd: &ExternalTimerCommand, now_ms: u64) {
        let issued = cmd.issued_at_ms.unwrap_or(0);
        if issued > 0 && issued <= self.last_cmd_issued_ms {
            return;
        }
        if issued > 0 {
            self.last_cmd_issued_ms = issued;
        }
        match cmd.action.as_str() {
            "start" => {
                if let Some(secs) = cmd.seconds {
                    let lbl = cmd.label.as_deref().unwrap_or("Temporizador");
                    self.start_with_preset(secs.clamp(1, 86_399), lbl);
                } else {
                    self.start(now_ms);
                }
            }
            "pause" => self.pause(now_ms),
            "stop" => self.reset(),
            _ => {}
        }
    }
}

pub fn format_hms(ms: u64) -> String {
    let total = ms.div_ceil(1000);
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    if h > 0 {
        format!("{:02}:{:02}:{:02}", h, m, s)
    } else {
        format!("{:02}:{:02}", m, s)
    }
}

pub fn format_stopwatch_ms(ms: u64) -> String {
    let total_cs = ms / 10;
    let cs = total_cs % 100;
    let total_s = total_cs / 100;
    let s = total_s % 60;
    let m = (total_s / 60) % 60;
    let h = total_s / 3600;
    if h > 0 {
        format!("{:02}:{:02}:{:02}.{:02}", h, m, s, cs)
    } else {
        format!("{:02}:{:02}.{:02}", m, s, cs)
    }
}

pub fn timer_cmd_file_path() -> Option<PathBuf> {
    Some(crate::storage::horizon_data_dir()?.join("zenith-timer-cmd.json"))
}

pub fn write_external_timer_command(
    action: &str,
    seconds: Option<u64>,
    label: Option<&str>,
) -> Result<(), String> {
    let _guard = TIMER_CMD_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let path = timer_cmd_file_path().ok_or_else(|| "No config directory found".to_string())?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let payload = serde_json::json!({
        "action": action,
        "seconds": seconds,
        "label": label,
        "issued_at_ms": now_epoch_ms(),
    });
    let json = serde_json::to_vec_pretty(&payload).map_err(|e| e.to_string())?;
    fs::write(&path, &json).map_err(|e| e.to_string())
}

pub fn consume_external_timer_command() -> Option<ExternalTimerCommand> {
    let _guard = TIMER_CMD_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let path = timer_cmd_file_path()?;
    let bytes = fs::read(&path).ok()?;
    let cmd = serde_json::from_slice::<ExternalTimerCommand>(&bytes).ok()?;
    let _ = fs::remove_file(&path);
    Some(cmd)
}

pub fn play_timer_alert_sound() {
    #[cfg(windows)]
    unsafe {
        #[link(name = "user32")]
        unsafe extern "system" {
            fn MessageBeep(utype: u32) -> i32;
        }
        const MB_ICONASTERISK: u32 = 0x0000_0040;
        let _ = MessageBeep(MB_ICONASTERISK);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn countdown_lifecycle_and_completion() {
        let mut t = TimerState::default();
        t.set_duration_seconds(10);
        assert_eq!(t.status, TimerStatus::Idle);
        t.start(1000);
        assert!(!t.tick(6000));
        assert_eq!(t.remaining_ms, 5000);
        t.pause(6000);
        assert_eq!(t.status, TimerStatus::Paused);
        t.start(10_000);
        assert!(t.tick(15_001));
        assert_eq!(t.status, TimerStatus::Finished);
        assert_eq!(t.remaining_ms, 0);
    }

    #[test]
    fn stopwatch_accumulates_and_laps() {
        let mut t = TimerState::default();
        t.stopwatch_toggle(1000);
        t.tick(3500);
        t.stopwatch_lap();
        t.stopwatch_toggle(4000);
        assert_eq!(t.stopwatch.elapsed_ms, 3000);
        assert_eq!(t.stopwatch.laps, vec![2500]);
        assert_eq!(format_stopwatch_ms(62_340), "01:02.34");
    }

    #[test]
    fn formats_hms_and_adjusts_units() {
        assert_eq!(format_hms(65_000), "01:05");
        assert_eq!(format_hms(3_661_000), "01:01:01");
        let mut t = TimerState::default();
        t.set_duration_seconds(60);
        t.adjust_unit('m', 4);
        assert_eq!(t.remaining_ms, 300_000);
    }
}
