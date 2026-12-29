#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(windows)]
mod harbor_view;
#[cfg(windows)]
mod state;
#[cfg(windows)]
mod zenith_tabs;
#[cfg(windows)]
mod zenith_view;

#[cfg(windows)]
fn run_windows_app() -> Result<(), String> {
    use crate::harbor_view::{HARBOR_WIN_H, HARBOR_WIN_W, HarborAction, HarborPanel, HarborView};
    use crate::state::AppSnapshot;
    use crate::zenith_view::{ZENITH_WIN_H, ZENITH_WIN_W, ZenithAction, ZenithView};
    use chrono::Timelike;
    use horizon_core::accent::get_windows_accent;
    use horizon_core::audio::{
        get_audio_state, get_power_status, set_default_audio_device, set_master_volume,
        set_session_volume, toggle_master_mute, toggle_session_mute,
    };
    use horizon_core::bluetooth::get_bluetooth_devices;
    use horizon_core::calendar::fetch_calendar_events;
    use horizon_core::hotkey::{HotkeyEvent, start_hotkey_listener};
    use horizon_core::launcher::{get_installed_apps, get_pinned_apps};
    use horizon_core::media::{ParsedLyrics, fetch_lyrics, get_media_state, media_control, media_seek};
    use horizon_core::storage::{load_config, record_launch_frecency, save_config};
    use horizon_core::system_stats::{get_system_stats, get_weather};
    use horizon_core::taskbar;
    use horizon_core::timers::{
        TimerMode, consume_external_timer_command, now_epoch_ms, play_timer_alert_sound,
    };
    use horizon_core::watchdog;
    use horizon_core::windows_mgr::{
        HideMode, detect_hide_mode, focus_or_toggle_window, get_open_windows, is_dock_overlapped,
        launch_app, toggle_show_desktop,
    };
    use horizon_ui::d2d::GpuSurface;
    use horizon_ui::tray::{
        CMD_OPEN_LAUNCHER, CMD_QUIT, CMD_RESTORE_TASKBAR, CMD_TOGGLE_HARBOR,
        CMD_TOGGLE_SMART_AUTOHIDE, CMD_TOGGLE_TASKBAR, CMD_TOGGLE_ZENITH, TrayIcon,
    };
    use horizon_ui::window::{
        OverlayWindow, WindowEvent, drain_events, enable_per_monitor_dpi_v2, is_left_mouse_down,
        primary_monitor_rect, pump_messages, register_overlay_class,
    };
    use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
    use std::sync::{Arc, Mutex, mpsc};
    use std::time::{Duration, Instant};

    if watchdog::run_if_watchdog_mode() {
        return Ok(());
    }
    if !watchdog::acquire_single_instance() {
        return Ok(());
    }

    let prev_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        taskbar::restore_native_taskbar();
        prev_hook(info);
    }));

    enable_per_monitor_dpi_v2();
    register_overlay_class("HorizonNativeOverlay")?;

    let config = load_config();
    if config.hide_native_taskbar {
        taskbar::set_hidden(true);
    }

    let (mx, my, mw, mh) = primary_monitor_rect();

    // Create top Zenith window
    let zw_px = ZENITH_WIN_W as u32;
    let zh_px = ZENITH_WIN_H as u32;
    let zx = mx + ((mw as i32 - zw_px as i32) / 2);
    let mut zenith_win =
        OverlayWindow::create("HorizonNativeOverlay", "Horizon Zenith", zx, my, zw_px, zh_px)?;
    let scale_z = zenith_win.dpi_scale;
    let zw_dpi = (ZENITH_WIN_W * scale_z) as u32;
    let zh_dpi = (ZENITH_WIN_H * scale_z) as u32;
    zenith_win.set_bounds(mx + ((mw as i32 - zw_dpi as i32) / 2), my, zw_dpi, zh_dpi);
    let mut zenith_gpu = GpuSurface::new(zenith_win.hwnd, zw_dpi, zh_dpi, scale_z)?;

    // Create bottom Harbor window
    let mut harbor_win = OverlayWindow::create(
        "HorizonNativeOverlay",
        "Horizon Harbor",
        mx,
        my,
        HARBOR_WIN_W as u32,
        HARBOR_WIN_H as u32,
    )?;
    let mut scale_h = harbor_win.dpi_scale;
    let hw_dpi = (HARBOR_WIN_W * scale_h) as u32;
    let hh_dpi = (HARBOR_WIN_H * scale_h) as u32;
    harbor_win.set_bounds(
        mx + ((mw as i32 - hw_dpi as i32) / 2),
        my + mh as i32 - hh_dpi as i32,
        hw_dpi,
        hh_dpi,
    );
    let mut harbor_gpu = GpuSurface::new(harbor_win.hwnd, hw_dpi, hh_dpi, scale_h)?;

    let tray = TrayIcon::add(harbor_win.hwnd, "Horizon Native (Zero WebView)")?;

    let initial_snap = AppSnapshot {
        config: config.clone(),
        accent: get_windows_accent(),
        pinned: Arc::new(get_pinned_apps()),
        ..Default::default()
    };
    let shared_snap = Arc::new(Mutex::new(initial_snap));

    // Generation counters & adaptive polling coordination flags
    let zenith_gen = Arc::new(AtomicU64::new(1));
    let harbor_gen = Arc::new(AtomicU64::new(1));
    let audio_open_flag = Arc::new(AtomicBool::new(false));
    let zenith_hidden_flag = Arc::new(AtomicBool::new(false));
    let dock_w_x10 = Arc::new(AtomicU32::new(4200));
    let harbor_scale_bits = Arc::new(AtomicU32::new(scale_h.to_bits()));
    let audio_refresh_notify = Arc::new(tokio::sync::Notify::new());

    // Spawn background Tokio runtime for OS polling + weather + app indexing
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;

    // Thread 1: fast hide-mode & overlap checks (250 ms), slower window enumeration (750 ms)
    let snap_win = Arc::clone(&shared_snap);
    let z_gen_win = Arc::clone(&zenith_gen);
    let h_gen_win = Arc::clone(&harbor_gen);
    let dock_w_win = Arc::clone(&dock_w_x10);
    let scale_h_win = Arc::clone(&harbor_scale_bits);
    let z_hwnd_val = zenith_win.hwnd.0 as isize;
    let h_hwnd_val = harbor_win.hwnd.0 as isize;
    rt.spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_millis(250));
        let mut step: u32 = 0;
        loop {
            tick.tick().await;
            let smart_enabled = snap_win
                .lock()
                .ok()
                .map(|g| g.config.smart_auto_hide)
                .unwrap_or(true);
            let cur_dock_w = dock_w_win.load(Ordering::Relaxed) as f32 / 10.0;
            let cur_scale_h = f32::from_bits(scale_h_win.load(Ordering::Relaxed));
            let enumerate_windows = step.is_multiple_of(3);
            step = step.wrapping_add(1);

            let (z_mode, h_mode, overlapped, wins_opt) = tokio::task::spawn_blocking(move || {
                let zm = detect_hide_mode(z_hwnd_val);
                let hm = detect_hide_mode(h_hwnd_val);
                let ov = if smart_enabled && hm != HideMode::Fullscreen {
                    is_dock_overlapped(h_hwnd_val, cur_dock_w, 56.0, cur_scale_h)
                } else {
                    false
                };
                let ws = if enumerate_windows {
                    Some(get_open_windows())
                } else {
                    None
                };
                (zm, hm, ov, ws)
            })
            .await
            .unwrap_or((HideMode::None, HideMode::None, false, None));

            if let Ok(mut guard) = snap_win.lock() {
                if guard.zenith_hide_mode != z_mode {
                    guard.zenith_hide_mode = z_mode;
                    z_gen_win.fetch_add(1, Ordering::Release);
                }
                let mut h_changed = false;
                if guard.harbor_hide_mode != h_mode {
                    guard.harbor_hide_mode = h_mode;
                    h_changed = true;
                }
                if guard.harbor_overlapped != overlapped {
                    guard.harbor_overlapped = overlapped;
                    h_changed = true;
                }
                if let Some(wins) = wins_opt
                    && *guard.windows != wins
                {
                    guard.windows = Arc::new(wins);
                    h_changed = true;
                }
                if h_changed {
                    h_gen_win.fetch_add(1, Ordering::Release);
                }
            }
        }
    });

    // Thread 2: adaptive polling for Audio, Media (+ lyrics fetch), System Stats, Power & Bluetooth
    let snap_sys = Arc::clone(&shared_snap);
    let z_gen_sys = Arc::clone(&zenith_gen);
    let h_gen_sys = Arc::clone(&harbor_gen);
    let audio_open_poll = Arc::clone(&audio_open_flag);
    let z_hidden_poll = Arc::clone(&zenith_hidden_flag);
    let audio_notify_poll = Arc::clone(&audio_refresh_notify);
    rt.spawn(async move {
        let mut last_audio: Option<Instant> = None;
        let mut last_stats_media: Option<Instant> = None;
        let mut last_power: Option<Instant> = None;
        let mut last_bt: Option<Instant> = None;
        let mut last_lyric_track = String::new();
        loop {
            let now = Instant::now();
            let audio_interval = if audio_open_poll.load(Ordering::Relaxed) {
                Duration::from_millis(500)
            } else {
                Duration::from_millis(3500)
            };
            let sm_interval = if z_hidden_poll.load(Ordering::Relaxed) {
                Duration::from_millis(4500)
            } else {
                Duration::from_millis(1200)
            };
            let power_interval = Duration::from_millis(10_000);
            let bt_interval = Duration::from_secs(20);

            let do_audio = last_audio
                .map(|t| now.duration_since(t) >= audio_interval)
                .unwrap_or(true);
            let do_sm = last_stats_media
                .map(|t| now.duration_since(t) >= sm_interval)
                .unwrap_or(true);
            let do_power = last_power
                .map(|t| now.duration_since(t) >= power_interval)
                .unwrap_or(true);
            let do_bt = last_bt
                .map(|t| now.duration_since(t) >= bt_interval)
                .unwrap_or(true);

            if do_audio {
                last_audio = Some(now);
            }
            if do_sm {
                last_stats_media = Some(now);
            }
            if do_power {
                last_power = Some(now);
            }
            if do_bt {
                last_bt = Some(now);
            }

            if do_audio || do_sm || do_power || do_bt {
                let (audio_opt, stats_media_opt, power_opt, bt_opt) =
                    tokio::task::spawn_blocking(move || {
                        let a = do_audio.then(get_audio_state);
                        let sm = do_sm.then(|| (get_system_stats(), get_media_state()));
                        let p = do_power.then(get_power_status);
                        let b = do_bt.then(get_bluetooth_devices);
                        (a, sm, p, b)
                    })
                    .await
                    .unwrap_or((None, None, None, None));

                let mut fetch_lyrics_for: Option<(String, String)> = None;
                if let Ok(mut guard) = snap_sys.lock() {
                    if let Some(audio) = audio_opt
                        && *guard.audio != audio
                    {
                        guard.audio = Arc::new(audio);
                        h_gen_sys.fetch_add(1, Ordering::Release);
                    }
                    if let Some((stats, media)) = stats_media_opt {
                        let mut z_changed = false;
                        if guard.stats != stats {
                            guard.stats = stats;
                            z_changed = true;
                        }
                        let m = &guard.media;
                        let media_changed = m.has_session != media.has_session
                            || m.is_playing != media.is_playing
                            || m.title != media.title
                            || m.artist != media.artist
                            || m.album != media.album
                            || m.art_key != media.art_key
                            || (m.duration_secs - media.duration_secs).abs() >= 0.5
                            || (m.position_secs - media.position_secs).abs() >= 0.5;
                        let track_key = if media.has_session {
                            format!("{}::{}", media.artist, media.title)
                        } else {
                            String::new()
                        };
                        if track_key != last_lyric_track {
                            last_lyric_track = track_key.clone();
                            guard.lyrics = Arc::new(ParsedLyrics::default());
                            z_changed = true;
                            if media.has_session {
                                fetch_lyrics_for = Some((media.artist.clone(), media.title.clone()));
                            }
                        }
                        if media_changed {
                            guard.media = Arc::new(media);
                            z_changed = true;
                        }
                        if z_changed {
                            z_gen_sys.fetch_add(1, Ordering::Release);
                        }
                    }
                    if let Some(power) = power_opt
                        && guard.power != power
                    {
                        guard.power = power;
                        z_gen_sys.fetch_add(1, Ordering::Release);
                        h_gen_sys.fetch_add(1, Ordering::Release);
                    }
                    if let Some(bt) = bt_opt
                        && *guard.bluetooth != bt
                    {
                        guard.bluetooth = Arc::new(bt);
                        z_gen_sys.fetch_add(1, Ordering::Release);
                    }
                }

                if let Some((artist, title)) = fetch_lyrics_for {
                    let snap_l = Arc::clone(&snap_sys);
                    let z_gen_l = Arc::clone(&z_gen_sys);
                    let key_check = format!("{}::{}", artist, title);
                    tokio::spawn(async move {
                        if let Ok(res) = fetch_lyrics(&artist, &title).await {
                            let parsed = ParsedLyrics::from_result(&res);
                            if !parsed.is_empty()
                                && let Ok(mut g) = snap_l.lock()
                                && format!("{}::{}", g.media.artist, g.media.title) == key_check
                            {
                                g.lyrics = Arc::new(parsed);
                                z_gen_l.fetch_add(1, Ordering::Release);
                            }
                        }
                    });
                }
            }

            tokio::select! {
                _ = tokio::time::sleep(Duration::from_millis(250)) => {}
                _ = audio_notify_poll.notified() => {
                    last_audio = None;
                }
            }
        }
    });

    // Calendar ICS background sync (every 15 minutes)
    let snap_cal = Arc::clone(&shared_snap);
    let z_gen_cal = Arc::clone(&zenith_gen);
    rt.spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(900));
        loop {
            tick.tick().await;
            let sources = snap_cal
                .lock()
                .ok()
                .map(|g| g.config.calendars.clone())
                .unwrap_or_default();
            if sources.is_empty() {
                continue;
            }
            if let Ok(events) = fetch_calendar_events(sources).await
                && let Ok(mut guard) = snap_cal.lock()
            {
                guard.calendar_events = Arc::new(events);
                z_gen_cal.fetch_add(1, Ordering::Release);
            }
        }
    });

    let snap_apps = Arc::clone(&shared_snap);
    let h_gen_apps = Arc::clone(&harbor_gen);
    rt.spawn(async move {
        let apps = tokio::task::spawn_blocking(|| get_installed_apps(true))
            .await
            .unwrap_or_default();
        if let Ok(mut guard) = snap_apps.lock() {
            guard.installed_apps = Arc::new(apps);
            h_gen_apps.fetch_add(1, Ordering::Release);
        }
    });

    let snap_wx = Arc::clone(&shared_snap);
    let z_gen_wx = Arc::clone(&zenith_gen);
    rt.spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(600));
        loop {
            tick.tick().await;
            let city = snap_wx
                .lock()
                .ok()
                .map(|g| g.config.weather_city.clone())
                .unwrap_or_default();
            let q = if city.trim().is_empty() {
                None
            } else {
                Some(city.as_str())
            };
            if let Ok(wx) = get_weather(q).await
                && let Ok(mut guard) = snap_wx.lock()
            {
                guard.weather = Some(Arc::new(wx));
                z_gen_wx.fetch_add(1, Ordering::Release);
            }
        }
    });

    // Global Win / Alt+Space hotkey listener
    let (hk_tx, hk_rx) = mpsc::channel::<HotkeyEvent>();
    start_hotkey_listener(hk_tx, &config.hotkey_preset);
    watchdog::spawn_self_watchdog();

    let mut zenith_view = ZenithView::new(&config.spring_preset);
    let mut harbor_view = HarborView::new(&config.spring_preset);

    let mut running = true;
    let mut first_frame = true;
    let mut last_frame = Instant::now();
    let mut last_second_shown = 99u32;
    let mut last_minute_shown = 99u32;
    let mut last_z_gen = 0u64;
    let mut last_h_gen = 0u64;
    let mut last_z_cursor = None;
    let mut last_h_cursor = None;
    let mut prev_z_interactive = false;
    let mut prev_h_interactive = false;
    let mut was_lbutton_down = false;

    while running {
        pump_messages();

        // Cheap O(1) Arc snapshot clone (zero Vec/String heap cloning)
        let mut snap = shared_snap
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();

        let mut z_had_event = false;
        let mut h_had_event = false;

        while let Ok(HotkeyEvent::ToggleLauncher) = hk_rx.try_recv() {
            let opened = harbor_view.toggle_launcher(&snap, true);
            harbor_win.set_activatable(opened);
            if opened {
                harbor_win.set_click_through(false);
            }
            h_had_event = true;
        }

        let events = drain_events();
        for (hwnd, ev) in events {
            match ev {
                WindowEvent::TrayCallback(mouse_msg) => {
                    const WM_RBUTTONUP_ID: u32 = 0x0205;
                    const WM_LBUTTONDBLCLK_ID: u32 = 0x0203;
                    if mouse_msg == WM_RBUTTONUP_ID {
                        tray.show_menu(taskbar::is_hidden(), snap.config.smart_auto_hide);
                    } else if mouse_msg == WM_LBUTTONDBLCLK_ID {
                        let opened = harbor_view.toggle_launcher(&snap, false);
                        harbor_win.set_activatable(opened);
                        h_had_event = true;
                    }
                }
                WindowEvent::TrayCommand(cmd) => match cmd {
                    CMD_OPEN_LAUNCHER => {
                        let opened = harbor_view.toggle_launcher(&snap, false);
                        harbor_win.set_activatable(opened);
                        h_had_event = true;
                    }
                    CMD_TOGGLE_ZENITH => {
                        let next = !snap.config.show_zenith;
                        zenith_win.set_visible(next);
                        if let Ok(mut g) = shared_snap.lock() {
                            g.config.show_zenith = next;
                            let _ = save_config(&g.config);
                            snap.config.show_zenith = next;
                        }
                        zenith_gen.fetch_add(1, Ordering::Release);
                    }
                    CMD_TOGGLE_HARBOR => {
                        let next = !snap.config.show_harbor;
                        harbor_win.set_visible(next);
                        if let Ok(mut g) = shared_snap.lock() {
                            g.config.show_harbor = next;
                            let _ = save_config(&g.config);
                            snap.config.show_harbor = next;
                        }
                        harbor_gen.fetch_add(1, Ordering::Release);
                    }
                    CMD_TOGGLE_SMART_AUTOHIDE => {
                        let next = !snap.config.smart_auto_hide;
                        if let Ok(mut g) = shared_snap.lock() {
                            g.config.smart_auto_hide = next;
                            let _ = save_config(&g.config);
                            snap.config.smart_auto_hide = next;
                        }
                        zenith_gen.fetch_add(1, Ordering::Release);
                        harbor_gen.fetch_add(1, Ordering::Release);
                    }
                    CMD_TOGGLE_TASKBAR => {
                        let next = !taskbar::is_hidden();
                        taskbar::set_hidden(next);
                        if let Ok(mut g) = shared_snap.lock() {
                            g.config.hide_native_taskbar = next;
                            let _ = save_config(&g.config);
                            snap.config.hide_native_taskbar = next;
                        }
                    }
                    CMD_RESTORE_TASKBAR => {
                        taskbar::restore_native_taskbar();
                        if let Ok(mut g) = shared_snap.lock() {
                            g.config.hide_native_taskbar = false;
                            let _ = save_config(&g.config);
                            snap.config.hide_native_taskbar = false;
                        }
                    }
                    CMD_QUIT => {
                        watchdog::mark_clean_exit();
                        running = false;
                    }
                    _ => {}
                },
                WindowEvent::DisplayChanged | WindowEvent::DpiChanged(_) => {
                    let (nmx, nmy, nmw, nmh) = primary_monitor_rect();
                    let zs = zenith_win.dpi_scale;
                    let zw = (ZENITH_WIN_W * zs) as u32;
                    let zh = (ZENITH_WIN_H * zs) as u32;
                    zenith_win.set_bounds(nmx + ((nmw as i32 - zw as i32) / 2), nmy, zw, zh);
                    let _ = zenith_gpu.resize(zw, zh, zs);

                    let hs = harbor_win.dpi_scale;
                    scale_h = hs;
                    harbor_scale_bits.store(scale_h.to_bits(), Ordering::Relaxed);
                    let hw = (HARBOR_WIN_W * hs) as u32;
                    let hh = (HARBOR_WIN_H * hs) as u32;
                    harbor_win.set_bounds(
                        nmx + ((nmw as i32 - hw as i32) / 2),
                        nmy + nmh as i32 - hh as i32,
                        hw,
                        hh,
                    );
                    let _ = harbor_gpu.resize(hw, hh, hs);
                    z_had_event = true;
                    h_had_event = true;
                }
                ev if hwnd == z_hwnd_val => {
                    z_had_event = true;
                    match ev {
                        WindowEvent::MouseMove(p) => {
                            if let Some(target_secs) = zenith_view.handle_move(p, &snap) {
                                let _ = media_seek(target_secs);
                            }
                        }
                        WindowEvent::MouseLeave => zenith_view.handle_leave(),
                        WindowEvent::MouseUp(_) => zenith_view.handle_up(),
                        WindowEvent::MouseDown(p) => {
                            if let Some((act, scrub_frac)) = zenith_view.handle_click(p) {
                                match act {
                                    ZenithAction::MediaPrev => {
                                        let _ = media_control("previous");
                                    }
                                    ZenithAction::MediaPlayPause => {
                                        let _ = media_control("play_pause");
                                    }
                                    ZenithAction::MediaNext => {
                                        let _ = media_control("next");
                                    }
                                    ZenithAction::MediaSeek => {
                                        if let Some(frac) = scrub_frac
                                            && snap.media.duration_secs > 0.5
                                        {
                                            let _ = media_seek(
                                                frac as f64 * snap.media.duration_secs,
                                            );
                                        }
                                    }
                                    ZenithAction::TimerSetMode(mode) => {
                                        if let Ok(mut g) = shared_snap.lock() {
                                            g.timer.mode = mode;
                                            snap.timer.mode = mode;
                                        }
                                        zenith_gen.fetch_add(1, Ordering::Release);
                                    }
                                    ZenithAction::TimerToggle => {
                                        let now_ms = now_epoch_ms();
                                        if let Ok(mut g) = shared_snap.lock() {
                                            g.timer.toggle(now_ms);
                                            snap.timer = g.timer.clone();
                                        }
                                        zenith_gen.fetch_add(1, Ordering::Release);
                                    }
                                    ZenithAction::TimerReset => {
                                        if let Ok(mut g) = shared_snap.lock() {
                                            g.timer.reset();
                                            snap.timer = g.timer.clone();
                                        }
                                        zenith_gen.fetch_add(1, Ordering::Release);
                                    }
                                    ZenithAction::TimerPreset(secs) => {
                                        if let Ok(mut g) = shared_snap.lock() {
                                            g.timer.set_duration_seconds(secs);
                                            snap.timer = g.timer.clone();
                                        }
                                        zenith_gen.fetch_add(1, Ordering::Release);
                                    }
                                    ZenithAction::TimerAdjust(unit, delta) => {
                                        if let Ok(mut g) = shared_snap.lock() {
                                            g.timer.adjust_unit(unit, delta);
                                            snap.timer = g.timer.clone();
                                        }
                                        zenith_gen.fetch_add(1, Ordering::Release);
                                    }
                                    ZenithAction::StopwatchToggle => {
                                        let now_ms = now_epoch_ms();
                                        if let Ok(mut g) = shared_snap.lock() {
                                            g.timer.stopwatch_toggle(now_ms);
                                            snap.timer = g.timer.clone();
                                        }
                                        zenith_gen.fetch_add(1, Ordering::Release);
                                    }
                                    ZenithAction::StopwatchLap => {
                                        if let Ok(mut g) = shared_snap.lock() {
                                            g.timer.stopwatch_lap();
                                            snap.timer = g.timer.clone();
                                        }
                                        zenith_gen.fetch_add(1, Ordering::Release);
                                    }
                                    ZenithAction::StopwatchReset => {
                                        if let Ok(mut g) = shared_snap.lock() {
                                            g.timer.stopwatch_reset();
                                            snap.timer = g.timer.clone();
                                        }
                                        zenith_gen.fetch_add(1, Ordering::Release);
                                    }
                                    ZenithAction::PanelBg
                                    | ZenithAction::ToggleExpand
                                    | ZenithAction::SelectTab(_) => {}
                                }
                            }
                        }
                        WindowEvent::MouseWheel(delta)
                            if zenith_view.expanded
                                && zenith_view.tab == zenith_view::ZenithTab::Timers
                                && snap.timer.mode == TimerMode::Countdown =>
                        {
                            let step = if delta > 0.0 { 1 } else { -1 };
                            if let Ok(mut g) = shared_snap.lock() {
                                g.timer.adjust_unit('m', step);
                                snap.timer = g.timer.clone();
                            }
                            zenith_gen.fetch_add(1, Ordering::Release);
                        }
                        _ => {}
                    }
                }
                ev if hwnd == h_hwnd_val => {
                    h_had_event = true;
                    match ev {
                        WindowEvent::MouseMove(p) => {
                            if let Some((pid_opt, level)) = harbor_view.handle_move(p) {
                                match pid_opt {
                                    None => {
                                        let _ = set_master_volume(level);
                                    }
                                    Some(pid) => {
                                        let _ = set_session_volume(pid, level);
                                    }
                                }
                                audio_refresh_notify.notify_one();
                            }
                        }
                        WindowEvent::MouseUp(_) => harbor_view.handle_up(),
                        WindowEvent::MouseLeave => harbor_view.handle_leave(),
                        WindowEvent::MouseDown(p) => {
                            if let Some(act) = harbor_view.handle_down(p) {
                                match act {
                                    HarborAction::DockBg | HarborAction::PanelBg => {}
                                    HarborAction::ToggleLauncher => {
                                        let opened = harbor_view.toggle_launcher(&snap, false);
                                        harbor_win.set_activatable(opened);
                                    }
                                    HarborAction::ToggleAudio => {
                                        harbor_view.panel =
                                            if harbor_view.panel == HarborPanel::Audio {
                                                HarborPanel::None
                                            } else {
                                                audio_refresh_notify.notify_one();
                                                HarborPanel::Audio
                                            };
                                        harbor_win.set_activatable(false);
                                    }
                                    HarborAction::ShowDesktop => toggle_show_desktop(),
                                    HarborAction::DockWindow(wh) => {
                                        harbor_view.close_panel();
                                        focus_or_toggle_window(wh);
                                    }
                                    HarborAction::DockLaunch { path } => {
                                        harbor_view.close_panel();
                                        let _ = launch_app(&path, false);
                                        if let Ok(mut g) = shared_snap.lock() {
                                            record_launch_frecency(&mut g.config, &path);
                                        }
                                    }
                                    HarborAction::LauncherSelect(idx) => {
                                        execute_search_entry(
                                            harbor_view.search_results.get(idx).cloned(),
                                            false,
                                            &shared_snap,
                                        );
                                        harbor_view.close_panel();
                                        harbor_win.set_activatable(false);
                                    }
                                    HarborAction::MasterMute => {
                                        let _ = toggle_master_mute();
                                        audio_refresh_notify.notify_one();
                                    }
                                    HarborAction::SessionMute(pid) => {
                                        let _ = toggle_session_mute(pid);
                                        audio_refresh_notify.notify_one();
                                    }
                                    HarborAction::SetOutputDevice(id) => {
                                        let _ = set_default_audio_device(&id);
                                        audio_refresh_notify.notify_one();
                                    }
                                    HarborAction::MasterVolume(rect) => {
                                        let frac =
                                            ((p.x - rect.x) / rect.w.max(1.0)).clamp(0.0, 1.0);
                                        let _ = set_master_volume((frac * 100.0).round() as u32);
                                        audio_refresh_notify.notify_one();
                                    }
                                    HarborAction::SessionVolume { pid, rect } => {
                                        let frac =
                                            ((p.x - rect.x) / rect.w.max(1.0)).clamp(0.0, 1.0);
                                        let _ = set_session_volume(
                                            pid,
                                            (frac * 100.0).round() as u32,
                                        );
                                        audio_refresh_notify.notify_one();
                                    }
                                }
                            } else if harbor_view.panel != HarborPanel::None {
                                harbor_view.close_panel();
                                harbor_win.set_activatable(false);
                            }
                        }
                        WindowEvent::Char(ch) => harbor_view.handle_char(ch, &snap),
                        WindowEvent::KeyDown(vk) => {
                            const VK_ESCAPE: u32 = 0x1B;
                            const VK_RETURN: u32 = 0x0D;
                            const VK_UP: u32 = 0x26;
                            const VK_DOWN: u32 = 0x28;
                            match vk {
                                VK_ESCAPE => {
                                    harbor_view.close_panel();
                                    harbor_win.set_activatable(false);
                                }
                                VK_UP => harbor_view.move_selection(-1),
                                VK_DOWN => harbor_view.move_selection(1),
                                VK_RETURN if harbor_view.panel == HarborPanel::Launcher => {
                                    let admin = horizon_ui::window::is_ctrl_shift_down();
                                    let entry = harbor_view
                                        .search_results
                                        .get(harbor_view.selected_idx)
                                        .cloned();
                                    execute_search_entry(entry, admin, &shared_snap);
                                    harbor_view.close_panel();
                                    harbor_win.set_activatable(false);
                                }
                                _ => {}
                            }
                        }
                        WindowEvent::FocusLost if harbor_view.panel == HarborPanel::Launcher => {
                            harbor_view.close_panel();
                            harbor_win.set_activatable(false);
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }

        // Dynamic click-through strictly bounded to drawn glass surfaces & edge peek strips
        let z_cursor = zenith_win.cursor_pos_logical();
        let z_peek = zenith_view.wants_peek(&snap, z_cursor);
        let z_interactive =
            z_cursor.map(|p| zenith_view.has_hit(p)).unwrap_or(false) || z_peek;
        zenith_win.set_click_through(!z_interactive);

        let h_cursor = harbor_win.cursor_pos_logical();
        let h_peek = harbor_view.wants_peek(&snap, h_cursor);
        let h_interactive = harbor_view.dragging_master
            || harbor_view.dragging_pid.is_some()
            || h_cursor.map(|p| harbor_view.has_hit(p)).unwrap_or(false)
            || h_peek;
        harbor_win.set_click_through(!h_interactive);

        // Close Audio/Launcher panel cleanly when clicking outside its glass bounds
        let lbutton_down = is_left_mouse_down();
        if lbutton_down
            && !was_lbutton_down
            && !h_interactive
            && harbor_view.panel != HarborPanel::None
        {
            harbor_view.close_panel();
            harbor_win.set_activatable(false);
            h_had_event = true;
        }
        was_lbutton_down = lbutton_down;

        let now_inst = Instant::now();
        let dt = now_inst.duration_since(last_frame).as_secs_f32();
        last_frame = now_inst;

        // Tick countdown timer & stopwatch and process external timer commands
        if let Some(ext_cmd) = consume_external_timer_command() {
            let now_ms = now_epoch_ms();
            if let Ok(mut g) = shared_snap.lock() {
                g.timer.apply_external_command(&ext_cmd, now_ms);
                snap.timer = g.timer.clone();
            }
            zenith_gen.fetch_add(1, Ordering::Release);
        }
        if snap.timer.is_active() {
            let now_ms = now_epoch_ms();
            let mut finished = false;
            if let Ok(mut g) = shared_snap.lock() {
                finished = g.timer.tick(now_ms);
                snap.timer = g.timer.clone();
            }
            if finished {
                play_timer_alert_sound();
            }
            zenith_gen.fetch_add(1, Ordering::Release);
        }

        let z_was_hidden = zenith_view.is_fully_hidden();
        let h_was_hidden = harbor_view.is_fully_hidden();
        let tooltip_ready = harbor_view.tooltip_pending_ready();

        zenith_view.tick(dt, &snap, z_cursor);
        harbor_view.tick(dt, &snap, h_cursor);

        let z_now_hidden = zenith_view.is_fully_hidden();
        let h_now_hidden = harbor_view.is_fully_hidden();

        let z_cursor_moved = z_cursor != last_z_cursor;
        let h_cursor_moved = h_cursor != last_h_cursor;
        last_z_cursor = z_cursor;
        last_h_cursor = h_cursor;

        let z_cursor_relevant = z_cursor_moved && (z_interactive || prev_z_interactive || z_peek);
        let h_cursor_relevant = h_cursor_moved && (h_interactive || prev_h_interactive || h_peek);
        prev_z_interactive = z_interactive;
        prev_h_interactive = h_interactive;

        let now_local = chrono::Local::now();
        let cur_sec = now_local.second();
        let cur_min = now_local.minute();
        let time_changed = if snap.config.show_seconds {
            cur_sec != last_second_shown
        } else {
            cur_min != last_minute_shown
        };

        let cur_z_gen = zenith_gen.load(Ordering::Acquire);
        let cur_h_gen = harbor_gen.load(Ordering::Acquire);

        let z_anim = zenith_view.is_animating(&snap);
        let h_anim = harbor_view.is_animating();

        let zenith_dirty = first_frame
            || z_had_event
            || cur_z_gen != last_z_gen
            || z_anim
            || z_cursor_relevant
            || (z_was_hidden != z_now_hidden)
            || (!z_now_hidden && time_changed);
        let harbor_dirty = first_frame
            || h_had_event
            || cur_h_gen != last_h_gen
            || h_anim
            || h_cursor_relevant
            || (h_was_hidden != h_now_hidden)
            || tooltip_ready;

        if zenith_dirty && snap.config.show_zenith {
            zenith_gpu.begin_draw();
            zenith_view.render(&mut zenith_gpu, &snap);
            let _ = zenith_gpu.end_draw();
            last_z_gen = cur_z_gen;
            last_second_shown = cur_sec;
            last_minute_shown = cur_min;
        }

        if harbor_dirty && snap.config.show_harbor {
            harbor_gpu.begin_draw();
            harbor_view.render(&mut harbor_gpu, &snap, h_cursor);
            let _ = harbor_gpu.end_draw();
            last_h_gen = cur_h_gen;
        }

        first_frame = false;

        // Publish lightweight state hints back to background polling threads
        audio_open_flag.store(harbor_view.panel == HarborPanel::Audio, Ordering::Relaxed);
        zenith_hidden_flag.store(z_now_hidden, Ordering::Relaxed);
        dock_w_x10.store(
            (harbor_view.last_dock_w * 10.0).round().max(2000.0) as u32,
            Ordering::Relaxed,
        );

        let any_anim = z_anim || h_anim;
        let sleep_ms = if any_anim {
            8
        } else if z_now_hidden && h_now_hidden {
            50
        } else {
            33
        };
        std::thread::sleep(Duration::from_millis(sleep_ms));
    }

    taskbar::restore_native_taskbar();
    Ok(())
}

#[cfg(windows)]
fn execute_search_entry(
    entry: Option<horizon_core::launcher::SearchEntry>,
    as_admin: bool,
    shared: &std::sync::Arc<std::sync::Mutex<state::AppSnapshot>>,
) {
    use horizon_core::launcher::{SearchEntryKind, run_system_action, write_clipboard_text};
    use horizon_core::storage::record_launch_frecency;
    use horizon_core::windows_mgr::{focus_window, launch_app};

    let Some(item) = entry else {
        return;
    };
    match item.kind {
        SearchEntryKind::Calc { result } => {
            let _ = write_clipboard_text(&result);
        }
        SearchEntryKind::OpenUrl { url } => {
            let _ = launch_app(&url, false);
        }
        SearchEntryKind::Window { hwnd, .. } => {
            focus_window(hwnd);
        }
        SearchEntryKind::App { path, .. } => {
            let _ = launch_app(&path, as_admin);
            if let Ok(mut g) = shared.lock() {
                record_launch_frecency(&mut g.config, &path);
            }
        }
        SearchEntryKind::System { action } => {
            let _ = run_system_action(&action);
        }
    }
}

fn main() {
    #[cfg(windows)]
    {
        if let Err(err) = run_windows_app() {
            horizon_core::taskbar::restore_native_taskbar();
            eprintln!("Horizon Native error: {}", err);
        }
    }
    #[cfg(not(windows))]
    {
        println!(
            "Horizon Native (beta) es una aplicación nativa de Windows 11 (DirectComposition + Direct2D + DirectWrite + Taffy, sin WebView)."
        );
    }
}
