use crate::state::AppSnapshot;
use crate::zenith_tabs::{
    render_chat_tab, render_clock_tab, render_music_tab, render_notifications_tab,
    render_shelf_tab, render_system_tab, render_timers_tab, timer_compact_label,
};
use chrono::{Local, Timelike};
use horizon_core::icons;
use horizon_core::media::active_lyric_index;
use horizon_core::timers::{TimerMode, TimerStatus};
use horizon_core::windows_mgr::HideMode;
use horizon_ui::color::{Color, ThemePalette};
use horizon_ui::d2d::{FontKind, GpuSurface, TextAlign};
use horizon_ui::geom::{HitMap, Point, Rect};
use horizon_ui::icons_vec::{VectorIcon, draw_vector_icon};
use horizon_ui::spring::{Spring, SpringConfig};
use std::time::{Duration, Instant};

pub const ZENITH_WIN_W: f32 = 580.0;
pub const ZENITH_WIN_H: f32 = 380.0;

const EXPANDED_W: f32 = 500.0;
const EXPANDED_H: f32 = 304.0;
const TAB_BTN_SZ: f32 = 32.0;
const TAB_GAP: f32 = 6.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZenithTab {
    Clock,
    Music,
    Timers,
    System,
    Notifications,
    Shelf,
    Chat,
}

impl ZenithTab {
    pub fn icon(self) -> VectorIcon {
        match self {
            Self::Clock => VectorIcon::Clock,
            Self::Music => VectorIcon::Music,
            Self::Timers => VectorIcon::Timer,
            Self::System => VectorIcon::Cpu,
            Self::Notifications => VectorIcon::Bell,
            Self::Shelf => VectorIcon::Folder,
            Self::Chat => VectorIcon::Sparkles,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZenithAction {
    PanelBg,
    ToggleExpand,
    SelectTab(ZenithTab),
    MediaPrev,
    MediaPlayPause,
    MediaNext,
    MediaSeek,
    TimerSetMode(TimerMode),
    TimerToggle,
    TimerReset,
    TimerPreset(u64),
    TimerAdjust(char, i64),
    StopwatchToggle,
    StopwatchLap,
    StopwatchReset,
    ToggleDnd,
    RefreshNotifications,
    DismissNotification(i64),
    ClearNotifications,
    ClickNotification(usize),
    ShelfAddFiles,
    ShelfClear,
    ShelfOpen(usize),
    ShelfReveal(usize),
    ShelfCopyPath(usize),
    ShelfRemove(usize),
    CallToggleMic,
    CallToggleDeafen,
    CallFocus,
    DismissBanner,
    ChatFocusInput,
    ChatSend,
    ChatReset,
    ChatToggleMode,
    ChatRunAction(usize, usize),
}

pub struct ZenithView {
    pub expanded: bool,
    pub tab: ZenithTab,
    pub hover: Option<ZenithAction>,
    pub pressed: Option<ZenithAction>,
    pub width: Spring,
    pub height: Spring,
    pub y_offset: Spring,
    pub content_alpha: Spring,
    pub tab_offset_x: Spring,
    pub tab_slide_x: Spring,
    pub tab_fade: Spring,
    pub cpu_anim: Spring,
    pub ram_anim: Spring,
    pub hover_breath: Spring,
    pub press_scale: Spring,
    pub lyric_scroll_idx: Spring,
    pub pill_lyric_slide_y: Spring,
    pub pill_lyric_alpha: Spring,
    pub theme_light_t: Spring,
    theme_initialized: bool,
    compact_state_id: u8,
    pub compact_fade: Spring,
    pub timer_mode_x: Spring,
    pub chat_scroll_at: Option<Instant>,
    pub chat_sb_alpha: Spring,
    last_lyric_idx: Option<usize>,
    last_lyric_track_key: String,
    pub hit_map: HitMap<ZenithAction>,
    pub eq_phase: f32,
    pub last_pill_rect: Rect,
    pub last_scrubber_rect: Option<Rect>,
    pub dragging_scrubber: bool,
    pub notif_scroll: f32,
    pub shelf_scroll: f32,
    pub chat_scroll: f32,
    pub chat_max_scroll: f32,
    pub chat_auto_bottom: bool,
    pub chat_last_content_len: usize,
    pub chat_input: String,
    pub chat_focused: bool,
    wheel_accum: f32,
    last_hover_at: Option<Instant>,
    was_hidden: bool,
}

impl ZenithView {
    pub fn new(preset: &str) -> Self {
        let cfg = SpringConfig::from_preset(preset);
        Self {
            expanded: false,
            tab: ZenithTab::Clock,
            hover: None,
            pressed: None,
            width: Spring::new(240.0, cfg),
            height: Spring::new(36.0, cfg),
            y_offset: Spring::new(8.0, cfg),
            content_alpha: Spring::new(0.0, SpringConfig::apple_quiet()),
            tab_offset_x: Spring::new(0.0, SpringConfig::snappy()),
            tab_slide_x: Spring::new(0.0, SpringConfig::snappy()),
            tab_fade: Spring::new(1.0, SpringConfig::snappy()),
            cpu_anim: Spring::new(0.0, SpringConfig::apple_quiet()),
            ram_anim: Spring::new(0.0, SpringConfig::apple_quiet()),
            hover_breath: Spring::new(0.0, SpringConfig::snappy()),
            press_scale: Spring::new(1.0, SpringConfig::press()),
            lyric_scroll_idx: Spring::new(0.0, SpringConfig::suave()),
            pill_lyric_slide_y: Spring::new(0.0, SpringConfig::snappy()),
            pill_lyric_alpha: Spring::new(1.0, SpringConfig::snappy()),
            theme_light_t: Spring::new(0.0, SpringConfig::apple_quiet()),
            theme_initialized: false,
            compact_state_id: 0,
            compact_fade: Spring::new(1.0, SpringConfig::apple_quiet()),
            timer_mode_x: Spring::new(0.0, SpringConfig::snappy()),
            chat_scroll_at: None,
            chat_sb_alpha: Spring::new(0.0, SpringConfig::apple_quiet()),
            last_lyric_idx: None,
            last_lyric_track_key: String::new(),
            hit_map: HitMap::new(),
            eq_phase: 0.0,
            last_pill_rect: Rect::new((ZENITH_WIN_W - 240.0) * 0.5, 8.0, 240.0, 36.0),
            last_scrubber_rect: None,
            dragging_scrubber: false,
            notif_scroll: 0.0,
            shelf_scroll: 0.0,
            chat_scroll: 0.0,
            chat_max_scroll: 0.0,
            chat_auto_bottom: true,
            chat_last_content_len: 0,
            chat_input: String::new(),
            chat_focused: false,
            wheel_accum: 0.0,
            last_hover_at: None,
            was_hidden: false,
        }
    }

    pub fn theme(&self) -> ThemePalette {
        ThemePalette::lerp_dark_light(self.theme_light_t.value)
    }

    pub fn mark_chat_scrolled(&mut self) {
        self.chat_scroll_at = Some(Instant::now());
        self.chat_sb_alpha.set_target(1.0);
    }

    pub fn scrollbar_needs_fade(&self) -> bool {
        self.chat_sb_alpha.target > 0.5
            && self
                .chat_scroll_at
                .map(|t| t.elapsed() >= Duration::from_millis(1100))
                .unwrap_or(true)
    }

    pub fn is_fully_hidden(&self) -> bool {
        self.y_offset.target < 0.0 && (self.y_offset.value + self.height.value) <= 0.5
    }

    pub fn wants_peek(&self, snap: &AppSnapshot, cursor: Option<Point>) -> bool {
        if snap.config.auto_hide_fullscreen && snap.zenith_hide_mode == HideMode::Fullscreen {
            return false;
        }
        cursor
            .map(|p| {
                p.y >= -2.0
                    && p.y <= 8.0
                    && p.x >= ZENITH_WIN_W * 0.28
                    && p.x <= ZENITH_WIN_W * 0.72
            })
            .unwrap_or(false)
    }

    fn switch_tab_animated(&mut self, next: ZenithTab, dir: f32) {
        if next != self.tab {
            self.tab = next;
            self.chat_focused = false;
            self.tab_slide_x.value = dir * 18.0;
            self.tab_slide_x.velocity = 0.0;
            self.tab_slide_x.set_target(0.0);
            self.tab_fade.value = 0.25;
            self.tab_fade.velocity = 0.0;
            self.tab_fade.set_target(1.0);
        }
    }

    pub fn step_tab(&mut self, snap: &AppSnapshot, dir: isize) {
        let tabs = Self::visible_tabs(snap);
        if tabs.len() <= 1 {
            return;
        }
        let cur = tabs.iter().position(|t| *t == self.tab).unwrap_or(0) as isize;
        let next = (cur + dir).rem_euclid(tabs.len() as isize) as usize;
        self.switch_tab_animated(tabs[next], if dir >= 0 { 1.0 } else { -1.0 });
    }

    pub fn handle_wheel(&mut self, delta: f32, snap: &AppSnapshot, cursor: Option<Point>) -> bool {
        if !self.expanded {
            return false;
        }
        let in_header = cursor
            .map(|p| p.y <= self.last_pill_rect.y + 56.0)
            .unwrap_or(false);

        if !in_header {
            match self.tab {
                ZenithTab::Notifications if snap.notifications.len() > 4 => {
                    self.notif_scroll = (self.notif_scroll - delta * 28.0).max(0.0);
                    return true;
                }
                ZenithTab::Shelf if snap.shelf_items.len() > 4 => {
                    self.shelf_scroll = (self.shelf_scroll - delta * 28.0).max(0.0);
                    return true;
                }
                ZenithTab::Chat if self.chat_max_scroll > 1.0 => {
                    self.chat_scroll =
                        (self.chat_scroll - delta * 34.0).clamp(0.0, self.chat_max_scroll);
                    self.chat_auto_bottom = self.chat_scroll >= self.chat_max_scroll - 8.0;
                    self.mark_chat_scrolled();
                    return true;
                }
                _ => {}
            }
        }

        self.wheel_accum += delta;
        if self.wheel_accum.abs() >= 0.8 {
            let dir = if self.wheel_accum < 0.0 { 1 } else { -1 };
            self.wheel_accum = 0.0;
            self.step_tab(snap, dir);
            return true;
        }
        false
    }

    pub fn is_animating(&self, snap: &AppSnapshot) -> bool {
        !self.width.is_settled_eps(0.1)
            || !self.height.is_settled_eps(0.1)
            || !self.y_offset.is_settled_eps(0.1)
            || !self.content_alpha.is_settled_eps(0.005)
            || !self.tab_offset_x.is_settled_eps(0.1)
            || !self.tab_slide_x.is_settled_eps(0.1)
            || !self.tab_fade.is_settled_eps(0.005)
            || !self.cpu_anim.is_settled_eps(0.05)
            || !self.ram_anim.is_settled_eps(0.05)
            || !self.hover_breath.is_settled_eps(0.05)
            || !self.press_scale.is_settled_eps(0.002)
            || !self.lyric_scroll_idx.is_settled_eps(0.01)
            || !self.pill_lyric_slide_y.is_settled_eps(0.08)
            || !self.pill_lyric_alpha.is_settled_eps(0.005)
            || !self.theme_light_t.is_settled_eps(0.003)
            || !self.compact_fade.is_settled_eps(0.005)
            || !self.timer_mode_x.is_settled_eps(0.003)
            || !self.chat_sb_alpha.is_settled_eps(0.005)
            || (snap.media.is_playing && !self.is_fully_hidden())
            || snap.timer.is_active()
            || snap.timer.status == TimerStatus::Finished
    }

    fn visible_tabs(snap: &AppSnapshot) -> Vec<ZenithTab> {
        let ew = &snap.config.enabled_widgets;
        let mut tabs = Vec::with_capacity(6);
        if ew.clock {
            tabs.push(ZenithTab::Clock);
        }
        if ew.music {
            tabs.push(ZenithTab::Music);
        }
        if ew.timers {
            tabs.push(ZenithTab::Timers);
        }
        if ew.system {
            tabs.push(ZenithTab::System);
        }
        if ew.notifications {
            tabs.push(ZenithTab::Notifications);
        }
        if ew.shelf {
            tabs.push(ZenithTab::Shelf);
        }
        if ew.chat {
            tabs.push(ZenithTab::Chat);
        }
        if tabs.is_empty() {
            tabs.push(ZenithTab::Clock);
        }
        tabs
    }

    pub fn tick(&mut self, dt: f32, snap: &AppSnapshot, cursor: Option<Point>) {
        let dt = dt.clamp(0.001, 0.05);
        let at_top_edge = self.wants_peek(snap, cursor);
        let over_pill = !self.is_fully_hidden()
            && cursor
                .map(|p| self.last_pill_rect.expand(6.0).contains(p))
                .unwrap_or(false);
        if at_top_edge || over_pill || self.expanded || self.dragging_scrubber {
            self.last_hover_at = Some(Instant::now());
        }
        let within_grace = self
            .last_hover_at
            .map(|t| t.elapsed() < Duration::from_millis(480))
            .unwrap_or(false);

        let hidden = if snap.config.auto_hide_fullscreen
            && snap.zenith_hide_mode == HideMode::Fullscreen
        {
            self.expanded = false;
            true
        } else if snap.config.smart_auto_hide && snap.zenith_hide_mode == HideMode::Maximized {
            !self.expanded && !at_top_edge && !within_grace
        } else {
            false
        };

        if hidden != self.was_hidden {
            self.y_offset.set_config(if hidden {
                SpringConfig::apple_exit()
            } else {
                SpringConfig::from_preset(&snap.config.spring_preset)
            });
            self.was_hidden = hidden;
        }

        let morph_cfg = if self.expanded {
            SpringConfig::from_preset(&snap.config.spring_preset)
        } else {
            SpringConfig::apple_exit()
        };
        self.width.set_config(morph_cfg);
        self.height.set_config(morph_cfg);

        let pill_hovered = !self.expanded && self.hover == Some(ZenithAction::ToggleExpand);
        self.hover_breath.set_target(if pill_hovered { 8.0 } else { 0.0 });
        self.hover_breath.step(dt);

        let has_live_banner = snap.live_banner.is_some();
        let has_call_hud = (snap.config.show_call_hud && snap.call_state.active)
            || (snap.config.show_discord_call_hud && snap.discord_voice.channel_name.is_some())
            || snap.incoming_call.is_some();
        let has_timer_pill = timer_compact_label(snap).is_some();

        // Smooth Dynamic Island crossfade when switching compact states (open-ui continuity)
        let state_id = if snap.incoming_call.is_some() {
            5
        } else if has_live_banner {
            4
        } else if has_call_hud {
            3
        } else if has_timer_pill {
            2
        } else if snap.media.has_session {
            1
        } else {
            0
        };
        if state_id != self.compact_state_id {
            self.compact_state_id = state_id;
            self.compact_fade.value = 0.18;
            self.compact_fade.velocity = 0.0;
            self.compact_fade.set_target(1.0);
        }
        self.compact_fade.step(dt);

        let theme_target = if snap.resolve_is_light() { 1.0 } else { 0.0 };
        if !self.theme_initialized {
            self.theme_light_t.snap(theme_target);
            self.theme_initialized = true;
        } else {
            self.theme_light_t.set_target(theme_target);
            self.theme_light_t.step(dt);
        }

        self.timer_mode_x.set_target(if snap.timer.mode == TimerMode::Stopwatch { 1.0 } else { 0.0 });
        self.timer_mode_x.step(dt);

        let near_chat_edge = cursor
            .map(|c| {
                self.expanded
                    && self.tab == ZenithTab::Chat
                    && self.last_pill_rect.contains(c)
                    && c.x >= self.last_pill_rect.right() - 28.0
            })
            .unwrap_or(false);
        let chat_keep = near_chat_edge
            || self
                .chat_scroll_at
                .map(|t| t.elapsed() < Duration::from_millis(1100))
                .unwrap_or(false);
        self.chat_sb_alpha
            .set_target(if self.expanded && self.tab == ZenithTab::Chat && chat_keep { 1.0 } else { 0.0 });
        self.chat_sb_alpha.step(dt);
        let auto_compact_w = if has_live_banner || has_call_hud {
            428.0
        } else if has_timer_pill {
            280.0
        } else if snap.media.has_session {
            if snap.config.hud_lyrics && !snap.lyrics.lines.is_empty() && snap.media.is_playing {
                396.0
            } else {
                340.0
            }
        } else {
            238.0
        };
        let compact_w = if snap.config.pill_size_mode == "manual" && !has_live_banner && !has_call_hud {
            snap.config.pill_manual_width.clamp(220.0, 520.0)
        } else {
            auto_compact_w
        };

        let target_w = if self.expanded {
            EXPANDED_W
        } else {
            compact_w + self.hover_breath.value
        };
        let target_h = if self.expanded {
            EXPANDED_H
        } else if has_live_banner || snap.incoming_call.is_some() {
            54.0
        } else {
            36.0
        };
        let target_y = if hidden { -58.0 } else { 8.0 };

        self.width.set_target(target_w);
        self.height.set_target(target_h);
        self.y_offset.set_target(target_y);

        self.width.step(dt);
        self.height.step(dt);
        self.y_offset.step(dt);

        let alpha_target = if self.expanded && self.height.value > 95.0 {
            1.0
        } else {
            0.0
        };
        self.content_alpha.set_target(alpha_target);
        self.content_alpha.step(dt);

        let tabs = Self::visible_tabs(snap);
        if !tabs.contains(&self.tab) {
            self.tab = tabs[0];
        }
        let tab_pos = tabs.iter().position(|t| *t == self.tab).unwrap_or(0);
        self.tab_offset_x
            .set_target(tab_pos as f32 * (TAB_BTN_SZ + TAB_GAP));
        self.tab_offset_x.step(dt);
        self.tab_slide_x.step(dt);
        self.tab_fade.step(dt);

        self.cpu_anim.set_target(snap.stats.cpu_percent as f32);
        self.ram_anim.set_target(snap.stats.ram_percent as f32);
        self.cpu_anim.step(dt);
        self.ram_anim.step(dt);

        self.press_scale
            .set_target(if self.pressed.is_some() { 0.965 } else { 1.0 });
        self.press_scale.step(dt);

        if snap.media.is_playing {
            self.eq_phase += dt * 6.2;
        }

        let track_key = format!("{}::{}", snap.media.artist, snap.media.title);
        if track_key != self.last_lyric_track_key {
            self.last_lyric_track_key = track_key;
            self.last_lyric_idx = None;
            self.lyric_scroll_idx.snap(0.0);
            self.pill_lyric_slide_y.snap(0.0);
            self.pill_lyric_alpha.snap(1.0);
        }
        if !snap.lyrics.lines.is_empty() {
            let cur_idx = active_lyric_index(&snap.lyrics.lines, snap.media.position_secs);
            if cur_idx != self.last_lyric_idx {
                if let Some(ci) = cur_idx {
                    if self.last_lyric_idx.is_none() {
                        self.lyric_scroll_idx.snap(ci as f32);
                    } else {
                        self.lyric_scroll_idx.set_target(ci as f32);
                    }
                    self.pill_lyric_slide_y.value = 10.0;
                    self.pill_lyric_slide_y.velocity = 0.0;
                    self.pill_lyric_slide_y.set_target(0.0);
                    self.pill_lyric_alpha.value = 0.0;
                    self.pill_lyric_alpha.velocity = 0.0;
                    self.pill_lyric_alpha.set_target(1.0);
                }
                self.last_lyric_idx = cur_idx;
            }
        }
        self.lyric_scroll_idx.step(dt);
        self.pill_lyric_slide_y.step(dt);
        self.pill_lyric_alpha.step(dt);
    }

    pub fn handle_move(&mut self, p: Point, snap: &AppSnapshot) -> Option<f64> {
        if self.dragging_scrubber
            && let Some(rect) = self.last_scrubber_rect
            && snap.media.duration_secs > 0.5
        {
            let frac = ((p.x - rect.x) / rect.w.max(1.0)).clamp(0.0, 1.0) as f64;
            return Some(frac * snap.media.duration_secs);
        }
        self.hover = self.hit_map.hit_test(p).copied();
        None
    }

    pub fn handle_leave(&mut self) {
        self.hover = None;
        self.pressed = None;
    }

    pub fn handle_up(&mut self) {
        self.pressed = None;
        self.dragging_scrubber = false;
    }

    pub fn handle_click(&mut self, p: Point) -> Option<(ZenithAction, Option<f32>)> {
        let action = self.hit_map.hit_test(p).copied()?;
        if action != ZenithAction::PanelBg {
            self.pressed = Some(action);
        }
        let mut scrub_frac = None;
        match action {
            ZenithAction::ToggleExpand => {
                self.expanded = !self.expanded;
            }
            ZenithAction::SelectTab(t) => {
                let dir = if (t as u8) >= (self.tab as u8) { 1.0 } else { -1.0 };
                self.switch_tab_animated(t, dir);
            }
            ZenithAction::MediaSeek => {
                if let Some(rect) = self.last_scrubber_rect {
                    self.dragging_scrubber = true;
                    scrub_frac = Some(((p.x - rect.x) / rect.w.max(1.0)).clamp(0.0, 1.0));
                }
            }
            _ => {}
        }
        Some((action, scrub_frac))
    }

    pub fn has_hit(&self, p: Point) -> bool {
        self.hit_map.contains_any(p)
    }

    pub fn render(&mut self, gpu: &mut GpuSurface, snap: &AppSnapshot, cursor: Option<Point>) {
        self.hit_map.clear();
        self.last_scrubber_rect = None;
        let t = self.theme();
        gpu.set_frame_context(t, cursor, snap.config.real_backdrop_blur);
        let (win_w, _) = gpu.logical_size();
        let base_w = self.width.value.clamp(120.0, (win_w - 16.0).max(120.0));
        let base_h = self.height.value.clamp(28.0, ZENITH_WIN_H - 12.0);
        let pill_press = if !self.expanded && self.pressed == Some(ZenithAction::ToggleExpand) {
            self.press_scale.value
        } else {
            1.0
        };
        let w = base_w * pill_press;
        let h = base_h * pill_press;
        let x = (win_w - w) * 0.5;
        let y = self.y_offset.value;

        if y + h < 0.0 {
            return;
        }

        let pill = Rect::new(x, y, w, h);
        self.last_pill_rect = pill;
        let expand_t = ((self.height.value - 36.0) / (EXPANDED_H - 36.0)).clamp(0.0, 1.0);
        let radius = (h * 0.5) * (1.0 - expand_t) + 22.0 * expand_t;

        let tint_rgb = if snap.media.has_session
            && let Some(rgb) = snap.media.accent_rgb
        {
            rgb
        } else {
            snap.accent.rgb
        };
        let accent_strength = if snap.media.has_session && snap.media.accent_rgb.is_some() {
            snap.config.album_tint * 2.2
        } else if snap.media.is_playing {
            0.30
        } else {
            0.0
        };

        gpu.draw_glass_panel(pill, radius, snap.config.glass_opacity, tint_rgb, accent_strength);

        // Ambient album-art Liquid Glass reflection (open-ui ref 1648729689)
        if snap.media.has_session
            && let Some(rgb) = snap.media.accent_rgb
            && snap.config.album_tint > 0.01
        {
            let glow_alpha = (snap.config.album_tint * (if self.expanded { 0.85 } else { 1.15 })).clamp(0.0, 0.28);
            let gx = if self.expanded { pill.x + 56.0 } else { pill.x + 28.0 };
            let gy = if self.expanded { pill.y + 92.0 } else { pill.center_y() };
            let rx = if self.expanded { 170.0 } else { 96.0 };
            let ry = if self.expanded { 130.0 } else { 42.0 };
            gpu.draw_ambient_radial_glow(
                pill,
                radius,
                (gx, gy),
                rx,
                ry,
                Color::from_rgb_f32(rgb, glow_alpha),
            );
        }

        if self.expanded {
            self.hit_map.push(pill, ZenithAction::PanelBg);
        } else if self.height.value < 90.0 {
            self.hit_map.push(pill, ZenithAction::ToggleExpand);
            if self.hover == Some(ZenithAction::ToggleExpand) {
                gpu.fill_rounded_rect(
                    pill.inset(1.0),
                    (radius - 1.0).max(0.0),
                    t.surface_subtle,
                );
            }
        }

        let now = Local::now();
        let hhmm = if snap.config.use_24h {
            format!("{:02}:{:02}", now.hour(), now.minute())
        } else {
            let h12 = match now.hour() % 12 {
                0 => 12,
                v => v,
            };
            format!("{}:{:02}", h12, now.minute())
        };
        let sec_str = format!(":{:02}", now.second());
        let compact_time = if snap.config.show_seconds {
            format!("{}{}", hhmm, sec_str)
        } else {
            hhmm.clone()
        };

        // Compact Dynamic Island pill (priority: Incoming Call -> Live Banner -> Active Call/Discord -> Timer -> Media -> Clock)
        if self.height.value < 105.0 {
            let base_a = (1.0 - (self.height.value - 54.0).max(0.0) / 50.0).clamp(0.0, 1.0);
            let compact_a = (base_a * self.compact_fade.value.clamp(0.0, 1.0)).clamp(0.0, 1.0);
            gpu.push_clip(pill.inset(2.0));

            if let Some(ref ic) = snap.incoming_call {
                let av_r = Rect::new(pill.x + 11.0, pill.center_y() - 16.0, 32.0, 32.0);
                let drawn = ic
                    .avatar_key
                    .as_deref()
                    .and_then(icons::get_cached_icon)
                    .map(|bmp| {
                        gpu.draw_bgra_bitmap_rounded(
                            ic.avatar_key.as_deref().unwrap_or_default(),
                            &bmp,
                            av_r,
                            16.0,
                            compact_a,
                        );
                    })
                    .is_some();
                if !drawn {
                    gpu.fill_circle(av_r.center_x(), av_r.center_y(), 16.0, Color::OK.with_alpha(0.24 * compact_a));
                    draw_vector_icon(
                        gpu,
                        if ic.is_video { VectorIcon::Video } else { VectorIcon::PhoneCall },
                        av_r.inset(8.0),
                        Color::OK.with_alpha(compact_a),
                    );
                }
                gpu.draw_text(
                    &ic.caller,
                    Rect::new(av_r.right() + 10.0, pill.y + 8.0, pill.w - 134.0, 19.0),
                    12.5,
                    t.text_primary.with_alpha(t.text_primary.a * compact_a),
                    FontKind::BodySemiBold,
                    TextAlign::Left,
                );
                gpu.draw_text(
                    &format!("{} · {}", ic.app, ic.subtitle),
                    Rect::new(av_r.right() + 10.0, pill.y + 27.0, pill.w - 134.0, 16.0),
                    10.5,
                    t.text_secondary.with_alpha(t.text_secondary.a * compact_a),
                    FontKind::Body,
                    TextAlign::Left,
                );
                let focus_r = Rect::new(pill.right() - 78.0, pill.center_y() - 14.0, 62.0, 28.0);
                gpu.fill_rounded_rect(focus_r, 14.0, Color::OK.with_alpha(0.90 * compact_a));
                gpu.draw_text("Ver", focus_r, 11.0, Color::GLASS_BASE.with_alpha(compact_a), FontKind::BodySemiBold, TextAlign::Center);
                self.hit_map.push(focus_r, ZenithAction::CallFocus);
            } else if let Some(ref banner) = snap.live_banner {
                let n = &banner.notif;
                let av_r = Rect::new(pill.x + 11.0, pill.center_y() - 16.0, 32.0, 32.0);
                let drawn = n
                    .avatar_key
                    .as_deref()
                    .and_then(icons::get_cached_icon)
                    .map(|bmp| {
                        gpu.draw_bgra_bitmap_rounded(
                            n.avatar_key.as_deref().unwrap_or_default(),
                            &bmp,
                            av_r,
                            10.0,
                            compact_a,
                        );
                    })
                    .is_some();
                if !drawn {
                    gpu.fill_rounded_rect(av_r, 10.0, t.surface_active.with_alpha(t.surface_active.a * compact_a));
                    draw_vector_icon(gpu, VectorIcon::Bell, av_r.inset(8.0), t.text_primary.with_alpha(t.text_primary.a * compact_a));
                }
                gpu.draw_text(
                    &format!("{} · {}", n.title, n.app),
                    Rect::new(av_r.right() + 10.0, pill.y + 8.0, pill.w - 94.0, 19.0),
                    12.0,
                    t.text_primary.with_alpha(t.text_primary.a * compact_a),
                    FontKind::BodySemiBold,
                    TextAlign::Left,
                );
                gpu.draw_text(
                    &n.body,
                    Rect::new(av_r.right() + 10.0, pill.y + 27.0, pill.w - 94.0, 16.0),
                    10.5,
                    t.text_secondary.with_alpha(t.text_secondary.a * compact_a),
                    FontKind::Body,
                    TextAlign::Left,
                );
                let dis_r = Rect::new(pill.right() - 34.0, pill.center_y() - 12.0, 24.0, 24.0);
                draw_vector_icon(gpu, VectorIcon::Close, dis_r.inset(5.0), t.text_muted.with_alpha(t.text_muted.a * compact_a));
                self.hit_map.push(dis_r, ZenithAction::DismissBanner);
            } else if (snap.config.show_discord_call_hud && snap.discord_voice.channel_name.is_some())
                || (snap.config.show_call_hud && snap.call_state.active)
            {
                let in_discord =
                    snap.config.show_discord_call_hud && snap.discord_voice.channel_name.is_some();
                let label = if in_discord {
                    snap.discord_voice
                        .channel_name
                        .clone()
                        .unwrap_or_else(|| "Discord".into())
                } else {
                    snap.call_state.app.clone()
                };
                let mic_muted = if in_discord {
                    snap.discord_voice.self_mute
                } else {
                    snap.call_state.mic_muted
                };
                let deafened = if in_discord {
                    snap.discord_voice.self_deaf
                } else {
                    snap.call_state.speaker_muted
                };
                gpu.fill_circle(pill.x + 16.0, pill.center_y(), 4.0, Color::OK.with_alpha(compact_a));
                gpu.draw_text(
                    &label,
                    Rect::new(pill.x + 28.0, pill.y, pill.w - 170.0, pill.h),
                    12.0,
                    t.text_primary.with_alpha(t.text_primary.a * compact_a),
                    FontKind::BodyMedium,
                    TextAlign::Left,
                );
                let mic_r = Rect::new(pill.right() - 134.0, pill.center_y() - 12.0, 24.0, 24.0);
                let deaf_r = Rect::new(pill.right() - 106.0, pill.center_y() - 12.0, 24.0, 24.0);
                draw_vector_icon(
                    gpu,
                    if mic_muted { VectorIcon::MicOff } else { VectorIcon::Mic },
                    mic_r.inset(4.5),
                    if mic_muted { Color::DANGER.with_alpha(compact_a) } else { t.text_primary.with_alpha(t.text_primary.a * compact_a) },
                );
                draw_vector_icon(
                    gpu,
                    if deafened { VectorIcon::HeadphoneOff } else { VectorIcon::Headphones },
                    deaf_r.inset(4.5),
                    if deafened { Color::DANGER.with_alpha(compact_a) } else { t.text_primary.with_alpha(t.text_primary.a * compact_a) },
                );
                self.hit_map.push(mic_r, ZenithAction::CallToggleMic);
                self.hit_map.push(deaf_r, ZenithAction::CallToggleDeafen);
                gpu.draw_hairline_v(pill.right() - 78.0, pill.y + 10.0, pill.bottom() - 10.0);
                gpu.draw_text(
                    &compact_time,
                    Rect::new(pill.right() - 72.0, pill.y, 58.0, pill.h),
                    11.5,
                    t.text_primary.with_alpha(t.text_primary.a * compact_a),
                    FontKind::Mono,
                    TextAlign::Right,
                );
            } else if let Some((t_text, t_frac, finished)) = timer_compact_label(snap) {
                draw_vector_icon(
                    gpu,
                    VectorIcon::Timer,
                    Rect::new(pill.x + 14.0, pill.center_y() - 8.0, 16.0, 16.0),
                    if finished {
                        Color::OK.with_alpha(compact_a)
                    } else {
                        Color::from_rgb_f32(snap.accent.rgb, compact_a)
                    },
                );
                gpu.draw_text(
                    &t_text,
                    Rect::new(pill.x + 36.0, pill.y, 76.0, pill.h),
                    13.0,
                    if finished {
                        Color::OK.with_alpha(compact_a)
                    } else {
                        t.text_primary.with_alpha(t.text_primary.a * compact_a)
                    },
                    FontKind::Mono,
                    TextAlign::Left,
                );
                let bar = Rect::new(pill.x + 114.0, pill.center_y() - 1.5, pill.w - 208.0, 3.0);
                if bar.w > 24.0 {
                    gpu.fill_rounded_rect(bar, 1.5, t.surface_active.with_alpha(t.surface_active.a * compact_a));
                    if t_frac > 0.005 {
                        gpu.fill_rounded_rect(
                            Rect::new(bar.x, bar.y, bar.w * t_frac, bar.h),
                            1.5,
                            Color::from_rgb_f32(snap.accent.rgb, 0.9 * compact_a),
                        );
                    }
                }
                gpu.draw_hairline_v(pill.right() - 86.0, pill.y + 10.0, pill.bottom() - 10.0);
                gpu.draw_text(
                    &compact_time,
                    Rect::new(pill.right() - 78.0, pill.y, 64.0, pill.h),
                    12.0,
                    t.text_primary.with_alpha(t.text_primary.a * compact_a),
                    FontKind::Mono,
                    TextAlign::Right,
                );
            } else if snap.media.has_session {
                let text_start_x = if let Some(bmp) = snap
                    .media
                    .art_key
                    .as_deref()
                    .and_then(icons::get_cached_icon)
                {
                    let key = snap.media.art_key.as_deref().unwrap_or_default();
                    gpu.draw_bgra_bitmap_rounded(
                        key,
                        &bmp,
                        Rect::new(pill.x + 9.0, pill.center_y() - 11.0, 22.0, 22.0),
                        6.0,
                        compact_a,
                    );
                    pill.x + 38.0
                } else {
                    let eq_x = pill.x + 15.0;
                    for i in 0..3 {
                        let amp = if snap.media.is_playing {
                            let s = (self.eq_phase + i as f32 * 1.35).sin().abs();
                            4.0 + s * 9.0
                        } else {
                            4.5
                        };
                        gpu.fill_rounded_rect(
                            Rect::new(eq_x + i as f32 * 5.0, pill.center_y() - amp * 0.5, 2.5, amp),
                            1.25,
                            if snap.media.is_playing {
                                t.text_primary.with_alpha(0.9 * compact_a)
                            } else {
                                t.text_muted.with_alpha(t.text_muted.a * compact_a)
                            },
                        );
                    }
                    pill.x + 36.0
                };

                let (pill_text, is_synced_lyric) = if snap.config.hud_lyrics
                    && snap.media.is_playing
                    && let Some(idx) = active_lyric_index(&snap.lyrics.lines, snap.media.position_secs)
                    && let Some(line) = snap.lyrics.lines.get(idx)
                {
                    (line.text.clone(), true)
                } else {
                    (snap.media.title.clone(), false)
                };

                let text_y = if is_synced_lyric {
                    pill.y + self.pill_lyric_slide_y.value
                } else {
                    pill.y
                };
                let text_alpha = if is_synced_lyric {
                    compact_a * self.pill_lyric_alpha.value.clamp(0.0, 1.0)
                } else {
                    compact_a
                };

                gpu.draw_text(
                    &pill_text,
                    Rect::new(text_start_x, text_y, pill.right() - 94.0 - text_start_x, pill.h),
                    12.0,
                    t.text_primary.with_alpha(t.text_primary.a * text_alpha),
                    FontKind::BodyMedium,
                    TextAlign::Left,
                );
                gpu.draw_hairline_v(pill.right() - 88.0, pill.y + 10.0, pill.bottom() - 10.0);
                gpu.draw_text(
                    &compact_time,
                    Rect::new(pill.right() - 80.0, pill.y, 64.0, pill.h),
                    12.0,
                    t.text_primary.with_alpha(t.text_primary.a * compact_a),
                    FontKind::Mono,
                    TextAlign::Right,
                );
            } else {
                gpu.draw_text(
                    &compact_time,
                    Rect::new(pill.x + 16.0, pill.y, 76.0, pill.h),
                    12.5,
                    t.text_primary.with_alpha(t.text_primary.a * compact_a),
                    FontKind::Mono,
                    TextAlign::Left,
                );
                gpu.draw_hairline_v(pill.x + 98.0, pill.y + 10.0, pill.bottom() - 10.0);
                let chip = if let Some(ref wx) = snap.weather {
                    format!("{:.0}° · CPU {}%", wx.temp_c, snap.stats.cpu_percent)
                } else {
                    format!(
                        "CPU {}% · RAM {}%",
                        snap.stats.cpu_percent, snap.stats.ram_percent
                    )
                };
                gpu.draw_text(
                    &chip,
                    Rect::new(pill.x + 108.0, pill.y, pill.w - 124.0, pill.h),
                    10.5,
                    t.text_secondary.with_alpha(t.text_secondary.a * compact_a),
                    FontKind::Mono,
                    TextAlign::Right,
                );
            }
            gpu.pop_clip();
            return;
        }

        // Expanded Dynamic Island card with icon-only gliding tab bar
        let a = self.content_alpha.value.clamp(0.0, 1.0);
        if a <= 0.02 {
            return;
        }

        let pad = 16.0;
        gpu.push_clip(pill.inset(1.0));

        let tabs = Self::visible_tabs(snap);
        let tab_origin_x = pill.x + pad;
        let tab_y = pill.y + 11.0;

        let active_pill = Rect::new(
            tab_origin_x + self.tab_offset_x.value,
            tab_y,
            TAB_BTN_SZ,
            TAB_BTN_SZ,
        );
        gpu.fill_rounded_rect(active_pill, 10.0, t.surface_pill.with_alpha(t.surface_pill.a * a));

        for (i, tab) in tabs.iter().enumerate() {
            let r = Rect::new(
                tab_origin_x + i as f32 * (TAB_BTN_SZ + TAB_GAP),
                tab_y,
                TAB_BTN_SZ,
                TAB_BTN_SZ,
            );
            let active = self.tab == *tab;
            let hovered = self.hover == Some(ZenithAction::SelectTab(*tab));
            let col = if active {
                t.text_primary.with_alpha(t.text_primary.a * a)
            } else if hovered {
                t.text_secondary.with_alpha((0.94 * a).min(1.0))
            } else {
                t.text_muted.with_alpha(t.text_muted.a * a)
            };
            draw_vector_icon(gpu, tab.icon(), r.inset(7.5), col);
            self.hit_map.push(r, ZenithAction::SelectTab(*tab));
        }

        let close_r = Rect::new(pill.right() - pad - 28.0, tab_y + 2.0, 28.0, 28.0);
        let close_hovered = self.hover == Some(ZenithAction::ToggleExpand);
        if close_hovered {
            gpu.fill_circle(
                close_r.center_x(),
                close_r.center_y(),
                14.0,
                t.surface_hover.with_alpha(t.surface_hover.a * a),
            );
        }
        draw_vector_icon(
            gpu,
            VectorIcon::Close,
            close_r.inset(6.0),
            if close_hovered {
                t.text_primary.with_alpha(t.text_primary.a * a)
            } else {
                t.text_muted.with_alpha(t.text_muted.a * a)
            },
        );
        self.hit_map.push(close_r, ZenithAction::ToggleExpand);

        let header_line_y = pill.y + 52.0;
        gpu.draw_hairline_h(pill.x + pad, pill.right() - pad, header_line_y);

        let body = Rect::new(
            pill.x + pad + self.tab_slide_x.value,
            header_line_y + 12.0,
            pill.w - pad * 2.0,
            pill.bottom() - header_line_y - pad - 12.0,
        );
        let tab_a = (a * self.tab_fade.value.clamp(0.0, 1.0)).clamp(0.0, 1.0);

        match self.tab {
            ZenithTab::Clock => render_clock_tab(gpu, snap, body, tab_a, &hhmm, &sec_str),
            ZenithTab::Music => render_music_tab(self, gpu, snap, body, tab_a),
            ZenithTab::Timers => render_timers_tab(self, gpu, snap, body, tab_a),
            ZenithTab::System => render_system_tab(self, gpu, snap, body, tab_a),
            ZenithTab::Notifications => render_notifications_tab(self, gpu, snap, body, tab_a),
            ZenithTab::Shelf => render_shelf_tab(self, gpu, snap, body, tab_a),
            ZenithTab::Chat => render_chat_tab(self, gpu, snap, body, tab_a, cursor),
        }

        gpu.pop_clip();
    }
}
