use crate::harbor_panels::{SettingsAction, SettingsField, SettingsTab, render_audio, render_launcher, render_phone_link, render_settings};
use crate::state::AppSnapshot;
use horizon_core::icons;
use horizon_core::launcher::{SearchEntry, build_search_results};
use horizon_core::windows_mgr::HideMode;
use horizon_ui::color::{Color, ThemePalette, nested_radius};
use horizon_ui::d2d::{FontKind, GpuSurface, TextAlign};
use horizon_ui::geom::{HitMap, Point, Rect};
use horizon_ui::icons_vec::{VectorIcon, draw_vector_icon};
use horizon_ui::layout::compute_row_rects;
use horizon_ui::spring::{Spring, SpringConfig};
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

pub const HARBOR_WIN_W: f32 = 1040.0;
pub const HARBOR_WIN_H: f32 = 520.0;

pub const LAUNCHER_ROW_H: f32 = 38.0;
pub const LAUNCHER_ROW_GAP: f32 = 2.0;
pub const LAUNCHER_VISIBLE_ROWS: usize = 7;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HarborPanel {
    None,
    Launcher,
    Audio,
    PhoneLink,
    Settings,
}

#[derive(Debug, Clone)]
pub enum ContextAction {
    Focus(isize),
    Minimize(isize),
    Close(isize),
    ForceKill(u32),
    LaunchAdmin(String),
    OpenLocation(String),
    TogglePin(String),
}

#[derive(Debug, Clone)]
pub struct ContextMenuState {
    pub x: f32,
    pub y: f32,
    pub hwnd: Option<isize>,
    pub pid: Option<u32>,
    pub path: String,
    pub is_pinned: bool,
    pub label: String,
}

#[derive(Debug, Clone)]
pub enum HarborAction {
    DockBg,
    PanelBg,
    ClosePanel,
    ToggleLauncher,
    ToggleAudio,
    TogglePhoneLink,
    ToggleSettings,
    ToggleDnd,
    OpenPowerSettings,
    RunSystemAction(&'static str),
    DockWindow(isize),
    DockLaunch { path: String },
    LauncherSelect(usize),
    LauncherAdmin(usize),
    MasterMute,
    MasterVolume(Rect),
    SessionMute(u32),
    SessionVolume { pid: u32, rect: Rect },
    SetOutputDevice(String),
    OpenPhoneUri(String),
    Settings(SettingsAction),
    Context(ContextAction),
}

pub struct DockSlot {
    pub key: String,
    pub label: String,
    pub icon_key: String,
    pub is_open: bool,
    pub is_focused: bool,
    pub hwnd: Option<isize>,
    pub pid: Option<u32>,
    pub path: String,
    pub is_pinned: bool,
    pub action: HarborAction,
}

struct SlotAnim {
    scale: Spring,
    lift: Spring,
    press: Spring,
    enter: Spring,
    indicator_w: Spring,
    focus_t: Spring,
    bounce_y: Spring,
}

impl SlotAnim {
    fn new(enter_initial: f32) -> Self {
        Self {
            scale: Spring::new(1.0, SpringConfig::dock_mag()),
            lift: Spring::new(0.0, SpringConfig::dock_mag()),
            press: Spring::new(1.0, SpringConfig::press()),
            enter: Spring::new(enter_initial, SpringConfig::apple_quiet()),
            indicator_w: Spring::new(0.0, SpringConfig::snappy()),
            focus_t: Spring::new(0.0, SpringConfig::snappy()),
            bounce_y: Spring::new(0.0, SpringConfig::gelatina()),
        }
    }

    fn is_animating(&self) -> bool {
        !self.scale.is_settled_eps(0.002)
            || !self.lift.is_settled_eps(0.05)
            || !self.press.is_settled_eps(0.002)
            || !self.enter.is_settled_eps(0.004)
            || !self.indicator_w.is_settled_eps(0.05)
            || !self.focus_t.is_settled_eps(0.005)
            || !self.bounce_y.is_settled_eps(0.08)
    }
}

struct SlotHit {
    key: String,
    rect: Rect,
    hwnd: Option<isize>,
    pid: Option<u32>,
    path: String,
    is_pinned: bool,
    label: String,
}

pub struct HarborView {
    pub panel: HarborPanel,
    render_panel: HarborPanel,
    pub query: String,
    pub selected_idx: usize,
    pub launcher_scroll: usize,
    pub search_results: Vec<SearchEntry>,
    pub pending_power_confirm: Option<(&'static str, Instant)>,
    pub hover_action: Option<HarborAction>,
    pub panel_progress: Spring,
    pub dock_y_offset: Spring,
    pub dock_w_anim: Spring,
    dock_w_initialized: bool,
    dock_slots_initialized: bool,
    pub selection_y: Spring,
    pub theme_light_t: Spring,
    theme_initialized: bool,
    pub settings_tab_x: Spring,
    pub theme_seg_x: Spring,
    pub spring_seg_x: Spring,
    pub icon_seg_x: Spring,
    switch_anims: HashMap<&'static str, Spring>,
    pub launcher_scroll_at: Option<Instant>,
    pub launcher_sb_alpha: Spring,
    pub settings_scroll_at: Option<Instant>,
    pub settings_sb_alpha: Spring,
    pub hit_map: HitMap<HarborAction>,
    pub dragging_master: bool,
    pub dragging_pid: Option<u32>,
    pub last_master_slider: Option<Rect>,
    pub last_session_sliders: Vec<(u32, Rect)>,
    pub last_launcher_rows: Vec<(usize, Rect)>,
    slot_anims: HashMap<String, SlotAnim>,
    last_slot_hits: Vec<SlotHit>,
    unpinned_order: Vec<String>,
    pressed_key: Option<String>,
    pub launcher_trigger_x: f32,
    pub phone_trigger_x: f32,
    pub audio_trigger_x: f32,
    pub panel_origin_x: f32,
    pub context_menu: Option<ContextMenuState>,
    pub settings_tab: SettingsTab,
    pub settings_scroll: f32,
    pub settings_max_scroll: f32,
    pub agy_quick_scroll: f32,
    pub agy_quick_max_scroll: f32,
    pub active_settings_field: Option<SettingsField>,
    pub weather_city_input: String,
    pub calendar_url_input: String,
    pub discord_client_id_input: String,
    pub discord_secret_input: String,
    // Chained tooltip state (180ms initial delay, 0ms instant slide between adjacent items)
    tooltip_target_text: Option<(String, f32, f32)>,
    tooltip_active_text: String,
    tooltip_hover_since: Option<Instant>,
    tooltip_shown: bool,
    tooltip_alpha: Spring,
    tooltip_x: Spring,
    tooltip_y: Spring,
    tooltip_w: Spring,
    pub last_dock_rect: Rect,
    pub last_panel_rect: Option<Rect>,
    pub last_dock_w: f32,
    pub last_dock_h: f32,
    pub last_win_h: f32,
    last_hover_at: Option<Instant>,
    was_hidden: bool,
}

impl HarborView {
    pub fn new(preset: &str) -> Self {
        let cfg = SpringConfig::from_preset(preset);
        Self {
            panel: HarborPanel::None,
            render_panel: HarborPanel::None,
            query: String::new(),
            selected_idx: 0,
            launcher_scroll: 0,
            search_results: Vec::new(),
            pending_power_confirm: None,
            hover_action: None,
            panel_progress: Spring::new(0.0, cfg),
            dock_y_offset: Spring::new(0.0, cfg),
            dock_w_anim: Spring::new(420.0, cfg),
            dock_w_initialized: false,
            dock_slots_initialized: false,
            selection_y: Spring::new(0.0, SpringConfig::snappy()),
            theme_light_t: Spring::new(0.0, SpringConfig::apple_quiet()),
            theme_initialized: false,
            settings_tab_x: Spring::new(0.0, SpringConfig::snappy()),
            theme_seg_x: Spring::new(0.0, SpringConfig::snappy()),
            spring_seg_x: Spring::new(1.0, SpringConfig::snappy()),
            icon_seg_x: Spring::new(1.0, SpringConfig::snappy()),
            switch_anims: HashMap::new(),
            launcher_scroll_at: None,
            launcher_sb_alpha: Spring::new(0.0, SpringConfig::apple_quiet()),
            settings_scroll_at: None,
            settings_sb_alpha: Spring::new(0.0, SpringConfig::apple_quiet()),
            hit_map: HitMap::new(),
            dragging_master: false,
            dragging_pid: None,
            last_master_slider: None,
            last_session_sliders: Vec::new(),
            last_launcher_rows: Vec::new(),
            slot_anims: HashMap::new(),
            last_slot_hits: Vec::new(),
            unpinned_order: Vec::new(),
            pressed_key: None,
            launcher_trigger_x: HARBOR_WIN_W * 0.5,
            phone_trigger_x: HARBOR_WIN_W * 0.5,
            audio_trigger_x: HARBOR_WIN_W * 0.5,
            panel_origin_x: HARBOR_WIN_W * 0.5,
            context_menu: None,
            settings_tab: SettingsTab::General,
            settings_scroll: 0.0,
            settings_max_scroll: 0.0,
            agy_quick_scroll: 0.0,
            agy_quick_max_scroll: 0.0,
            active_settings_field: None,
            weather_city_input: String::new(),
            calendar_url_input: String::new(),
            discord_client_id_input: String::new(),
            discord_secret_input: String::new(),
            tooltip_target_text: None,
            tooltip_active_text: String::new(),
            tooltip_hover_since: None,
            tooltip_shown: false,
            tooltip_alpha: Spring::new(0.0, SpringConfig::snappy()),
            tooltip_x: Spring::new(HARBOR_WIN_W * 0.5, SpringConfig::snappy()),
            tooltip_y: Spring::new(HARBOR_WIN_H - 96.0, SpringConfig::snappy()),
            tooltip_w: Spring::new(72.0, SpringConfig::snappy()),
            last_dock_rect: Rect::new((HARBOR_WIN_W - 420.0) * 0.5, HARBOR_WIN_H - 70.0, 420.0, 56.0),
            last_panel_rect: None,
            last_dock_w: 420.0,
            last_dock_h: 56.0,
            last_win_h: HARBOR_WIN_H,
            last_hover_at: None,
            was_hidden: false,
        }
    }

    pub fn is_fully_hidden(&self) -> bool {
        self.dock_y_offset.target >= 88.0
            && self.dock_y_offset.value >= 86.0
            && self.panel == HarborPanel::None
            && self.panel_progress.value <= 0.01
    }

    pub fn wants_peek(&self, snap: &AppSnapshot, cursor: Option<Point>) -> bool {
        if snap.config.auto_hide_fullscreen && snap.harbor_hide_mode == HideMode::Fullscreen {
            return false;
        }
        let half_w = self.last_dock_w * 0.5 + 24.0;
        let cx = HARBOR_WIN_W * 0.5;
        let win_h = self.last_win_h.max(12.0);
        cursor
            .map(|p| {
                p.y >= win_h - 8.0
                    && p.y <= win_h + 4.0
                    && (p.x - cx).abs() <= half_w
            })
            .unwrap_or(false)
    }

    pub fn tooltip_pending_ready(&self) -> bool {
        self.panel == HarborPanel::None
            && !self.tooltip_shown
            && self
                .tooltip_hover_since
                .map(|t| t.elapsed() >= Duration::from_millis(180))
                .unwrap_or(false)
    }

    pub fn theme(&self) -> ThemePalette {
        ThemePalette::lerp_dark_light(self.theme_light_t.value)
    }

    pub fn touch_switch(&mut self, key: &'static str, on: bool) -> f32 {
        let target = if on { 1.0 } else { 0.0 };
        let sp = self
            .switch_anims
            .entry(key)
            .or_insert_with(|| Spring::new(target, SpringConfig::snappy()));
        sp.set_target(target);
        sp.value
    }

    pub fn trigger_launch_bounce(&mut self, path: &str) {
        let norm = path.trim().to_ascii_lowercase();
        for (k, anim) in self.slot_anims.iter_mut() {
            if k.ends_with(&norm) || self.last_slot_hits.iter().any(|s| s.key == *k && s.path.eq_ignore_ascii_case(path)) {
                anim.bounce_y.velocity = -155.0;
                anim.bounce_y.set_target(0.0);
                break;
            }
        }
    }

    pub fn set_panel_origin(&mut self, panel: HarborPanel) {
        self.panel_origin_x = match panel {
            HarborPanel::Audio => self.audio_trigger_x,
            HarborPanel::PhoneLink => self.phone_trigger_x,
            HarborPanel::Launcher | HarborPanel::Settings => self.launcher_trigger_x,
            HarborPanel::None => self.last_dock_rect.center_x(),
        };
    }

    pub fn mark_launcher_scrolled(&mut self) {
        self.launcher_scroll_at = Some(Instant::now());
        self.launcher_sb_alpha.set_target(1.0);
    }

    pub fn mark_settings_scrolled(&mut self) {
        self.settings_scroll_at = Some(Instant::now());
        self.settings_sb_alpha.set_target(1.0);
    }

    pub fn scrollbar_needs_fade(&self) -> bool {
        let l_due = self.launcher_sb_alpha.target > 0.5
            && self
                .launcher_scroll_at
                .map(|t| t.elapsed() >= Duration::from_millis(1100))
                .unwrap_or(true);
        let s_due = self.settings_sb_alpha.target > 0.5
            && self
                .settings_scroll_at
                .map(|t| t.elapsed() >= Duration::from_millis(1100))
                .unwrap_or(true);
        l_due || s_due
    }

    pub fn is_animating(&self) -> bool {
        !self.panel_progress.is_settled_eps(0.004)
            || !self.dock_y_offset.is_settled_eps(0.1)
            || !self.dock_w_anim.is_settled_eps(0.25)
            || !self.selection_y.is_settled_eps(0.1)
            || !self.theme_light_t.is_settled_eps(0.003)
            || !self.settings_tab_x.is_settled_eps(0.003)
            || !self.theme_seg_x.is_settled_eps(0.003)
            || !self.spring_seg_x.is_settled_eps(0.003)
            || !self.icon_seg_x.is_settled_eps(0.003)
            || !self.launcher_sb_alpha.is_settled_eps(0.005)
            || !self.settings_sb_alpha.is_settled_eps(0.005)
            || !self.tooltip_alpha.is_settled_eps(0.005)
            || !self.tooltip_x.is_settled_eps(0.1)
            || !self.tooltip_y.is_settled_eps(0.1)
            || !self.tooltip_w.is_settled_eps(0.1)
            || self.switch_anims.values().any(|s| !s.is_settled_eps(0.004))
            || self.slot_anims.values().any(|s| s.is_animating())
    }

    /// Toggles the native Power Launcher.
    /// `instant = true` (keyboard `Win`/`Alt+Space`) snaps open at **0 ms** (Raycast principle).
    pub fn toggle_launcher(&mut self, snap: &AppSnapshot, instant: bool) -> bool {
        if self.panel == HarborPanel::Launcher {
            if instant {
                self.panel = HarborPanel::None;
                self.render_panel = HarborPanel::None;
                self.panel_progress.snap(0.0);
            } else {
                self.panel_progress.set_config(SpringConfig::apple_exit());
                self.panel = HarborPanel::None;
            }
            false
        } else {
            self.panel = HarborPanel::Launcher;
            self.render_panel = HarborPanel::Launcher;
            self.set_panel_origin(HarborPanel::Launcher);
            self.query.clear();
            self.selected_idx = 0;
            self.launcher_scroll = 0;
            self.agy_quick_scroll = 0.0;
            self.agy_quick_max_scroll = 0.0;
            self.selection_y.snap(0.0);
            self.refresh_search(snap);
            if instant {
                self.panel_progress.snap(1.0);
            } else {
                self.panel_progress
                    .set_config(SpringConfig::from_preset(&snap.config.spring_preset));
                self.panel_progress.set_target(1.0);
            }
            true
        }
    }

    pub fn is_agy_query(&self) -> bool {
        let q = self.query.trim_start();
        q.starts_with('?') || q.to_ascii_lowercase().starts_with("agy ")
    }

    pub fn agy_prompt_from_query(&self) -> Option<String> {
        let q = self.query.trim();
        if let Some(rest) = q.strip_prefix('?') {
            let p = rest.trim();
            return (!p.is_empty()).then(|| p.to_string());
        }
        if q.len() > 4 && q[..4].eq_ignore_ascii_case("agy ") {
            let p = q[4..].trim();
            return (!p.is_empty()).then(|| p.to_string());
        }
        None
    }

    pub fn open_settings(&mut self, snap: &AppSnapshot) {
        self.panel = HarborPanel::Settings;
        self.render_panel = HarborPanel::Settings;
        self.set_panel_origin(HarborPanel::Settings);
        self.context_menu = None;
        self.settings_scroll = 0.0;
        self.settings_tab_x.snap(match self.settings_tab {
            SettingsTab::General => 0.0,
            SettingsTab::Harbor => 1.0,
            SettingsTab::Zenith => 2.0,
        });
        self.theme_seg_x.snap(match snap.config.theme_mode.as_str() {
            "dark" => 1.0,
            "light" => 2.0,
            _ => 0.0,
        });
        self.spring_seg_x.snap(match snap.config.spring_preset.as_str() {
            "suave" => 0.0,
            "extremo" => 2.0,
            _ => 1.0,
        });
        self.icon_seg_x.snap(match snap.config.icon_size.as_str() {
            "compacto" => 0.0,
            "amplio" => 2.0,
            _ => 1.0,
        });
        self.weather_city_input = snap.config.weather_city.clone();
        self.discord_client_id_input = snap.config.discord_client_id.clone();
        self.active_settings_field = None;
        self.panel_progress
            .set_config(SpringConfig::from_preset(&snap.config.spring_preset));
        self.panel_progress.set_target(1.0);
    }

    pub fn handle_right_up(&mut self, p: Point) -> bool {
        let prev_h = self.last_win_h.max(12.0);
        let y_from_bottom = prev_h - p.y;
        for sh in &self.last_slot_hits {
            if sh.rect.contains(p) {
                self.context_menu = Some(ContextMenuState {
                    x: p.x.clamp(12.0, HARBOR_WIN_W - 210.0),
                    // Store Y relative to the expanded HARBOR_WIN_H canvas so resizing up keeps it anchored
                    y: (HARBOR_WIN_H - y_from_bottom - 170.0).max(12.0),
                    hwnd: sh.hwnd,
                    pid: sh.pid,
                    path: sh.path.clone(),
                    is_pinned: sh.is_pinned,
                    label: sh.label.clone(),
                });
                return true;
            }
        }
        false
    }

    pub fn find_slot_pid_at(&self, p: Point) -> Option<u32> {
        self.last_slot_hits
            .iter()
            .find(|sh| sh.rect.contains(p))
            .and_then(|sh| sh.pid)
    }

    pub fn close_panel(&mut self) {
        self.panel_progress.set_config(SpringConfig::apple_exit());
        self.panel = HarborPanel::None;
        self.context_menu = None;
        self.active_settings_field = None;
        self.pending_power_confirm = None;
        self.dragging_master = false;
        self.dragging_pid = None;
    }

    pub fn refresh_search(&mut self, snap: &AppSnapshot) {
        self.search_results = build_search_results(
            &self.query,
            &snap.windows,
            &snap.installed_apps,
            &snap.config.frecency,
            250,
        );
        if self.selected_idx >= self.search_results.len() {
            self.selected_idx = 0;
        }
        let max_scroll = self.search_results.len().saturating_sub(LAUNCHER_VISIBLE_ROWS);
        self.launcher_scroll = self.launcher_scroll.min(max_scroll);
    }

    pub fn handle_char(&mut self, ch: char, snap: &AppSnapshot) {
        if self.panel == HarborPanel::Settings {
            if let Some(field) = self.active_settings_field {
                let target = match field {
                    SettingsField::WeatherCity => &mut self.weather_city_input,
                    SettingsField::CalendarUrl => &mut self.calendar_url_input,
                    SettingsField::DiscordClientId => &mut self.discord_client_id_input,
                    SettingsField::DiscordSecret => &mut self.discord_secret_input,
                };
                if ch == '\x08' {
                    target.pop();
                } else if !ch.is_control() && target.len() < 240 {
                    target.push(ch);
                }
            }
            return;
        }
        if self.panel != HarborPanel::Launcher {
            return;
        }
        if ch == '\x08' {
            self.query.pop();
            self.selected_idx = 0;
            self.launcher_scroll = 0;
            self.agy_quick_scroll = 0.0;
            self.refresh_search(snap);
        } else if !ch.is_control() && self.query.len() < 120 {
            self.query.push(ch);
            self.selected_idx = 0;
            self.launcher_scroll = 0;
            self.agy_quick_scroll = 0.0;
            self.refresh_search(snap);
        }
    }

    pub fn move_selection(&mut self, delta: isize) {
        let len = self.search_results.len();
        if len == 0 {
            return;
        }
        let cur = self.selected_idx as isize;
        self.selected_idx = (cur + delta).rem_euclid(len as isize) as usize;
        if self.selected_idx < self.launcher_scroll {
            self.launcher_scroll = self.selected_idx;
        } else if self.selected_idx >= self.launcher_scroll + LAUNCHER_VISIBLE_ROWS {
            self.launcher_scroll = self.selected_idx + 1 - LAUNCHER_VISIBLE_ROWS;
        }
    }

    pub fn handle_wheel(&mut self, delta: f32) -> bool {
        if self.panel == HarborPanel::Settings && self.settings_max_scroll > 0.0 {
            let next = (self.settings_scroll - delta * 36.0).clamp(0.0, self.settings_max_scroll);
            self.mark_settings_scrolled();
            if (next - self.settings_scroll).abs() > 0.5 {
                self.settings_scroll = next;
                return true;
            }
            return false;
        }
        if self.panel == HarborPanel::Launcher
            && self.is_agy_query()
            && self.agy_quick_max_scroll > 0.0
        {
            let next = (self.agy_quick_scroll - delta * 36.0).clamp(0.0, self.agy_quick_max_scroll);
            self.mark_launcher_scrolled();
            if (next - self.agy_quick_scroll).abs() > 0.5 {
                self.agy_quick_scroll = next;
                return true;
            }
            return false;
        }
        if self.panel != HarborPanel::Launcher {
            return false;
        }
        let len = self.search_results.len();
        if len <= LAUNCHER_VISIBLE_ROWS {
            return false;
        }
        let max_scroll = len - LAUNCHER_VISIBLE_ROWS;
        let step = if delta > 0.0 { -2isize } else { 2isize };
        let next = (self.launcher_scroll as isize + step).clamp(0, max_scroll as isize) as usize;
        self.mark_launcher_scrolled();
        if next != self.launcher_scroll {
            self.launcher_scroll = next;
            if self.selected_idx < self.launcher_scroll {
                self.selected_idx = self.launcher_scroll;
            } else if self.selected_idx >= self.launcher_scroll + LAUNCHER_VISIBLE_ROWS {
                self.selected_idx = self.launcher_scroll + LAUNCHER_VISIBLE_ROWS - 1;
            }
            return true;
        }
        false
    }

    pub fn tick(&mut self, dt: f32, snap: &AppSnapshot, cursor: Option<Point>) {
        let dt = dt.clamp(0.001, 0.05);
        let at_bottom_edge = self.wants_peek(snap, cursor);
        let over_ui = !self.is_fully_hidden()
            && cursor
                .map(|p| {
                    self.last_dock_rect.expand(12.0).contains(p)
                        || self
                            .last_panel_rect
                            .map(|r| r.expand(6.0).contains(p))
                            .unwrap_or(false)
                })
                .unwrap_or(false);
        if at_bottom_edge
            || over_ui
            || self.panel != HarborPanel::None
            || self.dragging_master
            || self.dragging_pid.is_some()
        {
            self.last_hover_at = Some(Instant::now());
        }
        let within_grace = self
            .last_hover_at
            .map(|t| t.elapsed() < Duration::from_millis(540))
            .unwrap_or(false);

        let hide_dock = if snap.config.auto_hide_fullscreen
            && snap.harbor_hide_mode == HideMode::Fullscreen
        {
            if self.panel != HarborPanel::None {
                self.close_panel();
            }
            true
        } else if snap.config.smart_auto_hide
            && (snap.harbor_hide_mode == HideMode::Maximized || snap.harbor_overlapped)
        {
            self.panel == HarborPanel::None && !at_bottom_edge && !within_grace
        } else {
            false
        };

        if hide_dock != self.was_hidden {
            self.dock_y_offset.set_config(if hide_dock {
                SpringConfig::apple_exit()
            } else {
                SpringConfig::from_preset(&snap.config.spring_preset)
            });
            self.was_hidden = hide_dock;
        }

        if self.panel == HarborPanel::None {
            self.panel_progress.set_config(SpringConfig::apple_exit());
            self.panel_progress.set_target(0.0);
            if self.panel_progress.value <= 0.02 {
                self.render_panel = HarborPanel::None;
            }
        } else {
            self.render_panel = self.panel;
            if self.panel_progress.target < 0.99 {
                self.panel_progress
                    .set_config(SpringConfig::from_preset(&snap.config.spring_preset));
                self.panel_progress.set_target(1.0);
            }
        }
        self.dock_y_offset.set_target(if hide_dock { 96.0 } else { 0.0 });
        self.panel_progress.step(dt);
        self.dock_y_offset.step(dt);
        self.dock_w_anim
            .set_config(SpringConfig::from_preset(&snap.config.spring_preset));
        self.dock_w_anim.step(dt);

        // Clear expired 2-click power confirmation automatically
        if let Some((_, at)) = self.pending_power_confirm
            && at.elapsed() >= Duration::from_secs(4)
        {
            self.pending_power_confirm = None;
        }
        // Smooth theme crossfade (open-ui ref 1463945321)
        let theme_target = if snap.resolve_is_light() { 1.0 } else { 0.0 };
        if !self.theme_initialized {
            self.theme_light_t.snap(theme_target);
            self.theme_initialized = true;
        } else {
            self.theme_light_t.set_target(theme_target);
            self.theme_light_t.step(dt);
        }

        // Gliding segmented control pills (open-ui ref 1188853640)
        self.settings_tab_x.set_target(match self.settings_tab {
            SettingsTab::General => 0.0,
            SettingsTab::Harbor => 1.0,
            SettingsTab::Zenith => 2.0,
        });
        self.theme_seg_x.set_target(match snap.config.theme_mode.as_str() {
            "dark" => 1.0,
            "light" => 2.0,
            _ => 0.0,
        });
        self.spring_seg_x.set_target(match snap.config.spring_preset.as_str() {
            "suave" => 0.0,
            "extremo" => 2.0,
            _ => 1.0,
        });
        self.icon_seg_x.set_target(match snap.config.icon_size.as_str() {
            "compacto" => 0.0,
            "amplio" => 2.0,
            _ => 1.0,
        });
        self.settings_tab_x.step(dt);
        self.theme_seg_x.step(dt);
        self.spring_seg_x.step(dt);
        self.icon_seg_x.step(dt);

        // Animated iOS/macOS switches
        for sp in self.switch_anims.values_mut() {
            sp.step(dt);
        }

        // Auto-hiding scrollbars (fade out 1.1s after last scroll unless cursor hugs edge)
        let near_panel_edge = cursor
            .zip(self.last_panel_rect)
            .map(|(c, pr)| pr.contains(c) && c.x >= pr.right() - 22.0)
            .unwrap_or(false);
        let l_keep = (self.panel == HarborPanel::Launcher && near_panel_edge)
            || self
                .launcher_scroll_at
                .map(|t| t.elapsed() < Duration::from_millis(1100))
                .unwrap_or(false);
        let s_keep = (self.panel == HarborPanel::Settings && near_panel_edge)
            || self
                .settings_scroll_at
                .map(|t| t.elapsed() < Duration::from_millis(1100))
                .unwrap_or(false);
        self.launcher_sb_alpha
            .set_target(if self.panel == HarborPanel::Launcher && l_keep { 1.0 } else { 0.0 });
        self.settings_sb_alpha
            .set_target(if self.panel == HarborPanel::Settings && s_keep { 1.0 } else { 0.0 });
        self.launcher_sb_alpha.step(dt);
        self.settings_sb_alpha.step(dt);

        // Gliding Launcher selection highlight (relative to current scroll offset)
        let vis_sel = self.selected_idx.saturating_sub(self.launcher_scroll);
        self.selection_y
            .set_target(vis_sel as f32 * (LAUNCHER_ROW_H + LAUNCHER_ROW_GAP));
        self.selection_y.step(dt);

        // Step per-icon magnetic & Fluent indicator springs
        for anim in self.slot_anims.values_mut() {
            anim.scale.step(dt);
            anim.lift.step(dt);
            anim.press.step(dt);
            anim.enter.step(dt);
            anim.indicator_w.step(dt);
            anim.focus_t.step(dt);
            anim.bounce_y.step(dt);
        }

        // Chained tooltip state machine (180 ms first open, 0 ms instant switch between items)
        let now = Instant::now();
        if self.panel != HarborPanel::None {
            self.tooltip_target_text = None;
            self.tooltip_hover_since = None;
            self.tooltip_shown = false;
        }
        match &self.tooltip_target_text {
            Some((text, cx, by)) => {
                let desired_w = (text.chars().count() as f32 * 6.6 + 20.0).clamp(52.0, 220.0);
                if self.tooltip_shown {
                    // Already open -> instant text switch, smooth horizontal slide
                    self.tooltip_active_text = text.clone();
                    self.tooltip_x.set_target(*cx);
                    self.tooltip_y.set_target(*by);
                    self.tooltip_w.set_target(desired_w);
                    self.tooltip_alpha.set_target(1.0);
                } else {
                    let started = *self.tooltip_hover_since.get_or_insert(now);
                    if now.duration_since(started) >= Duration::from_millis(180) {
                        self.tooltip_shown = true;
                        self.tooltip_active_text = text.clone();
                        self.tooltip_x.snap(*cx);
                        self.tooltip_y.snap(*by);
                        self.tooltip_w.snap(desired_w);
                        self.tooltip_alpha.set_target(1.0);
                    }
                }
            }
            None => {
                self.tooltip_hover_since = None;
                self.tooltip_shown = false;
                self.tooltip_alpha.set_target(0.0);
            }
        }
        self.tooltip_alpha.step(dt);
        self.tooltip_x.step(dt);
        self.tooltip_y.step(dt);
        self.tooltip_w.step(dt);
    }

    pub fn handle_move(&mut self, p: Point) -> Option<(Option<u32>, u32)> {
        if self.dragging_master
            && let Some(rect) = self.last_master_slider
        {
            let frac = ((p.x - rect.x) / rect.w.max(1.0)).clamp(0.0, 1.0);
            return Some((None, (frac * 100.0).round() as u32));
        }
        if let Some(pid) = self.dragging_pid
            && let Some((_, rect)) = self.last_session_sliders.iter().find(|(id, _)| *id == pid)
        {
            let frac = ((p.x - rect.x) / rect.w.max(1.0)).clamp(0.0, 1.0);
            return Some((Some(pid), (frac * 100.0).round() as u32));
        }
        if self.panel == HarborPanel::Launcher {
            for &(idx, r) in &self.last_launcher_rows {
                if r.contains(p) {
                    self.selected_idx = idx;
                    break;
                }
            }
        }
        self.hover_action = self.hit_map.hit_test(p).cloned();
        None
    }

    pub fn handle_up(&mut self) {
        self.dragging_master = false;
        self.dragging_pid = None;
        self.pressed_key = None;
    }

    pub fn handle_leave(&mut self) {
        self.hover_action = None;
        self.pressed_key = None;
        self.tooltip_target_text = None;
    }

    pub fn handle_down(&mut self, p: Point) -> Option<HarborAction> {
        let act = self.hit_map.hit_test(p).cloned();
        match &act {
            Some(HarborAction::MasterVolume(_)) => {
                self.dragging_master = true;
            }
            Some(HarborAction::SessionVolume { pid, .. }) => {
                self.dragging_pid = Some(*pid);
            }
            Some(HarborAction::DockWindow(_)) | Some(HarborAction::DockLaunch { .. }) => {
                if let Some(sh) = self.last_slot_hits.iter().find(|s| s.rect.contains(p)) {
                    self.pressed_key = Some(sh.key.clone());
                }
            }
            Some(HarborAction::ToggleLauncher) => {
                self.pressed_key = Some("util:launcher".to_string());
            }
            Some(HarborAction::ToggleAudio) => {
                self.pressed_key = Some("util:audio".to_string());
            }
            _ => {}
        }
        act
    }

    pub fn has_hit(&self, p: Point) -> bool {
        self.hit_map.contains_any(p)
    }

    fn build_dock_slots(&mut self, snap: &AppSnapshot) -> Vec<DockSlot> {
        let mut slots = Vec::new();
        let mut open_by_id: HashSet<String> = HashSet::new();
        let mut seen_pin_ids: HashSet<String> = HashSet::new();

        let pick_best_window = |predicate: &dyn Fn(&horizon_core::windows_mgr::WindowItem) -> bool| {
            snap.windows
                .iter()
                .filter(|w| predicate(w))
                .min_by_key(|w| (u8::from(!w.is_focused), u8::from(w.is_minimized)))
        };

        for p in snap.pinned.iter() {
            let pid_lower = p.id.to_ascii_lowercase();
            seen_pin_ids.insert(pid_lower.clone());
            if let Some(w) = pick_best_window(&|w| {
                w.app_id == p.id
                    || (!p.exe_path.is_empty() && w.exe_path.eq_ignore_ascii_case(&p.exe_path))
                    || (!p.launch_path.is_empty()
                        && w.launch_path.eq_ignore_ascii_case(&p.launch_path))
            }) {
                open_by_id.insert(w.app_id.clone());
                slots.push(DockSlot {
                    key: format!("pin:{}", pid_lower),
                    label: w.app_name.clone(),
                    icon_key: w.icon_key.clone(),
                    is_open: true,
                    is_focused: w.is_focused,
                    hwnd: Some(w.hwnd),
                    pid: Some(w.pid),
                    path: w.exe_path.clone(),
                    is_pinned: true,
                    action: HarborAction::DockWindow(w.hwnd),
                });
            } else {
                slots.push(DockSlot {
                    key: format!("pin:{}", pid_lower),
                    label: p.name.clone(),
                    icon_key: p.icon_key.clone(),
                    is_open: false,
                    is_focused: false,
                    hwnd: None,
                    pid: None,
                    path: p.launch_path.clone(),
                    is_pinned: true,
                    action: HarborAction::DockLaunch {
                        path: p.launch_path.clone(),
                    },
                });
            }
        }

        // Custom user pins saved via right-click context menu
        for raw_path in &snap.config.custom_pins {
            let norm = raw_path.trim().to_ascii_lowercase();
            if norm.is_empty() || !seen_pin_ids.insert(norm.clone()) {
                continue;
            }
            if let Some(w) = pick_best_window(&|w| {
                w.app_id == norm
                    || w.exe_path.eq_ignore_ascii_case(raw_path)
                    || w.launch_path.eq_ignore_ascii_case(raw_path)
            }) {
                open_by_id.insert(w.app_id.clone());
                slots.push(DockSlot {
                    key: format!("cpin:{}", norm),
                    label: w.app_name.clone(),
                    icon_key: w.icon_key.clone(),
                    is_open: true,
                    is_focused: w.is_focused,
                    hwnd: Some(w.hwnd),
                    pid: Some(w.pid),
                    path: w.exe_path.clone(),
                    is_pinned: true,
                    action: HarborAction::DockWindow(w.hwnd),
                });
            } else {
                let label = std::path::Path::new(raw_path)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .filter(|s| !s.is_empty())
                    .unwrap_or("App")
                    .to_string();
                slots.push(DockSlot {
                    key: format!("cpin:{}", norm),
                    label,
                    icon_key: norm,
                    is_open: false,
                    is_focused: false,
                    hwnd: None,
                    pid: None,
                    path: raw_path.clone(),
                    is_pinned: true,
                    action: HarborAction::DockLaunch {
                        path: raw_path.clone(),
                    },
                });
            }
        }

        // Keep stable insertion order for unpinned open apps so minimizing/focusing never reorders icons
        let mut unpinned_map: HashMap<String, &horizon_core::windows_mgr::WindowItem> =
            HashMap::new();
        for w in snap.windows.iter() {
            if open_by_id.contains(&w.app_id) {
                continue;
            }
            let replace = match unpinned_map.get(&w.app_id) {
                None => true,
                Some(prev) => {
                    (u8::from(!w.is_focused), u8::from(w.is_minimized))
                        < (u8::from(!prev.is_focused), u8::from(prev.is_minimized))
                }
            };
            if replace {
                unpinned_map.insert(w.app_id.clone(), w);
            }
        }

        self.unpinned_order.retain(|id| unpinned_map.contains_key(id));
        for w in snap.windows.iter() {
            if unpinned_map.contains_key(&w.app_id) && !self.unpinned_order.contains(&w.app_id) {
                self.unpinned_order.push(w.app_id.clone());
            }
        }

        for app_id in &self.unpinned_order {
            if let Some(w) = unpinned_map.get(app_id) {
                slots.push(DockSlot {
                    key: format!("app:{}", w.app_id),
                    label: w.app_name.clone(),
                    icon_key: w.icon_key.clone(),
                    is_open: true,
                    is_focused: w.is_focused,
                    hwnd: Some(w.hwnd),
                    pid: Some(w.pid),
                    path: w.exe_path.clone(),
                    is_pinned: false,
                    action: HarborAction::DockWindow(w.hwnd),
                });
            }
        }

        slots
    }

    pub fn volume_icon(muted: bool, vol: u32) -> VectorIcon {
        if muted || vol == 0 {
            VectorIcon::VolumeMute
        } else if vol < 45 {
            VectorIcon::VolumeLow
        } else {
            VectorIcon::VolumeHigh
        }
    }

    pub fn render(&mut self, gpu: &mut GpuSurface, snap: &AppSnapshot, cursor: Option<Point>) {
        self.hit_map.clear();
        self.last_master_slider = None;
        self.last_session_sliders.clear();
        self.last_launcher_rows.clear();
        self.last_slot_hits.clear();
        self.last_panel_rect = None;
        self.tooltip_target_text = None;

        let (win_w, win_h) = gpu.logical_size();
        self.last_win_h = win_h;
        let t = self.theme();
        gpu.set_frame_context(t, cursor, snap.config.real_backdrop_blur);
        let accent = snap.accent.rgb;
        let slots = self.build_dock_slots(snap);
        let slot_count = slots.len();

        let (base_item, dock_h) = match snap.config.icon_size.as_str() {
            "compacto" => (36.0, 48.0),
            "amplio" => (48.0, 64.0),
            _ => (42.0, 56.0),
        };
        let show_phone = snap.config.show_phone_link && snap.phone_state.available;
        let util_count = if show_phone { 2 } else { 1 };
        let gap = 6.0;
        let pad_x = 8.0;
        let dock_r = 19.0;
        let item_r = nested_radius(dock_r, (dock_h - base_item) * 0.5);
        let sep_w = if slot_count > 0 { 16.0 } else { 0.0 };
        let status_w = 96.0 + if snap.config.show_dnd_control { 26.0 } else { 0.0 };

        let left_area_w = util_count as f32 * base_item + (util_count - 1) as f32 * gap;
        let max_dock_w = win_w - 24.0;
        let fixed_w = pad_x * 2.0 + left_area_w + sep_w + status_w;
        let avail_slots_w = (max_dock_w - fixed_w).max(40.0);
        let slot_item = if slot_count > 0 {
            ((avail_slots_w - (slot_count.saturating_sub(1) as f32 * gap)) / slot_count as f32)
                .clamp(28.0, base_item)
        } else {
            base_item
        };
        let slots_total_w = if slot_count > 0 {
            slot_count as f32 * slot_item + slot_count.saturating_sub(1) as f32 * gap
        } else {
            0.0
        };

        let target_dock_w = (fixed_w + slots_total_w).min(max_dock_w);
        if !self.dock_w_initialized {
            self.dock_w_anim.snap(target_dock_w);
            self.dock_w_initialized = true;
        } else {
            self.dock_w_anim.set_target(target_dock_w);
        }
        let dock_w = self.dock_w_anim.value.clamp(fixed_w.min(max_dock_w), max_dock_w);
        let dock_x = (win_w - dock_w) * 0.5;
        let dock_y = win_h - dock_h - 14.0 + self.dock_y_offset.value;
        let dock_rect = Rect::new(dock_x, dock_y, dock_w, dock_h);
        self.last_dock_rect = dock_rect;
        self.last_dock_w = target_dock_w;
        self.last_dock_h = dock_h;

        // Compute trigger X positions beforehand so popovers morph from exact origin button
        let util_widths = vec![base_item; util_count];
        let left_rects = compute_row_rects(
            Rect::new(dock_rect.x + pad_x, dock_rect.y, left_area_w, dock_rect.h),
            &util_widths,
            base_item,
            gap,
        );
        self.launcher_trigger_x = left_rects[0].center_x();
        if let Some(pr) = left_rects.get(1) {
            self.phone_trigger_x = pr.center_x();
        }
        let status_x = dock_rect.right() - status_w;
        let vol_btn_r = Rect::new(status_x + 6.0, dock_rect.center_y() - 15.0, 30.0, 30.0);
        self.audio_trigger_x = vol_btn_r.center_x();

        // Render morphed panel above dock (keeps render_panel visible while closing spring settles)
        let prog = self.panel_progress.value.clamp(0.0, 1.0);
        if prog > 0.02 && self.render_panel != HarborPanel::None {
            match self.render_panel {
                HarborPanel::Launcher => render_launcher(self, gpu, snap, dock_rect, prog, cursor),
                HarborPanel::Audio => render_audio(self, gpu, snap, dock_rect, prog, cursor),
                HarborPanel::PhoneLink => render_phone_link(self, gpu, snap, dock_rect, prog, cursor),
                HarborPanel::Settings => render_settings(self, gpu, snap, dock_rect, prog, cursor),
                HarborPanel::None => {}
            }
        }

        if dock_y >= win_h {
            return;
        }

        // Quiet Apple HIG + MUJI frosted glass dock bar
        gpu.draw_glass_panel(dock_rect, dock_r, snap.config.glass_opacity, accent, 0.0);
        self.hit_map.push(dock_rect, HarborAction::DockBg);

        let mut utils = vec![(
            "util:launcher",
            VectorIcon::LauncherGrid,
            "Launcher",
            HarborAction::ToggleLauncher,
            self.panel == HarborPanel::Launcher,
        )];
        if show_phone {
            utils.push((
                "util:phone",
                VectorIcon::Phone,
                "Móvil",
                HarborAction::TogglePhoneLink,
                self.panel == HarborPanel::PhoneLink,
            ));
        }

        for (i, rect) in left_rects.iter().enumerate() {
            let (key, icon, label, action, active) = &utils[i];
            let anim = self
                .slot_anims
                .entry((*key).to_string())
                .or_insert_with(|| SlotAnim::new(1.0));
            let is_pressed = self.pressed_key.as_deref() == Some(*key);
            anim.press.set_target(if is_pressed { 0.94 } else { 1.0 });

            let hovered = cursor.map(|c| rect.contains(c)).unwrap_or(false);
            let sc = anim.press.value;
            let draw_r = Rect::new(
                rect.center_x() - rect.w * 0.5 * sc,
                rect.center_y() - rect.h * 0.5 * sc,
                rect.w * sc,
                rect.h * sc,
            );
            let bg = if *active {
                t.surface_active
            } else if hovered {
                t.surface_hover
            } else {
                Color::TRANSPARENT
            };
            if bg.a > 0.0 {
                gpu.fill_rounded_rect(draw_r, item_r, bg);
            }
            let icon_col = if *active || hovered {
                t.text_primary
            } else {
                t.text_secondary
            };
            draw_vector_icon(gpu, *icon, draw_r.inset(11.0), icon_col);
            if hovered {
                self.tooltip_target_text =
                    Some(((*label).to_string(), rect.center_x(), dock_rect.y - 10.0));
            }
            self.hit_map.push(*rect, action.clone());
        }

        // Single hairline divider
        let mut cursor_x = dock_rect.x + pad_x + left_area_w + 8.0;
        if slot_count > 0 {
            gpu.draw_hairline_v(cursor_x, dock_rect.y + 14.0, dock_rect.bottom() - 14.0);
            cursor_x += 8.0;
        }

        // App icon slots with spring-interpolated magnetic magnification
        let slot_widths: Vec<f32> = vec![slot_item; slot_count];
        let slot_rects = compute_row_rects(
            Rect::new(cursor_x, dock_rect.y, slots_total_w, dock_rect.h),
            &slot_widths,
            slot_item,
            gap,
        );

        let mag_zone = Rect::new(
            dock_rect.x - 10.0,
            dock_rect.y - 16.0,
            dock_rect.w + 20.0,
            dock_rect.h + 22.0,
        );
        let mag_active = !self.is_fully_hidden()
            && cursor.map(|c| mag_zone.contains(c)).unwrap_or(false);

        for (i, slot) in slots.iter().enumerate() {
            let base = slot_rects[i];
            let mag = if mag_active && let Some(c) = cursor {
                let dist = (c.x - base.center_x()).abs();
                (1.0 - dist / 104.0).max(0.0)
            } else {
                0.0
            };
            let is_pressed = self.pressed_key.as_deref() == Some(slot.key.as_str());
            let initial_enter = if self.dock_slots_initialized { 0.0 } else { 1.0 };
            let anim = self
                .slot_anims
                .entry(slot.key.clone())
                .or_insert_with(|| SlotAnim::new(initial_enter));
            anim.enter.set_target(1.0);
            anim.scale.set_target(1.0 + mag * 0.22);
            anim.lift.set_target(mag * 7.0);
            anim.press.set_target(if is_pressed { 0.92 } else { 1.0 });
            anim.indicator_w.set_target(if slot.is_focused {
                14.0
            } else if slot.is_open {
                5.0
            } else {
                0.0
            });
            anim.focus_t.set_target(if slot.is_focused { 1.0 } else { 0.0 });

            let enter_sc = (0.45 + 0.55 * anim.enter.value).clamp(0.0, 1.15);
            let enter_a = anim.enter.value.clamp(0.0, 1.0);
            let sc = anim.scale.value * anim.press.value * enter_sc;
            let lift = anim.lift.value - anim.bounce_y.value;
            let sz = slot_item * sc;
            let draw_r = Rect::new(
                base.center_x() - sz * 0.5,
                base.center_y() - sz * 0.5 - lift,
                sz,
                sz,
            );
            // Hit rect covers both base slot and lifted magnified envelope
            let hit_top = draw_r.y.min(base.y);
            let hit_r = Rect::new(base.x - 2.0, hit_top, base.w + 4.0, base.bottom() - hit_top);

            let hovered = cursor.map(|c| hit_r.contains(c)).unwrap_or(false);
            if hovered {
                self.tooltip_target_text =
                    Some((slot.label.clone(), base.center_x(), dock_rect.y - 10.0 - lift));
            }

            if slot.is_focused {
                gpu.fill_rounded_rect(draw_r, item_r, t.surface_hover.with_alpha(t.surface_hover.a * enter_a));
            } else if hovered {
                gpu.fill_rounded_rect(draw_r, item_r, t.surface_subtle.with_alpha(t.surface_subtle.a * enter_a));
            }

            if let Some(bmp) = icons::get_cached_icon(&slot.icon_key) {
                gpu.draw_bgra_bitmap(&slot.icon_key, &bmp, draw_r.inset(5.0), enter_a);
            } else {
                let initial = slot
                    .label
                    .chars()
                    .next()
                    .map(|c| c.to_uppercase().to_string())
                    .unwrap_or_else(|| "A".to_string());
                gpu.fill_rounded_rect(draw_r.inset(5.0), 10.0, t.surface_active.with_alpha(t.surface_active.a * enter_a));
                gpu.draw_text(
                    &initial,
                    draw_r,
                    14.5 * sc * (slot_item / base_item),
                    t.text_primary.with_alpha(enter_a),
                    FontKind::DisplaySemiBold,
                    TextAlign::Center,
                );
            }

            let dot_w = anim.indicator_w.value.max(0.0);
            if dot_w > 0.5 {
                let dot_col = t
                    .text_muted
                    .lerp(Color::from_rgb_f32(accent, 0.96), anim.focus_t.value)
                    .with_alpha(enter_a);
                gpu.fill_rounded_rect(
                    Rect::new(base.center_x() - dot_w * 0.5, dock_rect.bottom() - 6.0, dot_w, 3.0),
                    1.5,
                    dot_col,
                );
            }

            self.hit_map.push(hit_r, slot.action.clone());
            self.last_slot_hits.push(SlotHit {
                key: slot.key.clone(),
                rect: hit_r,
                hwnd: slot.hwnd,
                pid: slot.pid,
                path: slot.path.clone(),
                is_pinned: slot.is_pinned,
                label: slot.label.clone(),
            });
        }
        self.dock_slots_initialized = true;

        // Prune stale slot animation entries to keep memory bounded
        if self.slot_anims.len() > 48 {
            let active_keys: HashSet<&str> = slots.iter().map(|s| s.key.as_str()).collect();
            self.slot_anims
                .retain(|k, _| k.starts_with("util:") || active_keys.contains(k.as_str()));
        }

        // Minimalist right-side status controls (Volume + optional DND + Battery/AC)
        gpu.draw_hairline_v(status_x, dock_rect.y + 14.0, dock_rect.bottom() - 14.0);
        let vol_active = self.panel == HarborPanel::Audio;
        let vol_hov = cursor.map(|c| vol_btn_r.contains(c)).unwrap_or(false);
        if vol_active || vol_hov {
            gpu.fill_rounded_rect(
                vol_btn_r,
                8.0,
                if vol_active { t.surface_active } else { t.surface_hover },
            );
        }
        let vol_col = if snap.audio.muted {
            Color::DANGER
        } else if vol_active || vol_hov {
            t.text_primary
        } else {
            t.text_secondary
        };
        draw_vector_icon(
            gpu,
            Self::volume_icon(snap.audio.muted, snap.audio.volume),
            vol_btn_r.inset(6.0),
            vol_col,
        );
        if vol_hov {
            let tip = if snap.audio.muted {
                "Audio (Silenciado)".to_string()
            } else {
                format!("Volumen {}%", snap.audio.volume)
            };
            self.tooltip_target_text = Some((tip, vol_btn_r.center_x(), dock_rect.y - 10.0));
        }
        self.hit_map.push(vol_btn_r, HarborAction::ToggleAudio);

        let mut chip_left = vol_btn_r.right() + 4.0;
        if snap.config.show_dnd_control {
            let dnd_r = Rect::new(chip_left, dock_rect.y + 14.0, 22.0, dock_h - 28.0);
            let dnd_hov = cursor.map(|c| dnd_r.contains(c)).unwrap_or(false);
            if dnd_hov {
                gpu.fill_rounded_rect(dnd_r, 7.0, t.surface_hover);
                self.tooltip_target_text = Some((
                    if snap.config.dnd_enabled {
                        "No molestar: ON"
                    } else {
                        "No molestar"
                    }
                    .to_string(),
                    dnd_r.center_x(),
                    dock_rect.y - 10.0,
                ));
            }
            draw_vector_icon(
                gpu,
                if snap.config.dnd_enabled {
                    VectorIcon::BellOff
                } else {
                    VectorIcon::Bell
                },
                dnd_r.inset(3.0),
                if snap.config.dnd_enabled {
                    Color::WARN
                } else {
                    t.text_muted
                },
            );
            self.hit_map.push(dnd_r, HarborAction::ToggleDnd);
            chip_left += 22.0;
        }
        let chip_r = Rect::new(
            chip_left,
            dock_rect.y + 8.0,
            (dock_rect.right() - chip_left - 6.0).max(40.0),
            dock_h - 16.0,
        );
        let bat_hov = cursor.map(|c| chip_r.contains(c)).unwrap_or(false);
        if bat_hov {
            gpu.fill_rounded_rect(chip_r, 9.0, t.surface_hover);
            let tip = if snap.power.has_battery {
                format!(
                    "Batería {}%{}",
                    snap.power.percent,
                    if snap.power.charging { " · Cargando" } else { "" }
                )
            } else {
                "Energía AC".to_string()
            };
            self.tooltip_target_text = Some((tip, chip_r.center_x(), dock_rect.y - 10.0));
        }

        if snap.power.has_battery {
            draw_vector_icon(
                gpu,
                VectorIcon::Battery {
                    percent: snap.power.percent,
                    charging: snap.power.charging,
                },
                Rect::new(chip_r.center_x() - 18.0, chip_r.center_y() - 7.0, 14.0, 14.0),
                t.text_secondary,
            );
            gpu.draw_text(
                &format!("{}%", snap.power.percent),
                Rect::new(chip_r.center_x() - 2.0, chip_r.y, 30.0, chip_r.h),
                10.5,
                t.text_primary,
                FontKind::Mono,
                TextAlign::Left,
            );
        } else {
            gpu.draw_text(
                "AC",
                chip_r,
                10.5,
                t.text_secondary,
                FontKind::Mono,
                TextAlign::Center,
            );
        }
        self.hit_map.push(chip_r, HarborAction::OpenPowerSettings);

        // Chained sliding tooltip pill (respects show_hover_labels setting)
        let ta = self.tooltip_alpha.value.clamp(0.0, 1.0);
        if snap.config.show_hover_labels
            && ta > 0.02
            && !self.tooltip_active_text.is_empty()
            && self.panel == HarborPanel::None
            && self.context_menu.is_none()
        {
            let tw = self.tooltip_w.value;
            let cx = self.tooltip_x.value;
            let by = self.tooltip_y.value + (1.0 - ta) * 4.0;
            let tr = Rect::new(cx - tw * 0.5, by - 24.0, tw, 24.0);
            gpu.fill_rounded_rect(tr, 8.0, t.glass_elevated.with_alpha(0.95 * ta));
            gpu.stroke_rounded_rect(tr, 8.0, t.glass_outer_rim.with_alpha(ta), 0.75);
            gpu.stroke_rounded_rect(tr.inset(0.5), 7.5, t.glass_rim.with_alpha(ta), 1.0);
            gpu.draw_text(
                &self.tooltip_active_text,
                tr,
                11.0,
                t.text_primary.with_alpha(ta),
                FontKind::BodyMedium,
                TextAlign::Center,
            );
        }

        // Right-click native glass context menu for dock icons
        if let Some(ref cm) = self.context_menu {
            let mut items: Vec<(&str, ContextAction, bool)> = Vec::new();
            if let Some(hwnd) = cm.hwnd {
                items.push(("Enfocar ventana", ContextAction::Focus(hwnd), false));
                items.push(("Minimizar", ContextAction::Minimize(hwnd), false));
                items.push(("Cerrar ventana", ContextAction::Close(hwnd), false));
            }
            if let Some(pid) = cm.pid {
                items.push(("Forzar cierre", ContextAction::ForceKill(pid), true));
            }
            if !cm.path.is_empty() {
                items.push(("Ejecutar como admin", ContextAction::LaunchAdmin(cm.path.clone()), false));
                if !cm.path.starts_with("shell:") {
                    items.push(("Abrir ubicación", ContextAction::OpenLocation(cm.path.clone()), false));
                }
                items.push((
                    if cm.is_pinned { "Desanclar del dock" } else { "Anclar al dock" },
                    ContextAction::TogglePin(cm.path.clone()),
                    false,
                ));
            }
            let mw = 196.0;
            let row_h = 26.0;
            let mh = 28.0 + items.len() as f32 * row_h + 8.0;
            let menu_r = Rect::new(
                cm.x.clamp(12.0, (win_w - mw - 12.0).max(12.0)),
                cm.y.clamp(12.0, (win_h - mh - 12.0).max(12.0)),
                mw,
                mh,
            );
            gpu.draw_glass_panel(menu_r, 12.0, 0.94, accent, 0.0);
            self.hit_map.push(menu_r, HarborAction::PanelBg);
            gpu.draw_text(&cm.label, Rect::new(menu_r.x + 12.0, menu_r.y + 6.0, mw - 24.0, 18.0), 10.5, t.text_muted, FontKind::BodyMedium, TextAlign::Left);
            gpu.draw_hairline_h(menu_r.x + 8.0, menu_r.right() - 8.0, menu_r.y + 25.0);
            let mut my = menu_r.y + 29.0;
            for (lbl, act, danger) in items {
                let rr = Rect::new(menu_r.x + 6.0, my, mw - 12.0, row_h);
                if cursor.map(|c| rr.contains(c)).unwrap_or(false) {
                    gpu.fill_rounded_rect(rr, 7.0, t.surface_hover);
                }
                gpu.draw_text(
                    lbl,
                    Rect::new(rr.x + 8.0, rr.y, rr.w - 16.0, rr.h),
                    11.0,
                    if danger { Color::DANGER } else { t.text_primary },
                    FontKind::Body,
                    TextAlign::Left,
                );
                self.hit_map.push(rr, HarborAction::Context(act));
                my += row_h;
            }
        }
    }
}
