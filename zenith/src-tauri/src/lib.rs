mod accent;
mod antigravity;
mod bluetooth;
mod calendar;
mod call;
mod discord_rpc;
mod media;
mod mem_opt;
mod notifications;
mod overlay;
mod screen;
mod secrets;
mod shelf;
mod storage;
mod system_stats;

use tauri::{DragDropEvent, Emitter, Manager, WindowEvent};

/// Ensures only one freeNusa instance can run at a time (prevents duplicate overlapping pills
/// if Windows Autostart, Startup folder, and/or manual launch fire together).
#[cfg(windows)]
fn acquire_single_instance() -> bool {
    use std::sync::OnceLock;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS};
    use windows::Win32::System::Threading::CreateMutexW;

    static MUTEX_HOLD: OnceLock<isize> = OnceLock::new();

    let name: Vec<u16> = "Local\\Zenith_MainInstance_v1\0"
        .encode_utf16()
        .collect();
    unsafe {
        let Ok(handle) = CreateMutexW(None, false, PCWSTR(name.as_ptr())) else {
            return true;
        };
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = CloseHandle(handle);
            return false;
        }
        let _ = MUTEX_HOLD.set(handle.0 as isize);
        true
    }
}

#[cfg(not(windows))]
fn acquire_single_instance() -> bool {
    true
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    if !acquire_single_instance() {
        return;
    }

    mem_opt::init_compact_async_runtime();

    tauri::Builder::default()
        .setup(|app| {
            if cfg!(debug_assertions) {
                app.handle().plugin(
                    tauri_plugin_log::Builder::default()
                        .level(log::LevelFilter::Info)
                        .build(),
                )?;
            }

            if let Some(window) = app.get_webview_window("main") {
                overlay::position_top_center(&window, overlay::WINDOW_WIDTH, overlay::WINDOW_HEIGHT);
                overlay::apply_tool_window_style(&window);
                overlay::enforce_click_through(&window, true);
                overlay::apply_low_memory_mode(&window);
            }

            overlay::setup_tray(app.handle())?;
            overlay::start_fullscreen_watcher(app.handle().clone());
            overlay::start_hit_test_watcher(app.handle().clone());
            call::start_camera_monitor();
            notifications::start_notification_watcher(app.handle().clone());

            Ok(())
        })
        .on_window_event(|window, event| match event {
            WindowEvent::Focused(false) => {
                let _ = window.emit("overlay-blur", ());
            }
            WindowEvent::DragDrop(ev) => match ev {
                DragDropEvent::Enter { .. } | DragDropEvent::Over { .. } => {
                    if !overlay::is_outbound_drag_active() {
                        overlay::set_file_drag_active(true);
                    }
                }
                DragDropEvent::Leave | DragDropEvent::Drop { .. } => {
                    overlay::set_file_drag_active(false);
                }
                _ => {}
            },
            _ => {}
        })
        .invoke_handler(tauri::generate_handler![
            overlay::set_overlay_expanded,
            overlay::update_pill_bounds,
            overlay::set_auto_hide_fullscreen,
            overlay::set_notification_banner_visible,
            overlay::set_incoming_call_visible,
            overlay::set_call_panel_visible,
            overlay::set_music_panel_visible,
            overlay::get_autostart_enabled,
            overlay::set_autostart_enabled,
            bluetooth::get_bluetooth_devices,
            calendar::fetch_calendar_events,
            call::get_call_state,
            call::toggle_mic_mute,
            call::toggle_deafen,
            call::focus_call_window,
            discord_rpc::connect_discord_rpc,
            discord_rpc::reconnect_discord_rpc,
            discord_rpc::disconnect_discord_rpc,
            discord_rpc::get_discord_voice_state,
            discord_rpc::discord_toggle_mute,
            discord_rpc::discord_toggle_deafen,
            secrets::get_discord_secret_status,
            secrets::save_discord_client_secret,
            secrets::clear_discord_secrets,
            secrets::migrate_legacy_discord_secrets,
            media::get_media_state,
            media::media_control,
            media::media_seek,
            media::fetch_lyrics,
            notifications::set_notifications_enabled,
            notifications::get_do_not_disturb,
            notifications::set_do_not_disturb,
            notifications::get_notification_history,
            notifications::trigger_test_notification,
            notifications::trigger_test_incoming_call,
            notifications::suppress_incoming_call_alerts,
            notifications::respond_incoming_call,
            notifications::open_notification_app,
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
            antigravity::poll_external_timer_cmd,
            screen::capture_screen_for_agy,
            screen::capture_window_for_agy,
            shelf::get_shelf_items,
            shelf::add_shelf_paths,
            shelf::remove_shelf_item,
            shelf::clear_shelf_items,
            shelf::open_shelf_item,
            shelf::reveal_shelf_item,
            shelf::pick_shelf_entries,
            shelf::get_shelf_thumbnail,
            shelf::get_shelf_preview,
            shelf::start_shelf_drag,
            system_stats::get_system_stats,
            system_stats::get_weather,
            storage::load_persisted_store,
            storage::save_persisted_entries,
            accent::get_windows_accent,
        ])
        .run(tauri::generate_context!())
        .expect("error while building tauri application");
}
