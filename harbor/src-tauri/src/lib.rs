mod accent;
mod antigravity;
mod audio;
mod hotkey;
mod icons;
mod launcher;
mod mem_opt;
mod overlay;
mod phone_link;
mod screen;
mod storage;
mod taskbar;
mod watchdog;
mod windows_mgr;

use tauri::{Emitter, Manager, RunEvent, WindowEvent};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Lightweight self-watchdog mode: blocks on parent PID exit and auto-restarts on crashes.
    if watchdog::run_if_watchdog_mode() {
        return;
    }

    // Prevent duplicate main freeDock instances.
    if !watchdog::acquire_single_instance() {
        return;
    }

    mem_opt::init_compact_async_runtime();
    // Guarantee the native Windows taskbar is always restored even on an unexpected panic
    let prev_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        taskbar::restore_native_taskbar();
        prev_hook(info);
    }));

    let app = tauri::Builder::default()
        .setup(|app| {
            if cfg!(debug_assertions) {
                app.handle().plugin(
                    tauri_plugin_log::Builder::default()
                        .level(log::LevelFilter::Info)
                        .build(),
                )?;
            }

            if let Some(window) = app.get_webview_window("main") {
                overlay::position_bottom_center(&window);
                overlay::apply_tool_window_style(&window);
                overlay::enforce_click_through(&window, true);
                overlay::apply_low_memory_mode(&window);
                overlay::attach_webview_hotkey_guard(&window);
            }

            overlay::setup_tray(app.handle())?;
            overlay::start_dock_watcher(app.handle().clone());
            windows_mgr::start_windows_watcher(app.handle().clone());
            hotkey::start_hotkey_listener(app.handle().clone());
            launcher::prewarm_apps_cache();
            watchdog::spawn_self_watchdog();

            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::Focused(false) = event {
                let _ = window.emit("dock-blur", ());
            }
        })
        .invoke_handler(tauri::generate_handler![
            overlay::update_hit_bounds,
            overlay::set_launcher_open,
            overlay::restore_prev_focus,
            overlay::set_smart_auto_hide,
            overlay::set_auto_hide_fullscreen,
            overlay::get_autostart_enabled,
            overlay::set_autostart_enabled,
            taskbar::set_hide_native_taskbar,
            taskbar::get_hide_native_taskbar,
            taskbar::restore_windows_taskbar,
            hotkey::set_launcher_hotkey,
            windows_mgr::get_open_windows,
            windows_mgr::focus_or_toggle_window,
            windows_mgr::focus_window,
            windows_mgr::close_window,
            windows_mgr::kill_process,
            windows_mgr::launch_app,
            windows_mgr::open_app_location,
            windows_mgr::toggle_show_desktop,
            launcher::get_installed_apps,
            launcher::get_windows_pinned_apps,
            launcher::get_app_icon,
            launcher::run_system_action,
            antigravity::list_agy_models,
            antigravity::send_agy_message,
            antigravity::warm_agy_worker,
            antigravity::stop_agy_message,
            antigravity::reset_agy_worker,
            antigravity::load_shared_agy_chat,
            antigravity::save_shared_agy_chat,
            antigravity::get_agy_live_state,
            antigravity::get_pc_context_preview,
            antigravity::execute_horizon_action,
            screen::capture_screen_for_agy,
            screen::capture_window_for_agy,
            phone_link::get_phone_link_state,
            phone_link::get_phone_link_apps,
            phone_link::open_phone_link_uri,
            audio::get_audio_state,
            audio::set_default_audio_device,
            audio::set_master_volume,
            audio::toggle_master_mute,
            audio::set_session_volume,
            audio::toggle_session_mute,
            audio::get_power_status,
            storage::load_persisted_store,
            storage::save_persisted_entries,
            storage::get_do_not_disturb,
            storage::set_do_not_disturb,
            storage::open_windows_dnd_settings,
            accent::get_windows_accent,
        ])
        .build(tauri::generate_context!())
        .expect("error while building Harbor");

    app.run(|_app_handle, event| {
        if let RunEvent::Exit | RunEvent::ExitRequested { .. } = event {
            taskbar::restore_native_taskbar();
        }
    });
}
