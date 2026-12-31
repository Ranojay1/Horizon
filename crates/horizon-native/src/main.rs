#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(windows)]
mod harbor_panels;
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
    use crate::harbor_panels::{SettingsAction, SettingsField};
    use crate::harbor_view::{
        ContextAction, HARBOR_WIN_H, HARBOR_WIN_W, HarborAction, HarborPanel, HarborView,
    };
    use crate::state::{AppSnapshot, ChatMessage};
    use crate::zenith_view::{ZENITH_WIN_H, ZENITH_WIN_W, ZenithAction, ZenithView};
    use chrono::Timelike;
    use horizon_core::accent::get_windows_accent;
    use horizon_core::antigravity::{
        AgyStreamEvent, execute_horizon_action, extract_horizon_actions, load_shared_chat,
        reset_session, send_prompt, strip_action_tags,
    };
    use horizon_core::audio::{
        get_audio_state, get_power_status, set_default_audio_device, set_master_volume,
        set_session_volume, toggle_master_mute, toggle_session_mute,
    };
    use horizon_core::autostart::{get_autostart_enabled, set_autostart_enabled};
    use horizon_core::bluetooth::get_bluetooth_devices;
    use horizon_core::calendar::fetch_calendar_events;
    use horizon_core::call::{focus_call_window, get_call_state, toggle_deafen, toggle_mic_mute};
    use horizon_core::discord_rpc::{
        connect_discord_rpc, disconnect_discord_rpc, discord_toggle_deafen, discord_toggle_mute,
        get_discord_voice_state, is_discord_connected, reconnect_discord_rpc,
    };
    use horizon_core::hotkey::{
        HotkeyEvent, reload_hotkey_hook, set_launcher_hotkey, start_hotkey_listener,
    };
    use horizon_core::icons::{get_cached_icon, get_launcher_icon_with_key};
    use horizon_core::launcher::{
        SearchEntryKind, get_installed_apps, get_pinned_apps, read_clipboard_text,
        write_clipboard_text,
    };
    use horizon_core::media::{ParsedLyrics, fetch_lyrics, get_media_state, media_control, media_seek};
    use horizon_core::notifications::{
        PolledNotification, clear_all_notifications, dismiss_notification, get_dnd,
        get_latest_notification_id, get_notification_history, incoming_calls_suppressed,
        notification_exists, notifications_enabled, poll_new_notifications, set_dnd,
        set_notifications_enabled, suppress_incoming_calls_for_ms,
    };
    use horizon_core::phone_link::{
        get_phone_link_apps, get_phone_link_state, open_phone_link_uri,
    };
    use horizon_core::shelf::{
        add_shelf_paths, clear_shelf_items, get_shelf_items, open_shelf_item, pick_files_dialog,
        remove_shelf_item, reveal_in_explorer,
    };
    use horizon_core::storage::{load_config, record_launch_frecency, save_config};
    use horizon_core::system_stats::{get_system_stats, get_weather};
    use horizon_core::taskbar;
    use horizon_core::timers::{
        consume_external_timer_command, now_epoch_ms, play_timer_alert_sound,
    };
    use horizon_core::watchdog;
    use horizon_core::windows_mgr::{
        HideMode, close_window, detect_hide_mode, focus_or_toggle_window, get_open_windows,
        is_dock_overlapped, kill_processes, launch_app, minimize_window, open_file_location,
    };
    use horizon_ui::d2d::{GpuContext, GpuSurface};
    use horizon_ui::tray::{
        CMD_OPEN_LAUNCHER, CMD_OPEN_SETTINGS, CMD_QUIT, CMD_RESTORE_TASKBAR, CMD_TOGGLE_HARBOR,
        CMD_TOGGLE_SMART_AUTOHIDE, CMD_TOGGLE_TASKBAR, CMD_TOGGLE_ZENITH, TrayIcon,
    };
    use horizon_ui::window::{
        OverlayWindow, WindowEvent, drain_events, enable_per_monitor_dpi_v2, is_left_mouse_down,
        primary_monitor_rect, pump_messages, register_overlay_class,
    };
    use std::collections::HashSet;
    use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
    use std::sync::{Arc, Mutex, mpsc};
    use std::time::{Duration, Instant};

    if watchdog::run_if_watchdog_mode() {
        return Ok(());
    }
    if !watchdog::acquire_single_instance() {
        return Ok(());
    }

    watchdog::install_exception_handler();
    let prev_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let bt = std::backtrace::Backtrace::force_capture();
        watchdog::log_crash("PANIC", &format!("{}\n{}", info, bt));
        taskbar::restore_native_taskbar();
        prev_hook(info);
    }));

    enable_per_monitor_dpi_v2();
    register_overlay_class("HorizonNativeOverlay")?;

    let mut config = load_config();
    config.dnd_enabled = get_dnd();
    set_notifications_enabled(config.show_notifications);
    if config.hide_native_taskbar {
        taskbar::set_hidden(true);
    }

    let (mx, my, mw, mh) = primary_monitor_rect();

    // Shared single GPU device for both Zenith & Harbor (cuts D3D11/D2D/DComp RAM in half)
    let gpu_ctx = GpuContext::new()?;

    // Create top Zenith window at full canvas size (zero swap-chain resize flicker on expand/collapse)
    let zw_px = ZENITH_WIN_W as u32;
    let zh_px = ZENITH_WIN_H as u32;
    let zx = mx + ((mw as i32 - zw_px as i32) / 2);
    let mut zenith_win =
        OverlayWindow::create("HorizonNativeOverlay", "Horizon Zenith", zx, my, zw_px, zh_px)?;
    zenith_win.enable_drop_files();
    let scale_z = zenith_win.dpi_scale;
    let zw_dpi = (ZENITH_WIN_W * scale_z) as u32;
    let zh_dpi = (ZENITH_WIN_H * scale_z) as u32;
    zenith_win.set_bounds(mx + ((mw as i32 - zw_dpi as i32) / 2), my, zw_dpi, zh_dpi);
    let mut zenith_gpu = GpuSurface::new(&gpu_ctx, zenith_win.hwnd, zw_dpi, zh_dpi, scale_z)?;

    // Create bottom Harbor window at full canvas size (zero swap-chain resize flicker on panel open/close)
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
    let mut harbor_gpu = GpuSurface::new(&gpu_ctx, harbor_win.hwnd, hw_dpi, hh_dpi, scale_h)?;

    let tray = TrayIcon::add(harbor_win.hwnd, "Horizon Native (Zero WebView)")?;

    let mut initial_snap = AppSnapshot {
        config: config.clone(),
        accent: get_windows_accent(),
        pinned: Arc::new(get_pinned_apps()),
        autostart_enabled: get_autostart_enabled(),
        ..Default::default()
    };
    let saved_chat = load_shared_chat();
    for m in saved_chat.messages {
        initial_snap.agy.messages.push(ChatMessage {
            role: m.role,
            text: m.text,
            actions: m
                .actions
                .into_iter()
                .map(|v| {
                    let lbl = horizon_core::antigravity::describe_action(&v);
                    horizon_core::antigravity::AgyAction {
                        raw: v,
                        label: lbl,
                        executed: true,
                        needs_confirm: false,
                    }
                })
                .collect(),
        });
    }
    let shared_snap = Arc::new(Mutex::new(initial_snap));
    let (agy_tx, mut agy_rx) = tokio::sync::mpsc::unbounded_channel::<(bool, AgyStreamEvent)>();

    // Generation counters & adaptive polling coordination flags
    let zenith_gen = Arc::new(AtomicU64::new(1));
    let harbor_gen = Arc::new(AtomicU64::new(1));
    let audio_open_flag = Arc::new(AtomicBool::new(false));
    let zenith_hidden_flag = Arc::new(AtomicBool::new(false));
    let dock_w_x10 = Arc::new(AtomicU32::new(4200));
    let harbor_scale_bits = Arc::new(AtomicU32::new(scale_h.to_bits()));
    let audio_refresh_notify = Arc::new(tokio::sync::Notify::new());
    let ui_heartbeat_ms = Arc::new(AtomicU64::new(now_epoch_ms()));

    // Minimal Tokio runtime to keep worker thread stacks & heap footprint tiny
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .max_blocking_threads(4)
        .thread_stack_size(512 * 1024)
        .thread_keep_alive(Duration::from_secs(5))
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;

    // Thread 1: fast hide-mode & overlap checks (250 ms), slower window enumeration (750 ms)
    let snap_win = Arc::clone(&shared_snap);
    let z_gen_win = Arc::clone(&zenith_gen);
    let h_gen_win = Arc::clone(&harbor_gen);
    let dock_w_win = Arc::clone(&dock_w_x10);
    let scale_h_win = Arc::clone(&harbor_scale_bits);
    let hb_win = Arc::clone(&ui_heartbeat_ms);
    let z_hwnd_val = zenith_win.hwnd.0 as isize;
    let h_hwnd_val = harbor_win.hwnd.0 as isize;
    rt.spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_millis(250));
        let mut step: u32 = 0;
        let mut last_stall_log_ms: u64 = 0;
        loop {
            tick.tick().await;
            let now_ms = now_epoch_ms();
            let last_hb = hb_win.load(Ordering::Relaxed);
            if now_ms.saturating_sub(last_hb) > 4_000
                && now_ms.saturating_sub(last_stall_log_ms) > 30_000
            {
                last_stall_log_ms = now_ms;
                watchdog::log_crash(
                    "UI_STALL",
                    &format!("main loop unresponsive for {} ms", now_ms.saturating_sub(last_hb)),
                );
            }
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
                let (audio_opt, stats_media_opt, power_accent_opt, bt_opt) =
                    tokio::task::spawn_blocking(move || {
                        let a = do_audio.then(get_audio_state);
                        let sm = do_sm.then(|| (get_system_stats(), get_media_state()));
                        let p = do_power.then(|| (get_power_status(), get_windows_accent()));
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
                    if let Some((power, accent)) = power_accent_opt {
                        if guard.power != power {
                            guard.power = power;
                            z_gen_sys.fetch_add(1, Ordering::Release);
                            h_gen_sys.fetch_add(1, Ordering::Release);
                        }
                        if guard.accent != accent {
                            guard.accent = accent;
                            z_gen_sys.fetch_add(1, Ordering::Release);
                            h_gen_sys.fetch_add(1, Ordering::Release);
                        }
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

    // Lazy startup: only read lightweight Phone Link status JSON (apps/icons load on first panel open)
    let notif_refresh_notify = Arc::new(tokio::sync::Notify::new());
    let snap_phone = Arc::clone(&shared_snap);
    let h_gen_phone = Arc::clone(&harbor_gen);
    rt.spawn(async move {
        let ps = tokio::task::spawn_blocking(get_phone_link_state)
            .await
            .unwrap_or_default();
        if let Ok(mut g) = snap_phone.lock() {
            g.phone_state = ps;
            h_gen_phone.fetch_add(1, Ordering::Release);
        }
    });

    // Notifications (wpndatabase.db) + Calls + Discord Voice RPC polling thread
    // (history avatars load lazily on first Notifications tab open or when a new toast arrives)
    let snap_notif = Arc::clone(&shared_snap);
    let z_gen_notif = Arc::clone(&zenith_gen);
    let notif_notify_poll = Arc::clone(&notif_refresh_notify);
    rt.spawn(async move {
        let mut last_id = tokio::task::spawn_blocking(get_latest_notification_id)
            .await
            .unwrap_or(0);

        let mut last_call_poll = Instant::now() - Duration::from_secs(10);
        let mut last_discord_try = Instant::now() - Duration::from_secs(30);
        loop {
            let (show_call, show_discord, dnd, discord_cid) = snap_notif
                .lock()
                .ok()
                .map(|g| {
                    (
                        g.config.show_call_hud,
                        g.config.show_discord_call_hud,
                        g.config.dnd_enabled,
                        g.config.discord_client_id.clone(),
                    )
                })
                .unwrap_or((true, true, false, String::new()));

            let cur_last = last_id;
            let polled = tokio::task::spawn_blocking(move || poll_new_notifications(cur_last))
                .await
                .unwrap_or_default();
            if !polled.is_empty() {
                let mut history_dirty = false;
                if let Ok(mut g) = snap_notif.lock() {
                    for ev in polled {
                        match ev {
                            PolledNotification::Standard(n) => {
                                if n.id > last_id {
                                    last_id = n.id;
                                }
                                history_dirty = true;
                                if notifications_enabled() && !dnd {
                                    g.live_banner = Some(state::LiveBanner {
                                        notif: n,
                                        expires_at: Instant::now() + Duration::from_secs(5),
                                    });
                                    g.unread_notifs = g.unread_notifs.saturating_add(1);
                                }
                            }
                            PolledNotification::IncomingCall(ic) => {
                                if ic.id > last_id {
                                    last_id = ic.id;
                                }
                                if !incoming_calls_suppressed() && !dnd && show_call {
                                    g.incoming_call = Some(ic);
                                }
                            }
                        }
                    }
                    z_gen_notif.fetch_add(1, Ordering::Release);
                }
                if history_dirty {
                    let hist = tokio::task::spawn_blocking(|| get_notification_history(24))
                        .await
                        .unwrap_or_default();
                    if let Ok(mut g) = snap_notif.lock() {
                        g.notifications = Arc::new(hist);
                        z_gen_notif.fetch_add(1, Ordering::Release);
                    }
                }
            }

            // Clear dismissed incoming call if toast vanished from Windows DB
            let ic_id = snap_notif
                .lock()
                .ok()
                .and_then(|g| g.incoming_call.as_ref().map(|c| c.id));
            if let Some(id) = ic_id {
                let exists = tokio::task::spawn_blocking(move || notification_exists(id))
                    .await
                    .unwrap_or(true);
                if !exists
                    && let Ok(mut g) = snap_notif.lock()
                {
                    g.incoming_call = None;
                    z_gen_notif.fetch_add(1, Ordering::Release);
                }
            }

            // Call & Discord Voice polling (every 2.5s)
            if last_call_poll.elapsed() >= Duration::from_millis(2500) {
                last_call_poll = Instant::now();
                let cs = tokio::task::spawn_blocking(move || {
                    get_call_state(show_call, show_discord)
                })
                .await
                .unwrap_or_default();
                if let Ok(mut g) = snap_notif.lock()
                    && g.call_state != cs
                {
                    g.call_state = cs;
                    z_gen_notif.fetch_add(1, Ordering::Release);
                }

                if show_discord && !discord_cid.trim().is_empty() {
                    if !is_discord_connected()
                        && last_discord_try.elapsed() >= Duration::from_secs(20)
                    {
                        last_discord_try = Instant::now();
                        let _ = reconnect_discord_rpc(&discord_cid).await;
                    }
                    if is_discord_connected() {
                        let dv = get_discord_voice_state().await;
                        if let Ok(mut g) = snap_notif.lock()
                            && *g.discord_voice != dv
                        {
                            g.discord_voice = Arc::new(dv);
                            z_gen_notif.fetch_add(1, Ordering::Release);
                        }
                    }
                }
            }

            tokio::select! {
                _ = tokio::time::sleep(Duration::from_millis(900)) => {}
                _ = notif_notify_poll.notified() => {
                    let hist = tokio::task::spawn_blocking(|| get_notification_history(24))
                        .await
                        .unwrap_or_default();
                    if let Ok(mut g) = snap_notif.lock() {
                        g.notifications = Arc::new(hist);
                        z_gen_notif.fetch_add(1, Ordering::Release);
                    }
                }
            }
        }
    });

    let apps_loaded = Arc::new(AtomicBool::new(false));
    let shelf_loaded = Arc::new(AtomicBool::new(false));
    let phone_apps_loaded = Arc::new(AtomicBool::new(false));
    let notif_history_loaded = Arc::new(AtomicBool::new(false));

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
    let app_started_at = Instant::now();
    let mut did_startup_trim = false;
    let mut last_trim_at = Instant::now();
    let mut prev_z_expanded = false;
    let mut prev_h_panel_open = false;
    let mut launcher_icons_requested: HashSet<String> = HashSet::new();
    let mut custom_pin_icons_requested: HashSet<String> = HashSet::new();
    let mut last_installed_apps_len: usize = 0;
    let mut last_scrub_at = Instant::now() - Duration::from_secs(1);
    let mut last_vol_drag_at = Instant::now() - Duration::from_secs(1);

    while running {
        ui_heartbeat_ms.store(now_epoch_ms(), Ordering::Relaxed);
        pump_messages();

        // Cheap O(1) Arc snapshot clone (zero Vec/String heap cloning)
        let mut snap = shared_snap
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();

        let mut z_had_event = false;
        let mut h_had_event = false;
        let mut suppress_outside_close = false;

        while let Ok(HotkeyEvent::ToggleLauncher) = hk_rx.try_recv() {
            let opened = harbor_view.toggle_launcher(&snap, true);
            if opened {
                harbor_win.reinforce_topmost();
                harbor_win.set_click_through(false);
                suppress_outside_close = true;
            }
            harbor_win.set_activatable(opened);
            harbor_gen.fetch_add(1, Ordering::Release);
            h_had_event = true;
        }

        // Drain Antigravity AI streaming events (main chat + launcher quick reply)
        while let Ok((is_quick, ev)) = agy_rx.try_recv() {
            if let Ok(mut g) = shared_snap.lock() {
                match ev {
                    AgyStreamEvent::Init { .. } => {}
                    AgyStreamEvent::Status { text } => {
                        if !is_quick {
                            g.agy.streaming = true;
                            g.agy.status = Some(text);
                            z_had_event = true;
                        }
                    }
                    AgyStreamEvent::Delta { text } => {
                        if is_quick {
                            g.agy.quick_streaming = true;
                            g.agy.quick_reply.push_str(&text);
                            h_had_event = true;
                        } else {
                            g.agy.streaming = true;
                            g.agy.partial_text.push_str(&text);
                            z_had_event = true;
                        }
                    }
                    AgyStreamEvent::Done { full_text, .. } => {
                        if is_quick {
                            g.agy.quick_streaming = false;
                            g.agy.quick_reply = strip_action_tags(&full_text);
                            h_had_event = true;
                        } else {
                            g.agy.streaming = false;
                            g.agy.status = None;
                            g.agy.partial_text.clear();
                            let actions = extract_horizon_actions(&full_text);
                            let clean = strip_action_tags(&full_text);
                            g.agy.messages.push(ChatMessage {
                                role: "assistant".into(),
                                text: clean,
                                actions,
                            });
                            if g.agy.messages.len() > 40 {
                                g.agy.messages.remove(0);
                            }
                            persist_agy_chat(&g.agy.messages, &g.config.agy_mode);
                            z_had_event = true;
                        }
                    }
                    AgyStreamEvent::Error { message } => {
                        if is_quick {
                            g.agy.quick_streaming = false;
                            g.agy.quick_reply = message;
                            h_had_event = true;
                        } else {
                            g.agy.streaming = false;
                            g.agy.status = None;
                            g.agy.partial_text.clear();
                            g.agy.messages.push(ChatMessage {
                                role: "error".into(),
                                text: message,
                                actions: Vec::new(),
                            });
                            z_had_event = true;
                        }
                    }
                }
                snap.agy = g.agy.clone();
            }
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
                        if opened {
                            suppress_outside_close = true;
                        }
                        h_had_event = true;
                    }
                    CMD_OPEN_SETTINGS => {
                        harbor_view.open_settings(&snap);
                        harbor_win.set_activatable(true);
                        harbor_win.reinforce_topmost();
                        suppress_outside_close = true;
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
                    reload_hotkey_hook();
                    zenith_win.refresh_dpi();
                    harbor_win.refresh_dpi();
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
                            if let Some(target_secs) = zenith_view.handle_move(p, &snap)
                                && last_scrub_at.elapsed() >= Duration::from_millis(80)
                            {
                                last_scrub_at = Instant::now();
                                rt.spawn_blocking(move || {
                                    let _ = media_seek(target_secs);
                                });
                            }
                        }
                        WindowEvent::MouseLeave => zenith_view.handle_leave(),
                        WindowEvent::MouseUp(_) => zenith_view.handle_up(),
                        WindowEvent::MouseDown(p) => {
                            if let Some((act, scrub_frac)) = zenith_view.handle_click(p) {
                                match act {
                                    ZenithAction::MediaPrev => {
                                        rt.spawn_blocking(|| {
                                            let _ = media_control("previous");
                                        });
                                    }
                                    ZenithAction::MediaPlayPause => {
                                        rt.spawn_blocking(|| {
                                            let _ = media_control("play_pause");
                                        });
                                    }
                                    ZenithAction::MediaNext => {
                                        rt.spawn_blocking(|| {
                                            let _ = media_control("next");
                                        });
                                    }
                                    ZenithAction::MediaSeek => {
                                        if let Some(frac) = scrub_frac
                                            && snap.media.duration_secs > 0.5
                                        {
                                            let target = frac as f64 * snap.media.duration_secs;
                                            rt.spawn_blocking(move || {
                                                let _ = media_seek(target);
                                            });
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
                                    ZenithAction::ToggleDnd => {
                                        let next = !snap.config.dnd_enabled;
                                        let _ = set_dnd(next);
                                        if let Ok(mut g) = shared_snap.lock() {
                                            g.config.dnd_enabled = next;
                                            let _ = save_config(&g.config);
                                            snap.config.dnd_enabled = next;
                                        }
                                        zenith_gen.fetch_add(1, Ordering::Release);
                                    }
                                    ZenithAction::RefreshNotifications => {
                                        notif_refresh_notify.notify_one();
                                    }
                                    ZenithAction::DismissNotification(id) => {
                                        dismiss_notification(id);
                                        if let Ok(mut g) = shared_snap.lock() {
                                            let mut list = (*g.notifications).clone();
                                            list.retain(|n| n.id != id);
                                            g.notifications = Arc::new(list);
                                            snap.notifications = Arc::clone(&g.notifications);
                                        }
                                        zenith_gen.fetch_add(1, Ordering::Release);
                                    }
                                    ZenithAction::ClearNotifications => {
                                        let max_id = snap
                                            .notifications
                                            .iter()
                                            .map(|n| n.id)
                                            .max()
                                            .unwrap_or(0);
                                        clear_all_notifications(max_id);
                                        if let Ok(mut g) = shared_snap.lock() {
                                            g.notifications = Arc::new(Vec::new());
                                            g.unread_notifs = 0;
                                            snap.notifications = Arc::clone(&g.notifications);
                                            snap.unread_notifs = 0;
                                        }
                                        zenith_gen.fetch_add(1, Ordering::Release);
                                    }
                                    ZenithAction::ClickNotification(idx) => {
                                        if let Some(n) = snap.notifications.get(idx) {
                                            focus_call_window(&n.app);
                                        }
                                        if let Ok(mut g) = shared_snap.lock() {
                                            g.unread_notifs = 0;
                                        }
                                    }
                                    ZenithAction::ShelfAddFiles => {
                                        let snap_s = Arc::clone(&shared_snap);
                                        let z_gen_s = Arc::clone(&zenith_gen);
                                        rt.spawn(async move {
                                            let updated = tokio::task::spawn_blocking(|| {
                                                let picked = pick_files_dialog();
                                                if picked.is_empty() {
                                                    return None;
                                                }
                                                add_shelf_paths(&picked).ok()
                                            })
                                            .await
                                            .ok()
                                            .flatten();
                                            if let Some(items) = updated
                                                && let Ok(mut g) = snap_s.lock()
                                            {
                                                g.shelf_items = Arc::new(items);
                                                z_gen_s.fetch_add(1, Ordering::Release);
                                            }
                                        });
                                    }
                                    ZenithAction::ShelfClear => {
                                        if let Ok(items) = clear_shelf_items()
                                            && let Ok(mut g) = shared_snap.lock()
                                        {
                                            g.shelf_items = Arc::new(items);
                                            snap.shelf_items = Arc::clone(&g.shelf_items);
                                        }
                                        zenith_gen.fetch_add(1, Ordering::Release);
                                    }
                                    ZenithAction::ShelfOpen(idx) => {
                                        if let Some(it) = snap.shelf_items.get(idx) {
                                            let path = it.path.clone();
                                            rt.spawn_blocking(move || {
                                                let _ = open_shelf_item(&path);
                                            });
                                        }
                                    }
                                    ZenithAction::ShelfReveal(idx) => {
                                        if let Some(it) = snap.shelf_items.get(idx) {
                                            let path = it.path.clone();
                                            rt.spawn_blocking(move || {
                                                reveal_in_explorer(&path);
                                            });
                                        }
                                    }
                                    ZenithAction::ShelfCopyPath(idx) => {
                                        if let Some(it) = snap.shelf_items.get(idx) {
                                            let _ = write_clipboard_text(&it.path);
                                        }
                                    }
                                    ZenithAction::ShelfRemove(idx) => {
                                        if let Some(it) = snap.shelf_items.get(idx)
                                            && let Ok(items) = remove_shelf_item(&it.id)
                                            && let Ok(mut g) = shared_snap.lock()
                                        {
                                            g.shelf_items = Arc::new(items);
                                            snap.shelf_items = Arc::clone(&g.shelf_items);
                                        }
                                        zenith_gen.fetch_add(1, Ordering::Release);
                                    }
                                    ZenithAction::CallToggleMic => {
                                        let use_discord = is_discord_connected()
                                            && snap.discord_voice.channel_name.is_some();
                                        rt.spawn_blocking(move || {
                                            if use_discord {
                                                let _ = discord_toggle_mute();
                                            } else {
                                                let _ = toggle_mic_mute();
                                            }
                                        });
                                        zenith_gen.fetch_add(1, Ordering::Release);
                                    }
                                    ZenithAction::CallToggleDeafen => {
                                        let use_discord = is_discord_connected()
                                            && snap.discord_voice.channel_name.is_some();
                                        rt.spawn_blocking(move || {
                                            if use_discord {
                                                let _ = discord_toggle_deafen();
                                            } else {
                                                let _ = toggle_deafen();
                                            }
                                        });
                                        zenith_gen.fetch_add(1, Ordering::Release);
                                    }
                                    ZenithAction::CallFocus => {
                                        if let Some(ref ic) = snap.incoming_call {
                                            let app = ic.app.clone();
                                            rt.spawn_blocking(move || {
                                                focus_call_window(&app);
                                            });
                                            suppress_incoming_calls_for_ms(12_000);
                                            if let Ok(mut g) = shared_snap.lock() {
                                                g.incoming_call = None;
                                                snap.incoming_call = None;
                                            }
                                            zenith_gen.fetch_add(1, Ordering::Release);
                                        }
                                    }
                                    ZenithAction::DismissBanner => {
                                        if let Ok(mut g) = shared_snap.lock() {
                                            g.live_banner = None;
                                            snap.live_banner = None;
                                        }
                                        zenith_gen.fetch_add(1, Ordering::Release);
                                    }
                                    ZenithAction::ChatFocusInput => {
                                        zenith_view.chat_focused = true;
                                        zenith_win.set_activatable(true);
                                    }
                                    ZenithAction::ChatSend => {
                                        let prompt = zenith_view.chat_input.trim().to_string();
                                        if !prompt.is_empty() {
                                            zenith_view.chat_input.clear();
                                            let (mode, model) = if let Ok(mut g) = shared_snap.lock() {
                                                g.agy.messages.push(ChatMessage {
                                                    role: "user".into(),
                                                    text: prompt.clone(),
                                                    actions: Vec::new(),
                                                });
                                                g.agy.streaming = true;
                                                g.agy.partial_text.clear();
                                                g.agy.status = Some("Pensando…".into());
                                                persist_agy_chat(&g.agy.messages, &g.config.agy_mode);
                                                snap.agy = g.agy.clone();
                                                (g.config.agy_mode.clone(), g.config.agy_model.clone())
                                            } else {
                                                ("fast".into(), String::new())
                                            };
                                            let outer_tx = agy_tx.clone();
                                            rt.spawn(async move {
                                                let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
                                                let fwd = outer_tx.clone();
                                                tokio::spawn(async move {
                                                    while let Some(ev) = rx.recv().await {
                                                        let _ = fwd.send((false, ev));
                                                    }
                                                });
                                                if let Err(err) = send_prompt(prompt, mode, model, tx).await {
                                                    let _ = outer_tx.send((false, AgyStreamEvent::Error { message: err }));
                                                }
                                            });
                                        }
                                    }
                                    ZenithAction::ChatReset => {
                                        if let Ok(mut g) = shared_snap.lock() {
                                            g.agy.messages.clear();
                                            g.agy.partial_text.clear();
                                            g.agy.streaming = false;
                                            persist_agy_chat(&g.agy.messages, &g.config.agy_mode);
                                            snap.agy = g.agy.clone();
                                        }
                                        zenith_view.chat_scroll = 0.0;
                                        rt.spawn(reset_session());
                                        zenith_gen.fetch_add(1, Ordering::Release);
                                    }
                                    ZenithAction::ChatToggleMode => {
                                        if let Ok(mut g) = shared_snap.lock() {
                                            g.config.agy_mode = if g.config.agy_mode == "deep" {
                                                "fast".into()
                                            } else {
                                                "deep".into()
                                            };
                                            let _ = save_config(&g.config);
                                            snap.config.agy_mode = g.config.agy_mode.clone();
                                        }
                                        zenith_gen.fetch_add(1, Ordering::Release);
                                    }
                                    ZenithAction::ChatRunAction(mi, ai) => {
                                        if let Some(act) = snap
                                            .agy
                                            .messages
                                            .get(mi)
                                            .and_then(|m| m.actions.get(ai))
                                            .cloned()
                                        {
                                            let raw_act = act.raw.clone();
                                            rt.spawn_blocking(move || {
                                                let _ = execute_horizon_action(&raw_act);
                                            });
                                            if let Ok(mut g) = shared_snap.lock()
                                                && let Some(slot) = g
                                                    .agy
                                                    .messages
                                                    .get_mut(mi)
                                                    .and_then(|m| m.actions.get_mut(ai))
                                            {
                                                slot.executed = true;
                                                snap.agy = g.agy.clone();
                                            }
                                            zenith_gen.fetch_add(1, Ordering::Release);
                                        }
                                    }
                                    ZenithAction::PanelBg
                                    | ZenithAction::ToggleExpand
                                    | ZenithAction::SelectTab(_) => {}
                                }
                            }
                        }
                        WindowEvent::Char(ch) if zenith_view.chat_focused => {
                            if ch == '\x08' {
                                zenith_view.chat_input.pop();
                            } else if !ch.is_control() && zenith_view.chat_input.len() < 400 {
                                zenith_view.chat_input.push(ch);
                            }
                        }
                        WindowEvent::KeyDown(vk) if zenith_view.chat_focused => {
                            const VK_RETURN: u32 = 0x0D;
                            const VK_ESCAPE: u32 = 0x1B;
                            const VK_V: u32 = 0x56;
                            if vk == VK_ESCAPE {
                                zenith_view.chat_focused = false;
                                zenith_win.set_activatable(false);
                            } else if vk == VK_V && horizon_ui::window::is_ctrl_down() {
                                if let Some(clip) = read_clipboard_text() {
                                    zenith_view.chat_input.push_str(clip.trim());
                                }
                            } else if vk == VK_RETURN {
                                let prompt = zenith_view.chat_input.trim().to_string();
                                if !prompt.is_empty() {
                                    zenith_view.chat_input.clear();
                                    let (mode, model) = if let Ok(mut g) = shared_snap.lock() {
                                        g.agy.messages.push(ChatMessage {
                                            role: "user".into(),
                                            text: prompt.clone(),
                                            actions: Vec::new(),
                                        });
                                        g.agy.streaming = true;
                                        g.agy.partial_text.clear();
                                        g.agy.status = Some("Pensando…".into());
                                        persist_agy_chat(&g.agy.messages, &g.config.agy_mode);
                                        snap.agy = g.agy.clone();
                                        (g.config.agy_mode.clone(), g.config.agy_model.clone())
                                    } else {
                                        ("fast".into(), String::new())
                                    };
                                    let outer_tx = agy_tx.clone();
                                    rt.spawn(async move {
                                        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
                                        let fwd = outer_tx.clone();
                                        tokio::spawn(async move {
                                            while let Some(ev) = rx.recv().await {
                                                let _ = fwd.send((false, ev));
                                            }
                                        });
                                        if let Err(err) = send_prompt(prompt, mode, model, tx).await {
                                            let _ = outer_tx.send((false, AgyStreamEvent::Error { message: err }));
                                        }
                                    });
                                }
                            }
                        }
                        WindowEvent::FocusLost if zenith_view.chat_focused => {
                            zenith_view.chat_focused = false;
                            zenith_win.set_activatable(false);
                        }
                        WindowEvent::DropFiles(paths) => {
                            if let Ok(items) = add_shelf_paths(&paths)
                                && let Ok(mut g) = shared_snap.lock()
                            {
                                g.shelf_items = Arc::new(items);
                                snap.shelf_items = Arc::clone(&g.shelf_items);
                            }
                            zenith_view.expanded = true;
                            zenith_view.tab = zenith_view::ZenithTab::Shelf;
                            zenith_gen.fetch_add(1, Ordering::Release);
                        }
                        WindowEvent::MouseWheel(delta) => {
                            if zenith_view.handle_wheel(
                                delta,
                                &snap,
                                zenith_win.cursor_pos_logical(),
                            ) {
                                if !zenith_view.chat_focused {
                                    zenith_win.set_activatable(false);
                                }
                                zenith_gen.fetch_add(1, Ordering::Release);
                            }
                        }
                        _ => {}
                    }
                }
                ev if hwnd == h_hwnd_val => {
                    h_had_event = true;
                    match ev {
                        WindowEvent::MouseMove(p) => {
                            if let Some((pid_opt, level)) = harbor_view.handle_move(p)
                                && last_vol_drag_at.elapsed() >= Duration::from_millis(40)
                            {
                                last_vol_drag_at = Instant::now();
                                let notify = Arc::clone(&audio_refresh_notify);
                                rt.spawn_blocking(move || {
                                    match pid_opt {
                                        None => {
                                            let _ = set_master_volume(level);
                                        }
                                        Some(pid) => {
                                            let _ = set_session_volume(pid, level);
                                        }
                                    }
                                    notify.notify_one();
                                });
                            }
                        }
                        WindowEvent::MouseUp(_) => harbor_view.handle_up(),
                        WindowEvent::MouseLeave => harbor_view.handle_leave(),
                        WindowEvent::RightUp(p) => {
                            if harbor_view.handle_right_up(p) {
                                h_had_event = true;
                            }
                        }
                        WindowEvent::MiddleUp(p) if snap.config.quick_kill_enabled => {
                            if let Some(pid) = harbor_view.find_slot_pid_at(p) {
                                kill_processes(&[pid]);
                                harbor_gen.fetch_add(1, Ordering::Release);
                            }
                        }
                        WindowEvent::MouseDown(p) => {
                            if let Some(act) = harbor_view.handle_down(p) {
                                match act {
                                    HarborAction::DockBg | HarborAction::PanelBg => {}
                                    HarborAction::ClosePanel => {
                                        harbor_view.close_panel();
                                        harbor_win.set_activatable(false);
                                    }
                                    HarborAction::ToggleLauncher => {
                                        let opened = harbor_view.toggle_launcher(&snap, false);
                                        harbor_win.set_activatable(opened);
                                    }
                                    HarborAction::ToggleAudio => {
                                        harbor_view.panel =
                                            if harbor_view.panel == HarborPanel::Audio {
                                                HarborPanel::None
                                            } else {
                                                harbor_view.set_panel_origin(HarborPanel::Audio);
                                                audio_refresh_notify.notify_one();
                                                HarborPanel::Audio
                                            };
                                        harbor_win.set_activatable(false);
                                    }
                                    HarborAction::TogglePhoneLink => {
                                        harbor_view.panel =
                                            if harbor_view.panel == HarborPanel::PhoneLink {
                                                HarborPanel::None
                                            } else {
                                                harbor_view.set_panel_origin(HarborPanel::PhoneLink);
                                                HarborPanel::PhoneLink
                                            };
                                        harbor_win.set_activatable(false);
                                    }
                                    HarborAction::ToggleSettings => {
                                        if harbor_view.panel == HarborPanel::Settings {
                                            harbor_view.close_panel();
                                            harbor_win.set_activatable(false);
                                        } else {
                                            harbor_view.open_settings(&snap);
                                            harbor_win.set_activatable(true);
                                        }
                                    }
                                    HarborAction::ToggleDnd => {
                                        let next = !snap.config.dnd_enabled;
                                        let _ = set_dnd(next);
                                        if let Ok(mut g) = shared_snap.lock() {
                                            g.config.dnd_enabled = next;
                                            let _ = save_config(&g.config);
                                            snap.config.dnd_enabled = next;
                                        }
                                        zenith_gen.fetch_add(1, Ordering::Release);
                                        harbor_gen.fetch_add(1, Ordering::Release);
                                    }
                                    HarborAction::OpenPowerSettings => {
                                        rt.spawn_blocking(|| {
                                            let _ = launch_app("ms-settings:powersleep", false);
                                        });
                                    }
                                    HarborAction::RunSystemAction(act) => {
                                        let needs_confirm = matches!(act, "restart" | "shutdown");
                                        if needs_confirm {
                                            let confirmed = harbor_view
                                                .pending_power_confirm
                                                .map(|(p, at)| {
                                                    p == act
                                                        && at.elapsed() < Duration::from_secs(4)
                                                })
                                                .unwrap_or(false);
                                            if confirmed {
                                                rt.spawn_blocking(move || {
                                                    let _ =
                                                        horizon_core::launcher::run_system_action(
                                                            act,
                                                        );
                                                });
                                                harbor_view.close_panel();
                                                harbor_win.set_activatable(false);
                                            } else {
                                                harbor_view.pending_power_confirm =
                                                    Some((act, Instant::now()));
                                                harbor_gen.fetch_add(1, Ordering::Release);
                                            }
                                        } else {
                                            rt.spawn_blocking(move || {
                                                let _ =
                                                    horizon_core::launcher::run_system_action(act);
                                            });
                                            harbor_view.close_panel();
                                            harbor_win.set_activatable(false);
                                        }
                                    }
                                    HarborAction::DockWindow(wh) => {
                                        harbor_view.close_panel();
                                        let min_on_click = snap.config.minimize_on_click;
                                        rt.spawn_blocking(move || {
                                            if min_on_click {
                                                focus_or_toggle_window(wh);
                                            } else {
                                                horizon_core::windows_mgr::focus_window(wh);
                                            }
                                        });
                                    }
                                    HarborAction::DockLaunch { path } => {
                                        harbor_view.trigger_launch_bounce(&path);
                                        harbor_view.close_panel();
                                        if let Ok(mut g) = shared_snap.lock() {
                                            record_launch_frecency(&mut g.config, &path);
                                        }
                                        rt.spawn_blocking(move || {
                                            let _ = launch_app(&path, false);
                                        });
                                    }
                                    HarborAction::LauncherSelect(idx) => {
                                        execute_search_entry(
                                            harbor_view.search_results.get(idx).cloned(),
                                            false,
                                            &shared_snap,
                                            &rt,
                                        );
                                        harbor_view.close_panel();
                                        harbor_win.set_activatable(false);
                                    }
                                    HarborAction::LauncherAdmin(idx) => {
                                        execute_search_entry(
                                            harbor_view.search_results.get(idx).cloned(),
                                            true,
                                            &shared_snap,
                                            &rt,
                                        );
                                        harbor_view.close_panel();
                                        harbor_win.set_activatable(false);
                                    }
                                    HarborAction::OpenPhoneUri(uri) => {
                                        rt.spawn_blocking(move || {
                                            let _ = open_phone_link_uri(&uri);
                                        });
                                        harbor_view.close_panel();
                                    }
                                    HarborAction::Context(cact) => {
                                        harbor_view.context_menu = None;
                                        match cact {
                                            ContextAction::Focus(wh) => {
                                                rt.spawn_blocking(move || {
                                                    horizon_core::windows_mgr::focus_window(wh);
                                                });
                                            }
                                            ContextAction::Minimize(wh) => {
                                                rt.spawn_blocking(move || minimize_window(wh));
                                            }
                                            ContextAction::Close(wh) => {
                                                rt.spawn_blocking(move || close_window(wh));
                                            }
                                            ContextAction::ForceKill(pid) => {
                                                rt.spawn_blocking(move || kill_processes(&[pid]));
                                            }
                                            ContextAction::LaunchAdmin(path) => {
                                                rt.spawn_blocking(move || {
                                                    let _ = launch_app(&path, true);
                                                });
                                            }
                                            ContextAction::OpenLocation(path) => {
                                                rt.spawn_blocking(move || {
                                                    open_file_location(&path);
                                                });
                                            }
                                            ContextAction::TogglePin(path) => {
                                                let norm = path.to_ascii_lowercase();
                                                if let Ok(mut g) = shared_snap.lock() {
                                                    if let Some(pos) = g
                                                        .config
                                                        .custom_pins
                                                        .iter()
                                                        .position(|p| p.eq_ignore_ascii_case(&norm))
                                                    {
                                                        g.config.custom_pins.remove(pos);
                                                    } else {
                                                        g.config.custom_pins.push(path);
                                                    }
                                                    let _ = save_config(&g.config);
                                                    snap.config.custom_pins = g.config.custom_pins.clone();
                                                }
                                            }
                                        }
                                        harbor_gen.fetch_add(1, Ordering::Release);
                                    }
                                    HarborAction::Settings(sact) => {
                                        match sact {
                                            SettingsAction::SelectTab(t) => {
                                                harbor_view.settings_tab = t;
                                                harbor_view.settings_scroll = 0.0;
                                                harbor_view.active_settings_field = None;
                                            }
                                            SettingsAction::SetThemeMode(mode) => {
                                                if let Ok(mut g) = shared_snap.lock() {
                                                    g.config.theme_mode = mode.clone();
                                                    let _ = save_config(&g.config);
                                                    snap.config.theme_mode = mode;
                                                }
                                            }
                                            SettingsAction::ToggleRealBlur => {
                                                if let Ok(mut g) = shared_snap.lock() {
                                                    g.config.real_backdrop_blur = !g.config.real_backdrop_blur;
                                                    let _ = save_config(&g.config);
                                                    snap.config.real_backdrop_blur = g.config.real_backdrop_blur;
                                                }
                                            }
                                            SettingsAction::ToggleAutostart => {
                                                let next = !snap.autostart_enabled;
                                                if let Ok(saved) = set_autostart_enabled(next)
                                                    && let Ok(mut g) = shared_snap.lock()
                                                {
                                                    g.autostart_enabled = saved;
                                                    snap.autostart_enabled = saved;
                                                }
                                            }
                                            SettingsAction::ToggleHideTaskbar => {
                                                let next = !taskbar::is_hidden();
                                                taskbar::set_hidden(next);
                                                if let Ok(mut g) = shared_snap.lock() {
                                                    g.config.hide_native_taskbar = next;
                                                    let _ = save_config(&g.config);
                                                }
                                            }
                                            SettingsAction::ToggleSmartAutoHide => {
                                                if let Ok(mut g) = shared_snap.lock() {
                                                    g.config.smart_auto_hide = !g.config.smart_auto_hide;
                                                    let _ = save_config(&g.config);
                                                }
                                            }
                                            SettingsAction::ToggleFullscreenHide => {
                                                if let Ok(mut g) = shared_snap.lock() {
                                                    g.config.auto_hide_fullscreen = !g.config.auto_hide_fullscreen;
                                                    let _ = save_config(&g.config);
                                                }
                                            }
                                            SettingsAction::CycleHotkey => {
                                                if let Ok(mut g) = shared_snap.lock() {
                                                    g.config.hotkey_preset = match g.config.hotkey_preset.as_str() {
                                                        "alt_space" => "ctrl_space",
                                                        "ctrl_space" => "alt_q",
                                                        "alt_q" => "none",
                                                        _ => "alt_space",
                                                    }
                                                    .to_string();
                                                    set_launcher_hotkey(&g.config.hotkey_preset);
                                                    let _ = save_config(&g.config);
                                                }
                                            }
                                            SettingsAction::Toggle24h => {
                                                if let Ok(mut g) = shared_snap.lock() {
                                                    g.config.use_24h = !g.config.use_24h;
                                                    let _ = save_config(&g.config);
                                                }
                                            }
                                            SettingsAction::ToggleSeconds => {
                                                if let Ok(mut g) = shared_snap.lock() {
                                                    g.config.show_seconds = !g.config.show_seconds;
                                                    let _ = save_config(&g.config);
                                                }
                                            }
                                            SettingsAction::RestoreTaskbarNow => {
                                                taskbar::restore_native_taskbar();
                                                if let Ok(mut g) = shared_snap.lock() {
                                                    g.config.hide_native_taskbar = false;
                                                    let _ = save_config(&g.config);
                                                }
                                            }
                                            SettingsAction::OpacitySlider(rect) => {
                                                let frac = ((p.x - rect.x) / rect.w.max(1.0)).clamp(0.0, 1.0);
                                                if let Ok(mut g) = shared_snap.lock() {
                                                    g.config.glass_opacity = 0.50 + frac * 0.45;
                                                    let _ = save_config(&g.config);
                                                }
                                            }
                                            SettingsAction::SetSpring(preset) => {
                                                if let Ok(mut g) = shared_snap.lock() {
                                                    g.config.spring_preset = preset;
                                                    let _ = save_config(&g.config);
                                                }
                                            }
                                            SettingsAction::SetIconSize(sz) => {
                                                if let Ok(mut g) = shared_snap.lock() {
                                                    g.config.icon_size = sz;
                                                    let _ = save_config(&g.config);
                                                }
                                            }
                                            SettingsAction::ToggleHoverLabels => {
                                                if let Ok(mut g) = shared_snap.lock() {
                                                    g.config.show_hover_labels = !g.config.show_hover_labels;
                                                    let _ = save_config(&g.config);
                                                }
                                            }
                                            SettingsAction::ToggleQuickKill => {
                                                if let Ok(mut g) = shared_snap.lock() {
                                                    g.config.quick_kill_enabled = !g.config.quick_kill_enabled;
                                                    let _ = save_config(&g.config);
                                                }
                                            }
                                            SettingsAction::ToggleMinimizeOnClick => {
                                                if let Ok(mut g) = shared_snap.lock() {
                                                    g.config.minimize_on_click = !g.config.minimize_on_click;
                                                    let _ = save_config(&g.config);
                                                }
                                            }
                                            SettingsAction::ToggleZenith => {
                                                if let Ok(mut g) = shared_snap.lock() {
                                                    g.config.show_zenith = !g.config.show_zenith;
                                                    zenith_win.set_visible(g.config.show_zenith);
                                                    let _ = save_config(&g.config);
                                                }
                                            }
                                            SettingsAction::ToggleHarbor => {
                                                if let Ok(mut g) = shared_snap.lock() {
                                                    g.config.show_harbor = !g.config.show_harbor;
                                                    harbor_win.set_visible(g.config.show_harbor);
                                                    let _ = save_config(&g.config);
                                                }
                                            }
                                            SettingsAction::ToggleWidget(id) => {
                                                if let Ok(mut g) = shared_snap.lock() {
                                                    let ew = &mut g.config.enabled_widgets;
                                                    match id {
                                                        "clock" => ew.clock = !ew.clock,
                                                        "music" => ew.music = !ew.music,
                                                        "timers" => ew.timers = !ew.timers,
                                                        "system" => ew.system = !ew.system,
                                                        "notifications" => ew.notifications = !ew.notifications,
                                                        "shelf" => ew.shelf = !ew.shelf,
                                                        "chat" => ew.chat = !ew.chat,
                                                        _ => {}
                                                    }
                                                    let _ = save_config(&g.config);
                                                }
                                            }
                                            SettingsAction::FocusWeatherCity => {
                                                harbor_view.active_settings_field = Some(SettingsField::WeatherCity);
                                            }
                                            SettingsAction::SaveWeatherCity => {
                                                let city = harbor_view.weather_city_input.trim().to_string();
                                                if let Ok(mut g) = shared_snap.lock() {
                                                    g.config.weather_city = city.clone();
                                                    let _ = save_config(&g.config);
                                                }
                                                let snap_w = Arc::clone(&shared_snap);
                                                let z_gen_w = Arc::clone(&zenith_gen);
                                                rt.spawn(async move {
                                                    let q = (!city.is_empty()).then_some(city.as_str());
                                                    if let Ok(wx) = get_weather(q).await
                                                        && let Ok(mut g) = snap_w.lock()
                                                    {
                                                        g.weather = Some(Arc::new(wx));
                                                        z_gen_w.fetch_add(1, Ordering::Release);
                                                    }
                                                });
                                            }
                                            SettingsAction::FocusCalendarUrl => {
                                                harbor_view.active_settings_field = Some(SettingsField::CalendarUrl);
                                            }
                                            SettingsAction::AddCalendar => {
                                                let url = harbor_view.calendar_url_input.trim().to_string();
                                                if !url.is_empty() {
                                                    harbor_view.calendar_url_input.clear();
                                                    let idx = snap.config.calendars.len() + 1;
                                                    let src = horizon_core::calendar::CalendarSource {
                                                        id: format!("cal-{}", now_epoch_ms()),
                                                        name: format!("Calendario {}", idx),
                                                        url,
                                                        color: "#60A5FA".to_string(),
                                                    };
                                                    let sources = if let Ok(mut g) = shared_snap.lock() {
                                                        g.config.calendars.push(src);
                                                        let _ = save_config(&g.config);
                                                        snap.config.calendars = g.config.calendars.clone();
                                                        g.config.calendars.clone()
                                                    } else {
                                                        Vec::new()
                                                    };
                                                    let snap_c = Arc::clone(&shared_snap);
                                                    let z_gen_c = Arc::clone(&zenith_gen);
                                                    rt.spawn(async move {
                                                        if let Ok(evs) = fetch_calendar_events(sources).await
                                                            && let Ok(mut g) = snap_c.lock()
                                                        {
                                                            g.calendar_events = Arc::new(evs);
                                                            z_gen_c.fetch_add(1, Ordering::Release);
                                                        }
                                                    });
                                                }
                                            }
                                            SettingsAction::SyncCalendars => {
                                                let sources = snap.config.calendars.clone();
                                                let snap_c = Arc::clone(&shared_snap);
                                                let z_gen_c = Arc::clone(&zenith_gen);
                                                rt.spawn(async move {
                                                    if let Ok(evs) = fetch_calendar_events(sources).await
                                                        && let Ok(mut g) = snap_c.lock()
                                                    {
                                                        g.calendar_events = Arc::new(evs);
                                                        z_gen_c.fetch_add(1, Ordering::Release);
                                                    }
                                                });
                                            }
                                            SettingsAction::TogglePhoneLink => {
                                                if let Ok(mut g) = shared_snap.lock() {
                                                    g.config.show_phone_link = !g.config.show_phone_link;
                                                    let _ = save_config(&g.config);
                                                }
                                            }
                                            SettingsAction::ToggleAgyMode => {
                                                if let Ok(mut g) = shared_snap.lock() {
                                                    g.config.agy_mode = if g.config.agy_mode == "deep" { "fast".into() } else { "deep".into() };
                                                    let _ = save_config(&g.config);
                                                }
                                            }
                                            SettingsAction::ToggleNotifications => {
                                                if let Ok(mut g) = shared_snap.lock() {
                                                    g.config.show_notifications = !g.config.show_notifications;
                                                    set_notifications_enabled(g.config.show_notifications);
                                                    let _ = save_config(&g.config);
                                                }
                                            }
                                            SettingsAction::ToggleDnd => {
                                                if let Ok(mut g) = shared_snap.lock() {
                                                    g.config.dnd_enabled = !g.config.dnd_enabled;
                                                    let _ = set_dnd(g.config.dnd_enabled);
                                                    let _ = save_config(&g.config);
                                                }
                                            }
                                            SettingsAction::ToggleHudLyrics => {
                                                if let Ok(mut g) = shared_snap.lock() {
                                                    g.config.hud_lyrics = !g.config.hud_lyrics;
                                                    let _ = save_config(&g.config);
                                                }
                                            }
                                            SettingsAction::ToggleCallHud => {
                                                if let Ok(mut g) = shared_snap.lock() {
                                                    g.config.show_call_hud = !g.config.show_call_hud;
                                                    let _ = save_config(&g.config);
                                                }
                                            }
                                            SettingsAction::ToggleBluetoothHud => {
                                                if let Ok(mut g) = shared_snap.lock() {
                                                    g.config.show_bluetooth_hud = !g.config.show_bluetooth_hud;
                                                    let _ = save_config(&g.config);
                                                }
                                            }
                                            SettingsAction::FocusDiscordClientId => {
                                                harbor_view.active_settings_field = Some(SettingsField::DiscordClientId);
                                            }
                                            SettingsAction::FocusDiscordSecret => {
                                                harbor_view.active_settings_field = Some(SettingsField::DiscordSecret);
                                            }
                                            SettingsAction::ConnectDiscord => {
                                                let cid = harbor_view.discord_client_id_input.trim().to_string();
                                                let sec = harbor_view.discord_secret_input.trim().to_string();
                                                harbor_view.discord_secret_input.clear();
                                                if let Ok(mut g) = shared_snap.lock() {
                                                    g.config.discord_client_id = cid.clone();
                                                    g.discord_status = Some("Conectando…".into());
                                                    let _ = save_config(&g.config);
                                                }
                                                let snap_d = Arc::clone(&shared_snap);
                                                let h_gen_d = Arc::clone(&harbor_gen);
                                                rt.spawn(async move {
                                                    let sec_opt = (!sec.is_empty()).then_some(sec.as_str());
                                                    let msg = match connect_discord_rpc(&cid, sec_opt).await {
                                                        Ok(r) => format!("Conectado: {}", r.username),
                                                        Err(e) => format!("Error: {}", e),
                                                    };
                                                    if let Ok(mut g) = snap_d.lock() {
                                                        g.discord_status = Some(msg);
                                                        h_gen_d.fetch_add(1, Ordering::Release);
                                                    }
                                                });
                                            }
                                            SettingsAction::DisconnectDiscord => {
                                                disconnect_discord_rpc();
                                                if let Ok(mut g) = shared_snap.lock() {
                                                    g.discord_voice = Arc::new(Default::default());
                                                    g.discord_status = Some("Desconectado".into());
                                                }
                                            }
                                        }
                                        zenith_gen.fetch_add(1, Ordering::Release);
                                        harbor_gen.fetch_add(1, Ordering::Release);
                                    }
                                    HarborAction::MasterMute => {
                                        let notify = Arc::clone(&audio_refresh_notify);
                                        rt.spawn_blocking(move || {
                                            let _ = toggle_master_mute();
                                            notify.notify_one();
                                        });
                                    }
                                    HarborAction::SessionMute(pid) => {
                                        let notify = Arc::clone(&audio_refresh_notify);
                                        rt.spawn_blocking(move || {
                                            let _ = toggle_session_mute(pid);
                                            notify.notify_one();
                                        });
                                    }
                                    HarborAction::SetOutputDevice(id) => {
                                        let notify = Arc::clone(&audio_refresh_notify);
                                        rt.spawn_blocking(move || {
                                            let _ = set_default_audio_device(&id);
                                            notify.notify_one();
                                        });
                                    }
                                    HarborAction::MasterVolume(rect) => {
                                        let frac =
                                            ((p.x - rect.x) / rect.w.max(1.0)).clamp(0.0, 1.0);
                                        let lvl = (frac * 100.0).round() as u32;
                                        let notify = Arc::clone(&audio_refresh_notify);
                                        rt.spawn_blocking(move || {
                                            let _ = set_master_volume(lvl);
                                            notify.notify_one();
                                        });
                                    }
                                    HarborAction::SessionVolume { pid, rect } => {
                                        let frac =
                                            ((p.x - rect.x) / rect.w.max(1.0)).clamp(0.0, 1.0);
                                        let lvl = (frac * 100.0).round() as u32;
                                        let notify = Arc::clone(&audio_refresh_notify);
                                        rt.spawn_blocking(move || {
                                            let _ = set_session_volume(pid, lvl);
                                            notify.notify_one();
                                        });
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
                            const VK_O: u32 = 0x4F;
                            const VK_V: u32 = 0x56;
                            match vk {
                                VK_ESCAPE => {
                                    harbor_view.close_panel();
                                    harbor_win.set_activatable(false);
                                }
                                VK_UP => harbor_view.move_selection(-1),
                                VK_DOWN => harbor_view.move_selection(1),
                                VK_O if harbor_view.panel == HarborPanel::Launcher
                                    && horizon_ui::window::is_ctrl_down() =>
                                {
                                    if let Some(entry) =
                                        harbor_view.search_results.get(harbor_view.selected_idx)
                                        && let SearchEntryKind::App { ref path, .. } = entry.kind
                                    {
                                        open_file_location(path);
                                    }
                                }
                                VK_V if harbor_view.panel == HarborPanel::Launcher
                                    && horizon_ui::window::is_ctrl_down() =>
                                {
                                    if let Some(clip) = read_clipboard_text() {
                                        harbor_view.query.push_str(clip.trim());
                                        harbor_view.refresh_search(&snap);
                                    }
                                }
                                VK_V if harbor_view.panel == HarborPanel::Settings
                                    && horizon_ui::window::is_ctrl_down() =>
                                {
                                    if let Some(field) = harbor_view.active_settings_field
                                        && let Some(clip) = read_clipboard_text()
                                    {
                                        let target = match field {
                                            SettingsField::WeatherCity => &mut harbor_view.weather_city_input,
                                            SettingsField::CalendarUrl => &mut harbor_view.calendar_url_input,
                                            SettingsField::DiscordClientId => &mut harbor_view.discord_client_id_input,
                                            SettingsField::DiscordSecret => &mut harbor_view.discord_secret_input,
                                        };
                                        target.push_str(clip.trim());
                                    }
                                }
                                VK_RETURN if harbor_view.panel == HarborPanel::Launcher => {
                                    if let Some(prompt) = harbor_view.agy_prompt_from_query() {
                                        if let Ok(mut g) = shared_snap.lock() {
                                            g.agy.quick_streaming = true;
                                            g.agy.quick_reply.clear();
                                            snap.agy = g.agy.clone();
                                        }
                                        let mode = snap.config.agy_mode.clone();
                                        let model = snap.config.agy_model.clone();
                                        let outer_tx = agy_tx.clone();
                                        rt.spawn(async move {
                                            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
                                            let fwd = outer_tx.clone();
                                            tokio::spawn(async move {
                                                while let Some(ev) = rx.recv().await {
                                                    let _ = fwd.send((true, ev));
                                                }
                                            });
                                            if let Err(err) = send_prompt(prompt, mode, model, tx).await {
                                                let _ = outer_tx.send((true, AgyStreamEvent::Error { message: err }));
                                            }
                                        });
                                    } else {
                                        let admin = horizon_ui::window::is_ctrl_shift_down();
                                        let entry = harbor_view
                                            .search_results
                                            .get(harbor_view.selected_idx)
                                            .cloned();
                                        execute_search_entry(entry, admin, &shared_snap, &rt);
                                        harbor_view.close_panel();
                                        harbor_win.set_activatable(false);
                                    }
                                }
                                _ => {}
                            }
                        }
                        WindowEvent::FocusLost if harbor_view.panel == HarborPanel::Launcher => {
                            harbor_view.close_panel();
                            harbor_win.set_activatable(false);
                        }
                        WindowEvent::MouseWheel(delta) => {
                            if harbor_view.handle_wheel(delta) {
                                harbor_gen.fetch_add(1, Ordering::Release);
                            }
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }

        // Expire live notification banner after timeout
        if snap
            .live_banner
            .as_ref()
            .map(|b| Instant::now() >= b.expires_at)
            .unwrap_or(false)
        {
            if let Ok(mut g) = shared_snap.lock() {
                g.live_banner = None;
                snap.live_banner = None;
            }
            zenith_gen.fetch_add(1, Ordering::Release);
        }

        // Strict dynamic click-through using real OS WS_EX_LAYERED | WS_EX_TRANSPARENT.
        // Never include peek strips or drag boxes here: GetCursorPos() still reveals hidden bars
        // inside tick() without stealing clicks from browser tabs or maximized app edges.
        let z_cursor = zenith_win.cursor_pos_logical();
        let z_peek = zenith_view.wants_peek(&snap, z_cursor);
        let z_interactive = zenith_view.dragging_scrubber
            || z_cursor.map(|p| zenith_view.has_hit(p)).unwrap_or(false);
        zenith_win.set_click_through(!z_interactive);

        let h_cursor = harbor_win.cursor_pos_logical();
        let h_peek = harbor_view.wants_peek(&snap, h_cursor);
        let h_interactive = harbor_view.dragging_master
            || harbor_view.dragging_pid.is_some()
            || h_cursor.map(|p| harbor_view.has_hit(p)).unwrap_or(false);
        harbor_win.set_click_through(!h_interactive);

        // Close Audio/Launcher/Settings panel or context menu cleanly when clicking outside its glass bounds
        let lbutton_down = is_left_mouse_down();
        if lbutton_down
            && !was_lbutton_down
            && !h_interactive
            && !z_interactive
            && !suppress_outside_close
            && (harbor_view.panel != HarborPanel::None || harbor_view.context_menu.is_some())
        {
            harbor_view.close_panel();
            harbor_win.set_activatable(false);
            h_had_event = true;
        }
        // Collapse expanded Zenith card when clicking outside it
        if lbutton_down
            && !was_lbutton_down
            && !z_interactive
            && zenith_view.expanded
            && !z_had_event
        {
            zenith_view.expanded = false;
            zenith_view.chat_focused = false;
            zenith_win.set_activatable(false);
            z_had_event = true;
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
        let z_sb_fade = zenith_view.scrollbar_needs_fade();
        let h_sb_fade = harbor_view.scrollbar_needs_fade();

        zenith_view.tick(dt, &snap, z_cursor);
        harbor_view.tick(dt, &snap, h_cursor);

        let z_now_hidden = zenith_view.is_fully_hidden();
        let h_now_hidden = harbor_view.is_fully_hidden();
        if z_was_hidden && !z_now_hidden {
            zenith_win.reinforce_topmost();
        }
        if h_was_hidden && !h_now_hidden {
            harbor_win.reinforce_topmost();
        }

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
            || z_sb_fade
            || z_cursor_relevant
            || (z_was_hidden != z_now_hidden)
            || (!z_now_hidden && time_changed);
        let harbor_dirty = first_frame
            || h_had_event
            || cur_h_gen != last_h_gen
            || h_anim
            || h_sb_fade
            || h_cursor_relevant
            || (h_was_hidden != h_now_hidden)
            || tooltip_ready;

        // Lazy-load heavy caches only when the user actually opens the corresponding panel/tab
        // When right-click opens context menu on compact dock, anchor cursor inside resized bounds next frame
        // Preload installed apps + first 8 launcher icons gently after startup (or immediately if Launcher opens)
        if (harbor_view.panel == HarborPanel::Launcher
            || app_started_at.elapsed() >= Duration::from_secs(2))
            && !apps_loaded.swap(true, Ordering::AcqRel)
        {
            let snap_a = Arc::clone(&shared_snap);
            let h_gen_a = Arc::clone(&harbor_gen);
            rt.spawn(async move {
                let apps = tokio::task::spawn_blocking(|| {
                    let list = get_installed_apps(true);
                    for app in list.iter().take(8) {
                        let _ = get_launcher_icon_with_key(
                            &app.path,
                            app.target_exe.as_deref(),
                            &app.icon_key,
                        );
                    }
                    list
                })
                .await
                .unwrap_or_default();
                if let Ok(mut g) = snap_a.lock() {
                    g.installed_apps = Arc::new(apps);
                    h_gen_a.fetch_add(1, Ordering::Release);
                }
            });
        }
        if harbor_view.panel == HarborPanel::Launcher
            && snap.installed_apps.len() != last_installed_apps_len
        {
            last_installed_apps_len = snap.installed_apps.len();
            harbor_view.refresh_search(&snap);
            harbor_gen.fetch_add(1, Ordering::Release);
        }
        if harbor_view.panel == HarborPanel::Launcher {
            if launcher_icons_requested.len() > 512 {
                launcher_icons_requested.clear();
            }
            let mut batch: Vec<(String, Option<String>, String)> = Vec::new();
            for entry in harbor_view
                .search_results
                .iter()
                .skip(harbor_view.launcher_scroll)
                .take(10)
            {
                if let SearchEntryKind::App {
                    ref path,
                    ref target_exe,
                    ref icon_key,
                } = entry.kind
                    && get_cached_icon(icon_key).is_none()
                    && launcher_icons_requested.insert(icon_key.clone())
                {
                    batch.push((path.clone(), target_exe.clone(), icon_key.clone()));
                }
            }
            if !batch.is_empty() {
                let h_gen_ic = Arc::clone(&harbor_gen);
                rt.spawn(async move {
                    let h_gen_prog = Arc::clone(&h_gen_ic);
                    let loaded_any = tokio::task::spawn_blocking(move || {
                        let mut count = 0usize;
                        for (path, target_exe, icon_key) in batch {
                            if get_launcher_icon_with_key(
                                &path,
                                target_exe.as_deref(),
                                &icon_key,
                            )
                            .is_some()
                            {
                                count += 1;
                                if count.is_multiple_of(2) {
                                    h_gen_prog.fetch_add(1, Ordering::Release);
                                }
                            }
                        }
                        count > 0
                    })
                    .await
                    .unwrap_or(false);
                    if loaded_any {
                        h_gen_ic.fetch_add(1, Ordering::Release);
                    }
                });
            }
        }
        if harbor_view.panel == HarborPanel::PhoneLink
            && !phone_apps_loaded.swap(true, Ordering::AcqRel)
        {
            let snap_p = Arc::clone(&shared_snap);
            let h_gen_p = Arc::clone(&harbor_gen);
            rt.spawn(async move {
                let pa = tokio::task::spawn_blocking(get_phone_link_apps)
                    .await
                    .unwrap_or_default();
                if let Ok(mut g) = snap_p.lock() {
                    g.phone_apps = Arc::new(pa);
                    h_gen_p.fetch_add(1, Ordering::Release);
                }
            });
        }
        if zenith_view.expanded
            && zenith_view.tab == zenith_view::ZenithTab::Shelf
            && !shelf_loaded.swap(true, Ordering::AcqRel)
        {
            let snap_s = Arc::clone(&shared_snap);
            let z_gen_s = Arc::clone(&zenith_gen);
            rt.spawn(async move {
                let items = tokio::task::spawn_blocking(get_shelf_items)
                    .await
                    .unwrap_or_default();
                if let Ok(mut g) = snap_s.lock() {
                    g.shelf_items = Arc::new(items);
                    z_gen_s.fetch_add(1, Ordering::Release);
                }
            });
        }
        if zenith_view.expanded
            && zenith_view.tab == zenith_view::ZenithTab::Notifications
            && !notif_history_loaded.swap(true, Ordering::AcqRel)
        {
            notif_refresh_notify.notify_one();
        }

        let mut custom_pin_batch: Vec<String> = Vec::new();
        for raw_path in &snap.config.custom_pins {
            let norm = raw_path.trim().to_ascii_lowercase();
            if !norm.is_empty()
                && get_cached_icon(&norm).is_none()
                && custom_pin_icons_requested.insert(norm)
            {
                custom_pin_batch.push(raw_path.clone());
            }
        }
        if !custom_pin_batch.is_empty() {
            let h_gen_cp = Arc::clone(&harbor_gen);
            rt.spawn_blocking(move || {
                let mut any = false;
                for p in custom_pin_batch {
                    if horizon_core::icons::get_icon_for_path(&p).is_some() {
                        any = true;
                    }
                }
                if any {
                    h_gen_cp.fetch_add(1, Ordering::Release);
                }
            });
        }

        if zenith_dirty && snap.config.show_zenith {
            zenith_gpu.begin_draw();
            zenith_view.render(&mut zenith_gpu, &snap, z_cursor);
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

        // Trim DXGI/driver caches & OS working set after startup, panel close, or every 60s idle
        let z_closed_now = prev_z_expanded && !zenith_view.expanded && !z_anim;
        let h_panel_open = harbor_view.panel != HarborPanel::None || harbor_view.context_menu.is_some();
        let h_closed_now = prev_h_panel_open && !h_panel_open && !h_anim;
        if !z_anim {
            prev_z_expanded = zenith_view.expanded;
        }
        if !h_anim {
            prev_h_panel_open = h_panel_open;
        }
        let startup_trim_due = !did_startup_trim && app_started_at.elapsed() >= Duration::from_secs(6);
        let periodic_trim_due = !z_anim && !h_anim && last_trim_at.elapsed() >= Duration::from_secs(60);
        if startup_trim_due || z_closed_now || h_closed_now || periodic_trim_due {
            did_startup_trim = true;
            last_trim_at = Instant::now();
            if z_now_hidden && h_now_hidden {
                gpu_ctx.clear_bitmap_cache();
            }
            gpu_ctx.trim();
            watchdog::trim_process_working_set();
        }

        first_frame = false;

        // Publish lightweight state hints back to background polling threads
        audio_open_flag.store(harbor_view.panel == HarborPanel::Audio, Ordering::Relaxed);
        zenith_hidden_flag.store(z_now_hidden, Ordering::Relaxed);
        dock_w_x10.store(
            (harbor_view.last_dock_w * 10.0).round().max(2000.0) as u32,
            Ordering::Relaxed,
        );

        let cursor_near_z = z_cursor
            .map(|p| p.x >= 0.0 && p.x <= ZENITH_WIN_W && p.y >= 0.0 && p.y <= ZENITH_WIN_H)
            .unwrap_or(false);
        let cursor_near_h = h_cursor
            .map(|p| p.x >= 0.0 && p.x <= HARBOR_WIN_W && p.y >= 0.0 && p.y <= HARBOR_WIN_H)
            .unwrap_or(false);
        let any_anim = z_anim || h_anim;
        let sleep_ms = if any_anim {
            8
        } else if cursor_near_z || cursor_near_h {
            12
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
fn persist_agy_chat(messages: &[state::ChatMessage], mode: &str) {
    let chat = horizon_core::antigravity::SharedAgyChat {
        version: horizon_core::timers::now_epoch_ms(),
        conversation_id: None,
        mode: mode.to_string(),
        messages: messages
            .iter()
            .map(|m| horizon_core::antigravity::SharedAgyMessage {
                id: String::new(),
                role: m.role.clone(),
                text: m.text.clone(),
                actions: m.actions.iter().map(|a| a.raw.clone()).collect(),
            })
            .collect(),
    };
    horizon_core::antigravity::save_shared_chat(&chat);
}

#[cfg(windows)]
fn execute_search_entry(
    entry: Option<horizon_core::launcher::SearchEntry>,
    as_admin: bool,
    shared: &std::sync::Arc<std::sync::Mutex<state::AppSnapshot>>,
    rt: &tokio::runtime::Runtime,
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
            rt.spawn_blocking(move || {
                let _ = launch_app(&url, false);
            });
        }
        SearchEntryKind::Window { hwnd, .. } => {
            rt.spawn_blocking(move || {
                focus_window(hwnd);
            });
        }
        SearchEntryKind::App { path, .. } => {
            if let Ok(mut g) = shared.lock() {
                record_launch_frecency(&mut g.config, &path);
            }
            rt.spawn_blocking(move || {
                let _ = launch_app(&path, as_admin);
            });
        }
        SearchEntryKind::System { action } => {
            rt.spawn_blocking(move || {
                let _ = run_system_action(&action);
            });
        }
    }
}

fn main() {
    #[cfg(windows)]
    {
        if let Err(err) = run_windows_app() {
            horizon_core::watchdog::log_crash("FATAL_ERR", &err);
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
