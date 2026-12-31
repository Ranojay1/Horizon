use crate::state::AppSnapshot;
use horizon_core::icons;
use horizon_core::launcher::SearchEntryKind;
use horizon_core::storage::HorizonConfig;
use horizon_ui::color::{Color, nested_radius};
use horizon_ui::d2d::{FontKind, GpuSurface, TextAlign};
use horizon_ui::geom::{Point, Rect};
use horizon_ui::icons_vec::{VectorIcon, draw_vector_icon};

use crate::harbor_view::{
    HarborAction, HarborView, LAUNCHER_ROW_GAP, LAUNCHER_ROW_H, LAUNCHER_VISIBLE_ROWS,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    General,
    Harbor,
    Zenith,
}

#[derive(Debug, Clone)]
pub enum SettingsAction {
    SelectTab(SettingsTab),
    SetThemeMode(String),
    ToggleRealBlur,
    ToggleAutostart,
    ToggleHideTaskbar,
    ToggleSmartAutoHide,
    ToggleFullscreenHide,
    CycleHotkey,
    Toggle24h,
    ToggleSeconds,
    RestoreTaskbarNow,
    OpacitySlider(Rect),
    SetSpring(String),
    SetIconSize(String),
    ToggleHoverLabels,
    ToggleQuickKill,
    ToggleMinimizeOnClick,
    ToggleZenith,
    ToggleHarbor,
    ToggleWidget(&'static str),
    FocusWeatherCity,
    SaveWeatherCity,
    FocusCalendarUrl,
    AddCalendar,
    SyncCalendars,
    TogglePhoneLink,
    ToggleAgyMode,
    ToggleNotifications,
    ToggleDnd,
    ToggleHudLyrics,
    ToggleCallHud,
    ToggleBluetoothHud,
    FocusDiscordClientId,
    FocusDiscordSecret,
    ConnectDiscord,
    DisconnectDiscord,
}

#[inline]
fn origin_aware_x(origin_x: f32, rest_x: f32, w: f32, prog: f32, win_w: f32) -> f32 {
    let rest_cx = rest_x + w * 0.5;
    let cx = origin_x + (rest_cx - origin_x) * prog;
    (cx - w * 0.5).clamp(12.0, (win_w - w - 12.0).max(12.0))
}

pub fn render_launcher(
    view: &mut HarborView,
    gpu: &mut GpuSurface,
    snap: &AppSnapshot,
    dock_rect: Rect,
    prog: f32,
    cursor: Option<Point>,
) {
    let (win_w, _) = gpu.logical_size();
    let t = gpu.theme();
    let sc = 0.92 + 0.08 * prog;
    let w = 556.0 * sc;
    let h = 424.0 * sc;
    let rest_x = dock_rect.center_x() - w * 0.5;
    let x = origin_aware_x(view.panel_origin_x, rest_x, w, prog, win_w);
    let y = dock_rect.y - 12.0 - h + (1.0 - prog) * 18.0;
    let panel = Rect::new(x, y, w, h);
    view.last_panel_rect = Some(panel);
    let pad = 12.0;
    let radius = 20.0;
    let row_r = nested_radius(radius, pad);

    gpu.draw_glass_panel(
        panel,
        radius,
        (snap.config.glass_opacity + 0.06).min(0.95) * prog,
        snap.accent.rgb,
        0.0,
    );
    view.hit_map.push(panel, HarborAction::PanelBg);
    gpu.push_clip(panel.inset(1.0));

    let is_agy_query = view.is_agy_query();
    let search_r = Rect::new(panel.x + pad + 4.0, panel.y + 8.0, panel.w - (pad + 4.0) * 2.0, 42.0);
    draw_vector_icon(
        gpu,
        if is_agy_query { VectorIcon::Sparkles } else { VectorIcon::Search },
        Rect::new(search_r.x + 2.0, search_r.center_y() - 9.0, 18.0, 18.0),
        if is_agy_query {
            Color::from_rgb_f32(snap.accent.rgb, prog)
        } else {
            t.text_muted.with_alpha(t.text_muted.a * prog)
        },
    );

    let display_q = if view.query.is_empty() {
        "Buscar apps, cálculos, URLs o «?pregunta» para IA…".to_string()
    } else {
        format!("{}│", view.query)
    };
    gpu.draw_text(
        &display_q,
        Rect::new(search_r.x + 30.0, search_r.y, search_r.w - 34.0, search_r.h),
        14.0,
        if view.query.is_empty() {
            t.text_muted.with_alpha(t.text_muted.a * prog)
        } else {
            t.text_primary.with_alpha(t.text_primary.a * prog)
        },
        FontKind::Body,
        TextAlign::Left,
    );

    let div_y = search_r.bottom() + 4.0;
    gpu.draw_hairline_h(panel.x + pad, panel.right() - pad, div_y);

    let list_top = div_y + 8.0;
    let sb_hover = cursor
        .map(|c| panel.contains(c) && c.x >= panel.right() - 18.0)
        .unwrap_or(false);
    let sb_alpha = view.launcher_sb_alpha.value.clamp(0.0, 1.0) * prog;

    if is_agy_query {
        let reply = if snap.agy.quick_streaming {
            if snap.agy.quick_reply.is_empty() {
                "Antigravity está pensando…".to_string()
            } else {
                snap.agy.quick_reply.clone()
            }
        } else if snap.agy.quick_reply.is_empty() {
            "Pulsa Enter para preguntar a Antigravity…".to_string()
        } else {
            snap.agy.quick_reply.clone()
        };
        let reply_area = Rect::new(
            panel.x + pad + 6.0,
            list_top + 4.0,
            panel.w - pad * 2.0 - 20.0,
            (panel.bottom() - 68.0 - list_top).max(40.0),
        );
        let text_h = gpu.measure_text_wrapped_height(&reply, reply_area.w, 12.0, FontKind::Body);
        view.agy_quick_max_scroll = (text_h - reply_area.h).max(0.0);
        view.agy_quick_scroll = view.agy_quick_scroll.clamp(0.0, view.agy_quick_max_scroll);

        gpu.push_clip(reply_area);
        gpu.draw_text_wrapped(
            &reply,
            Rect::new(
                reply_area.x,
                reply_area.y - view.agy_quick_scroll,
                reply_area.w,
                text_h + 8.0,
            ),
            12.0,
            if snap.agy.quick_reply.is_empty() {
                t.text_muted.with_alpha(t.text_muted.a * prog)
            } else {
                t.text_primary.with_alpha(0.95 * prog)
            },
            FontKind::Body,
            TextAlign::Left,
        );
        gpu.pop_clip();

        if view.agy_quick_max_scroll > 1.0 && reply_area.h > 12.0 && text_h > 1.0 {
            let track_r = Rect::new(panel.right() - 10.0, reply_area.y + 2.0, 6.0, reply_area.h - 4.0);
            gpu.draw_scrollbar(
                track_r,
                reply_area.h / text_h,
                view.agy_quick_scroll / view.agy_quick_max_scroll,
                sb_alpha,
                sb_hover,
            );
        }
    } else {
        let list_bottom = panel.bottom() - 66.0;
        let has_scrollbar = view.search_results.len() > LAUNCHER_VISIBLE_ROWS;
        let row_w = panel.w - pad * 2.0 - if has_scrollbar { 8.0 } else { 0.0 };
        if !view.search_results.is_empty() {
            let sel_rect = Rect::new(
                panel.x + pad,
                list_top + view.selection_y.value,
                row_w,
                LAUNCHER_ROW_H,
            );
            if sel_rect.y >= list_top - 2.0 && sel_rect.bottom() <= list_bottom {
                gpu.fill_rounded_rect(
                    sel_rect,
                    row_r,
                    t.surface_hover.with_alpha(t.surface_hover.a * prog),
                );
            }
        }

        let mut ry = list_top;
        for (i, entry) in view
            .search_results
            .iter()
            .enumerate()
            .skip(view.launcher_scroll)
            .take(LAUNCHER_VISIBLE_ROWS)
        {
            if ry + LAUNCHER_ROW_H > list_bottom {
                break;
            }
            let row = Rect::new(panel.x + pad, ry, row_w, LAUNCHER_ROW_H);
            view.last_launcher_rows.push((i, row));

            let icon_r = Rect::new(row.x + 10.0, row.center_y() - 11.0, 22.0, 22.0);
            let is_app = matches!(entry.kind, SearchEntryKind::App { .. });
            match &entry.kind {
                SearchEntryKind::App { icon_key, .. } => {
                    if let Some(bmp) = icons::get_cached_icon(icon_key) {
                        gpu.draw_bgra_bitmap(icon_key, &bmp, icon_r, prog);
                    } else {
                        let initial = entry
                            .title
                            .chars()
                            .next()
                            .map(|c| c.to_uppercase().to_string())
                            .unwrap_or_else(|| "A".to_string());
                        gpu.fill_rounded_rect(
                            icon_r,
                            6.0,
                            t.surface_active.with_alpha(t.surface_active.a * prog),
                        );
                        gpu.draw_text(
                            &initial,
                            icon_r,
                            11.5,
                            t.text_primary.with_alpha(t.text_primary.a * prog),
                            FontKind::DisplaySemiBold,
                            TextAlign::Center,
                        );
                    }
                }
                SearchEntryKind::Calc { .. } => {
                    gpu.fill_rounded_rect(icon_r, 6.0, Color::from_rgb_f32(snap.accent.rgb, 0.24 * prog));
                    gpu.draw_text("=", icon_r, 13.0, t.text_primary.with_alpha(prog), FontKind::Mono, TextAlign::Center);
                }
                _ => {
                    gpu.fill_rounded_rect(
                        icon_r,
                        6.0,
                        t.surface_subtle.with_alpha(t.surface_subtle.a * 1.4 * prog),
                    );
                    gpu.draw_text(&entry.badge[..1], icon_r, 10.5, t.text_secondary.with_alpha(prog), FontKind::Mono, TextAlign::Center);
                }
            }

            let right_reserve = if is_app { 108.0 } else { 82.0 };
            gpu.draw_text(
                &entry.title,
                Rect::new(row.x + 42.0, row.y + 2.0, row.w - right_reserve - 42.0, 19.0),
                12.5,
                t.text_primary.with_alpha(t.text_primary.a * prog),
                FontKind::BodyMedium,
                TextAlign::Left,
            );
            gpu.draw_text(
                &entry.subtitle,
                Rect::new(row.x + 42.0, row.y + 20.0, row.w - right_reserve - 42.0, 15.0),
                10.5,
                t.text_muted.with_alpha(t.text_muted.a * prog),
                FontKind::Body,
                TextAlign::Left,
            );

            let kind_label = match entry.badge {
                "ABIERTA" => "Abierta",
                "CALC" => "Cálculo",
                "WEB" => "Web",
                "SYS" => "Sistema",
                _ => "App",
            };
            let label_r = if is_app {
                Rect::new(row.right() - 96.0, row.y, 58.0, row.h)
            } else {
                Rect::new(row.right() - 80.0, row.y, 68.0, row.h)
            };
            gpu.draw_text(
                kind_label,
                label_r,
                10.5,
                if i == view.selected_idx {
                    t.text_secondary.with_alpha(t.text_secondary.a * prog)
                } else {
                    t.text_muted.with_alpha(t.text_muted.a * prog)
                },
                FontKind::Body,
                TextAlign::Right,
            );

            let main_hit = if is_app {
                Rect::new(row.x, row.y, row.w - 32.0, row.h)
            } else {
                row
            };
            view.hit_map.push(main_hit, HarborAction::LauncherSelect(i));

            if is_app {
                let shield_r = Rect::new(row.right() - 30.0, row.center_y() - 12.0, 24.0, 24.0);
                draw_vector_icon(
                    gpu,
                    VectorIcon::Shield,
                    shield_r.inset(5.0),
                    if i == view.selected_idx {
                        t.text_secondary.with_alpha(t.text_secondary.a * prog)
                    } else {
                        t.text_muted.with_alpha(0.75 * prog)
                    },
                );
                view.hit_map.push(shield_r, HarborAction::LauncherAdmin(i));
            }
            ry += LAUNCHER_ROW_H + LAUNCHER_ROW_GAP;
        }

        if has_scrollbar {
            let total = view.search_results.len() as f32;
            let visible = LAUNCHER_VISIBLE_ROWS as f32;
            let track_h = (list_bottom - list_top).max(40.0);
            if track_h > 12.0 && total > 0.0 {
                let max_scroll = (total - visible).max(1.0);
                let track_r = Rect::new(panel.right() - 10.0, list_top + 2.0, 6.0, track_h - 4.0);
                gpu.draw_scrollbar(
                    track_r,
                    visible / total,
                    view.launcher_scroll as f32 / max_scroll,
                    sb_alpha,
                    sb_hover,
                );
            }
        }
    }

    // Quick shortcuts + Horizon Settings + Power actions bar
    let bar_top = panel.bottom() - 62.0;
    gpu.draw_hairline_h(panel.x + pad, panel.right() - pad, bar_top);
    let btn_sz = 28.0;
    let btn_gap = 5.0;
    let btn_y = bar_top + 6.0;
    let mut hovered_hint: Option<&'static str> = None;

    let quick_items: &[(VectorIcon, &'static str, &'static str)] = &[
        (VectorIcon::Folder, "explorer", "Explorador de archivos"),
        (VectorIcon::Cpu, "taskmgr", "Administrador de tareas"),
        (VectorIcon::Terminal, "terminal", "Terminal"),
        (VectorIcon::Camera, "snip", "Captura / Recortes"),
        (VectorIcon::Trash, "recycle_bin", "Papelera de reciclaje"),
        (VectorIcon::ExternalLink, "settings", "Configuración de Windows"),
    ];
    let mut bx = panel.x + pad;
    for &(icon, act, hint) in quick_items {
        let br = Rect::new(bx, btn_y, btn_sz, btn_sz);
        let hov = cursor.map(|c| br.contains(c)).unwrap_or(false);
        if hov {
            hovered_hint = Some(hint);
        }
        gpu.fill_rounded_rect(
            br,
            8.0,
            if hov {
                t.surface_active.with_alpha(t.surface_active.a * prog)
            } else {
                t.surface_subtle.with_alpha(t.surface_subtle.a * prog)
            },
        );
        draw_vector_icon(
            gpu,
            icon,
            br.inset(6.5),
            if hov {
                t.text_primary.with_alpha(t.text_primary.a * prog)
            } else {
                t.text_secondary.with_alpha(t.text_secondary.a * prog)
            },
        );
        view.hit_map.push(br, HarborAction::RunSystemAction(act));
        bx += btn_sz + btn_gap;
    }

    // Combined Settings button for Zenith + Harbor
    let set_r = Rect::new(bx + 2.0, btn_y, 76.0, btn_sz);
    let set_hov = cursor.map(|c| set_r.contains(c)).unwrap_or(false);
    if set_hov {
        hovered_hint = Some("Ajustes de Horizon (Zenith + Harbor)");
    }
    gpu.fill_rounded_rect(
        set_r,
        8.0,
        if set_hov {
            t.surface_active.with_alpha(t.surface_active.a * prog)
        } else {
            t.surface_hover.with_alpha(t.surface_hover.a * prog)
        },
    );
    draw_vector_icon(
        gpu,
        VectorIcon::Settings,
        Rect::new(set_r.x + 8.0, set_r.center_y() - 7.0, 14.0, 14.0),
        if set_hov {
            t.text_primary.with_alpha(t.text_primary.a * prog)
        } else {
            t.text_secondary.with_alpha(t.text_secondary.a * prog)
        },
    );
    gpu.draw_text(
        "Ajustes",
        Rect::new(set_r.x + 25.0, set_r.y, set_r.w - 30.0, set_r.h),
        10.5,
        if set_hov {
            t.text_primary.with_alpha(t.text_primary.a * prog)
        } else {
            t.text_secondary.with_alpha(t.text_secondary.a * prog)
        },
        FontKind::BodyMedium,
        TextAlign::Left,
    );
    view.hit_map.push(set_r, HarborAction::ToggleSettings);

    // Right-aligned power actions (with 2-click safety confirmation for restart/shutdown)
    let power_items: &[(VectorIcon, &'static str, &'static str, bool)] = &[
        (VectorIcon::Lock, "lock", "Bloquear equipo", false),
        (VectorIcon::Moon, "sleep", "Suspender equipo", false),
        (VectorIcon::RotateCcw, "restart", "Reiniciar equipo", true),
        (VectorIcon::Power, "shutdown", "Apagar equipo", true),
    ];
    let power_w = power_items.len() as f32 * btn_sz + (power_items.len() - 1) as f32 * btn_gap;
    let mut px = panel.right() - pad - power_w;
    gpu.draw_hairline_v(px - 8.0, btn_y + 4.0, btn_y + btn_sz - 4.0);
    let pending_act = view.pending_power_confirm.map(|(a, _)| a);
    for &(icon, act, hint, is_danger) in power_items {
        let br = Rect::new(px, btn_y, btn_sz, btn_sz);
        let hov = cursor.map(|c| br.contains(c)).unwrap_or(false);
        let armed = pending_act == Some(act);
        if hov {
            hovered_hint = Some(hint);
        }
        let bg = if armed {
            Color::DANGER.with_alpha(0.32 * prog)
        } else if is_danger && hov {
            Color::DANGER.with_alpha(0.18 * prog)
        } else if hov {
            t.surface_active.with_alpha(t.surface_active.a * prog)
        } else {
            t.surface_subtle.with_alpha(t.surface_subtle.a * prog)
        };
        gpu.fill_rounded_rect(br, 8.0, bg);
        let fg = if armed || (is_danger && hov) {
            Color::DANGER.with_alpha(prog)
        } else if hov {
            t.text_primary.with_alpha(t.text_primary.a * prog)
        } else {
            t.text_secondary.with_alpha(t.text_secondary.a * prog)
        };
        draw_vector_icon(gpu, icon, br.inset(6.5), fg);
        view.hit_map.push(br, HarborAction::RunSystemAction(act));
        px += btn_sz + btn_gap;
    }

    let footer_r = Rect::new(panel.x + pad, panel.bottom() - 22.0, panel.w - pad * 2.0, 17.0);
    if let Some(armed) = pending_act {
        let msg = if armed == "restart" {
            "Pulsa otra vez el botón para reiniciar el PC"
        } else {
            "Pulsa otra vez el botón para apagar el PC"
        };
        gpu.draw_text(
            msg,
            footer_r,
            9.8,
            Color::DANGER.with_alpha(prog),
            FontKind::BodySemiBold,
            TextAlign::Center,
        );
    } else if let Some(hint) = hovered_hint {
        gpu.draw_text(
            hint,
            footer_r,
            9.8,
            t.text_secondary.with_alpha(t.text_secondary.a * prog),
            FontKind::BodyMedium,
            TextAlign::Center,
        );
    } else {
        gpu.draw_text(
            "Rueda desplazarse · Enter abrir · Ctrl+Shift+Enter admin · Esc cerrar",
            footer_r,
            9.3,
            t.text_muted.with_alpha(t.text_muted.a * prog),
            FontKind::Mono,
            TextAlign::Center,
        );
    }
    gpu.pop_clip();
}

pub fn render_audio(
    view: &mut HarborView,
    gpu: &mut GpuSurface,
    snap: &AppSnapshot,
    dock_rect: Rect,
    prog: f32,
    cursor: Option<Point>,
) {
    let (win_w, _) = gpu.logical_size();
    let t = gpu.theme();
    let sc = 0.92 + 0.08 * prog;
    let w = 352.0 * sc;
    let h = 382.0 * sc;
    let rest_x = (view.audio_trigger_x - w * 0.5).clamp(12.0, (win_w - w - 12.0).max(12.0));
    let x = origin_aware_x(view.panel_origin_x, rest_x, w, prog, win_w);
    let y = dock_rect.y - 12.0 - h + (1.0 - prog) * 18.0;
    let panel = Rect::new(x, y, w, h);
    view.last_panel_rect = Some(panel);
    let pad = 16.0;

    gpu.draw_glass_panel(
        panel,
        18.0,
        (snap.config.glass_opacity + 0.06).min(0.95) * prog,
        snap.accent.rgb,
        0.0,
    );
    view.hit_map.push(panel, HarborAction::PanelBg);
    gpu.push_clip(panel.inset(1.0));

    gpu.draw_text(
        "Sonido",
        Rect::new(panel.x + pad, panel.y + 12.0, 160.0, 20.0),
        13.0,
        t.text_primary.with_alpha(t.text_primary.a * prog),
        FontKind::DisplaySemiBold,
        TextAlign::Left,
    );
    gpu.draw_text(
        &format!("{}%", snap.audio.volume),
        Rect::new(panel.right() - pad - 48.0, panel.y + 12.0, 48.0, 20.0),
        11.5,
        t.text_secondary.with_alpha(t.text_secondary.a * prog),
        FontKind::Mono,
        TextAlign::Right,
    );

    let mute_r = Rect::new(panel.x + pad, panel.y + 40.0, 28.0, 24.0);
    draw_vector_icon(
        gpu,
        HarborView::volume_icon(snap.audio.muted, snap.audio.volume),
        mute_r.inset(3.0),
        if snap.audio.muted {
            Color::DANGER.with_alpha(prog)
        } else {
            t.text_primary.with_alpha(t.text_primary.a * prog)
        },
    );
    view.hit_map.push(mute_r, HarborAction::MasterMute);

    let master_slider = Rect::new(mute_r.right() + 10.0, panel.y + 41.0, panel.w - pad * 2.0 - 40.0, 22.0);
    let master_active =
        view.dragging_master || cursor.map(|c| master_slider.contains(c)).unwrap_or(false);
    gpu.draw_slider(master_slider, snap.audio.volume as f32 / 100.0, snap.accent.rgb, snap.audio.muted, master_active);
    view.last_master_slider = Some(master_slider);
    view.hit_map.push(master_slider, HarborAction::MasterVolume(master_slider));

    let mut sy = panel.y + 74.0;
    gpu.draw_hairline_h(panel.x + pad, panel.right() - pad, sy);
    sy += 10.0;

    gpu.draw_text("Aplicaciones", Rect::new(panel.x + pad, sy, 160.0, 16.0), 10.5, t.text_muted.with_alpha(t.text_muted.a * prog), FontKind::BodyMedium, TextAlign::Left);
    sy += 19.0;

    if snap.audio.sessions.is_empty() {
        gpu.draw_text("Sin audio activo", Rect::new(panel.x + pad, sy, panel.w - pad * 2.0, 22.0), 11.0, t.text_muted.with_alpha(t.text_muted.a * prog), FontKind::Body, TextAlign::Left);
        sy += 24.0;
    } else {
        for sess in snap.audio.sessions.iter().take(4) {
            let smute_r = Rect::new(panel.x + pad, sy, 22.0, 22.0);
            draw_vector_icon(
                gpu,
                HarborView::volume_icon(sess.muted, sess.volume),
                smute_r.inset(3.0),
                if sess.muted { Color::DANGER.with_alpha(prog) } else { t.text_secondary.with_alpha(t.text_secondary.a * prog) },
            );
            view.hit_map.push(smute_r, HarborAction::SessionMute(sess.pid));
            gpu.draw_text(&sess.name, Rect::new(smute_r.right() + 6.0, sy, 90.0, 22.0), 11.0, t.text_primary.with_alpha(0.88 * prog), FontKind::Body, TextAlign::Left);
            let slider = Rect::new(smute_r.right() + 100.0, sy, panel.w - pad * 2.0 - 158.0, 22.0);
            let s_active = view.dragging_pid == Some(sess.pid) || cursor.map(|c| slider.contains(c)).unwrap_or(false);
            gpu.draw_slider(slider, sess.volume as f32 / 100.0, snap.accent.rgb, sess.muted, s_active);
            view.last_session_sliders.push((sess.pid, slider));
            view.hit_map.push(slider, HarborAction::SessionVolume { pid: sess.pid, rect: slider });
            gpu.draw_text(&format!("{}%", sess.volume), Rect::new(panel.right() - pad - 34.0, sy, 34.0, 22.0), 10.0, t.text_muted.with_alpha(t.text_muted.a * prog), FontKind::Mono, TextAlign::Right);
            sy += 25.0;
        }
    }

    // Output devices
    let dev_div = (sy + 4.0).max(panel.y + 190.0);
    gpu.draw_hairline_h(panel.x + pad, panel.right() - pad, dev_div);
    let mut dy = dev_div + 8.0;
    gpu.draw_text("Salida", Rect::new(panel.x + pad, dy, 120.0, 15.0), 10.5, t.text_muted.with_alpha(t.text_muted.a * prog), FontKind::BodyMedium, TextAlign::Left);
    dy += 17.0;
    for dev in snap.audio.output_devices.iter().take(3) {
        let dr = Rect::new(panel.x + 8.0, dy, panel.w - 16.0, 23.0);
        if cursor.map(|c| dr.contains(c)).unwrap_or(false) {
            gpu.fill_rounded_rect(dr, 7.0, t.surface_hover.with_alpha(t.surface_hover.a * prog));
        }
        if dev.is_default {
            draw_vector_icon(gpu, VectorIcon::Check, Rect::new(dr.x + 8.0, dr.center_y() - 6.5, 13.0, 13.0), Color::from_rgb_f32(snap.accent.rgb, prog));
        }
        gpu.draw_text(&dev.name, Rect::new(dr.x + 26.0, dr.y, dr.w - 34.0, dr.h), 10.8, if dev.is_default { t.text_primary.with_alpha(t.text_primary.a * prog) } else { t.text_secondary.with_alpha(t.text_secondary.a * prog) }, FontKind::Body, TextAlign::Left);
        view.hit_map.push(dr, HarborAction::SetOutputDevice(dev.id.clone()));
        dy += 24.0;
    }

    // Input devices
    if !snap.audio.input_devices.is_empty() && dy + 36.0 < panel.bottom() {
        dy += 4.0;
        gpu.draw_hairline_h(panel.x + pad, panel.right() - pad, dy);
        dy += 7.0;
        gpu.draw_text("Entrada (Micrófono)", Rect::new(panel.x + pad, dy, 160.0, 15.0), 10.5, t.text_muted.with_alpha(t.text_muted.a * prog), FontKind::BodyMedium, TextAlign::Left);
        dy += 17.0;
        for dev in snap.audio.input_devices.iter().take(2) {
            if dy + 22.0 > panel.bottom() - 6.0 {
                break;
            }
            let dr = Rect::new(panel.x + 8.0, dy, panel.w - 16.0, 22.0);
            if cursor.map(|c| dr.contains(c)).unwrap_or(false) {
                gpu.fill_rounded_rect(dr, 7.0, t.surface_hover.with_alpha(t.surface_hover.a * prog));
            }
            if dev.is_default {
                draw_vector_icon(gpu, VectorIcon::Check, Rect::new(dr.x + 8.0, dr.center_y() - 6.5, 13.0, 13.0), Color::from_rgb_f32(snap.accent.rgb, prog));
            }
            gpu.draw_text(&dev.name, Rect::new(dr.x + 26.0, dr.y, dr.w - 34.0, dr.h), 10.8, if dev.is_default { t.text_primary.with_alpha(t.text_primary.a * prog) } else { t.text_secondary.with_alpha(t.text_secondary.a * prog) }, FontKind::Body, TextAlign::Left);
            view.hit_map.push(dr, HarborAction::SetOutputDevice(dev.id.clone()));
            dy += 23.0;
        }
    }
    gpu.pop_clip();
}

pub fn render_phone_link(
    view: &mut HarborView,
    gpu: &mut GpuSurface,
    snap: &AppSnapshot,
    dock_rect: Rect,
    prog: f32,
    cursor: Option<Point>,
) {
    let (win_w, _) = gpu.logical_size();
    let t = gpu.theme();
    let sc = 0.92 + 0.08 * prog;
    let w = 360.0 * sc;
    let h = 340.0 * sc;
    let rest_x = (view.phone_trigger_x - w * 0.5).clamp(12.0, (win_w - w - 12.0).max(12.0));
    let x = origin_aware_x(view.panel_origin_x, rest_x, w, prog, win_w);
    let y = dock_rect.y - 12.0 - h + (1.0 - prog) * 18.0;
    let panel = Rect::new(x, y, w, h);
    view.last_panel_rect = Some(panel);
    let pad = 16.0;

    gpu.draw_glass_panel(panel, 18.0, (snap.config.glass_opacity + 0.06).min(0.95) * prog, snap.accent.rgb, 0.0);
    view.hit_map.push(panel, HarborAction::PanelBg);
    gpu.push_clip(panel.inset(1.0));

    let ps = &snap.phone_state;
    draw_vector_icon(gpu, VectorIcon::Phone, Rect::new(panel.x + pad, panel.y + 13.0, 18.0, 18.0), t.text_primary.with_alpha(t.text_primary.a * prog));
    let name = if ps.device_name.is_empty() { "Enlace Móvil" } else { &ps.device_name };
    gpu.draw_text(name, Rect::new(panel.x + pad + 24.0, panel.y + 11.0, 180.0, 22.0), 13.0, t.text_primary.with_alpha(t.text_primary.a * prog), FontKind::DisplaySemiBold, TextAlign::Left);

    if let Some(pct) = ps.battery_percent {
        draw_vector_icon(gpu, VectorIcon::Battery { percent: pct, charging: ps.charging }, Rect::new(panel.right() - pad - 54.0, panel.y + 14.0, 16.0, 16.0), t.text_secondary.with_alpha(t.text_secondary.a * prog));
        gpu.draw_text(&format!("{}%", pct), Rect::new(panel.right() - pad - 36.0, panel.y + 12.0, 36.0, 20.0), 10.5, t.text_secondary.with_alpha(t.text_secondary.a * prog), FontKind::Mono, TextAlign::Right);
    }
    let status = if ps.connected { "Conectado" } else if ps.available { "Desconectado" } else { "Enlace Móvil no configurado" };
    gpu.draw_text(status, Rect::new(panel.x + pad, panel.y + 34.0, panel.w - pad * 2.0, 16.0), 10.5, if ps.connected { Color::OK.with_alpha(prog) } else { t.text_muted.with_alpha(t.text_muted.a * prog) }, FontKind::Body, TextAlign::Left);

    // Quick deep links row
    let btn_y = panel.y + 58.0;
    let links = [
        ("Pantalla", ps.screen_url.clone().or_else(|| Some("ms-phone:".into()))),
        ("Mensajes", ps.messages_url.clone().or_else(|| Some("ms-phone:".into()))),
        ("Llamadas", ps.calls_url.clone().or_else(|| Some("ms-phone:".into()))),
        ("Fotos", ps.photos_url.clone().or_else(|| Some("ms-phone:".into()))),
    ];
    let bw = (panel.w - pad * 2.0 - 18.0) / 4.0;
    for (i, (label, uri_opt)) in links.into_iter().enumerate() {
        let br = Rect::new(panel.x + pad + i as f32 * (bw + 6.0), btn_y, bw, 28.0);
        let hov = cursor.map(|c| br.contains(c)).unwrap_or(false);
        gpu.fill_rounded_rect(
            br,
            9.0,
            if hov {
                t.surface_active.with_alpha(t.surface_active.a * prog)
            } else {
                t.surface_hover.with_alpha(t.surface_hover.a * prog)
            },
        );
        gpu.draw_text(label, br, 10.5, t.text_primary.with_alpha(t.text_primary.a * prog), FontKind::BodyMedium, TextAlign::Center);
        if let Some(uri) = uri_opt {
            view.hit_map.push(br, HarborAction::OpenPhoneUri(uri));
        }
    }

    let div_y = btn_y + 38.0;
    gpu.draw_hairline_h(panel.x + pad, panel.right() - pad, div_y);
    gpu.draw_text("Apps del móvil", Rect::new(panel.x + pad, div_y + 8.0, 160.0, 16.0), 10.5, t.text_muted.with_alpha(t.text_muted.a * prog), FontKind::BodyMedium, TextAlign::Left);

    let grid_top = div_y + 30.0;
    if snap.phone_apps.is_empty() {
        gpu.draw_text("Sin apps sincronizadas todavía", Rect::new(panel.x + pad, grid_top + 28.0, panel.w - pad * 2.0, 24.0), 11.0, t.text_muted.with_alpha(t.text_muted.a * prog), FontKind::Body, TextAlign::Center);
    } else {
        let cols = 4;
        let cw = (panel.w - pad * 2.0 - 18.0) / cols as f32;
        let ch = 64.0;
        for (i, app) in snap.phone_apps.iter().take(12).enumerate() {
            let col = i % cols;
            let row = i / cols;
            let rx = panel.x + pad + col as f32 * (cw + 6.0);
            let ry = grid_top + row as f32 * (ch + 6.0);
            if ry + ch > panel.bottom() - 8.0 {
                break;
            }
            let cell = Rect::new(rx, ry, cw, ch);
            let hov = cursor.map(|c| cell.contains(c)).unwrap_or(false);
            gpu.fill_rounded_rect(
                cell,
                10.0,
                if hov {
                    t.surface_hover.with_alpha(t.surface_hover.a * prog)
                } else {
                    t.surface_subtle.with_alpha(t.surface_subtle.a * prog)
                },
            );
            let ir = Rect::new(cell.center_x() - 16.0, cell.y + 8.0, 32.0, 32.0);
            let drawn = app
                .icon_key
                .as_deref()
                .and_then(icons::get_cached_icon)
                .map(|bmp| gpu.draw_bgra_bitmap_rounded(app.icon_key.as_deref().unwrap_or_default(), &bmp, ir, 8.0, prog))
                .is_some();
            if !drawn {
                gpu.fill_rounded_rect(ir, 8.0, t.surface_active.with_alpha(t.surface_active.a * prog));
                draw_vector_icon(gpu, VectorIcon::Phone, ir.inset(8.0), t.text_secondary.with_alpha(t.text_secondary.a * prog));
            }
            gpu.draw_text(&app.name, Rect::new(cell.x + 2.0, cell.y + 44.0, cell.w - 4.0, 16.0), 9.5, t.text_secondary.with_alpha(t.text_secondary.a * prog), FontKind::Body, TextAlign::Center);
            view.hit_map.push(cell, HarborAction::OpenPhoneUri(app.launch_uri.clone()));
        }
    }
    gpu.pop_clip();
}

pub fn render_settings(
    view: &mut HarborView,
    gpu: &mut GpuSurface,
    snap: &AppSnapshot,
    dock_rect: Rect,
    prog: f32,
    cursor: Option<Point>,
) {
    let (win_w, _) = gpu.logical_size();
    let t = gpu.theme();
    let sc = 0.92 + 0.08 * prog;
    let w = 496.0 * sc;
    let h = 420.0 * sc;
    let rest_x = (dock_rect.center_x() - w * 0.5).clamp(12.0, (win_w - w - 12.0).max(12.0));
    let x = origin_aware_x(view.panel_origin_x, rest_x, w, prog, win_w);
    let y = dock_rect.y - 12.0 - h + (1.0 - prog) * 18.0;
    let panel = Rect::new(x, y, w, h);
    view.last_panel_rect = Some(panel);
    let pad = 16.0;

    gpu.draw_glass_panel(panel, 20.0, (snap.config.glass_opacity + 0.08).min(0.95) * prog, snap.accent.rgb, 0.0);
    view.hit_map.push(panel, HarborAction::PanelBg);
    gpu.push_clip(panel.inset(1.0));

    // Header
    gpu.draw_text("Ajustes de Horizon", Rect::new(panel.x + pad, panel.y + 12.0, 220.0, 22.0), 14.0, t.text_primary.with_alpha(t.text_primary.a * prog), FontKind::DisplaySemiBold, TextAlign::Left);
    let close_r = Rect::new(panel.right() - pad - 24.0, panel.y + 11.0, 24.0, 24.0);
    if cursor.map(|c| close_r.contains(c)).unwrap_or(false) {
        gpu.fill_circle(close_r.center_x(), close_r.center_y(), 12.0, t.surface_hover.with_alpha(t.surface_hover.a * prog));
    }
    draw_vector_icon(gpu, VectorIcon::Close, close_r.inset(5.0), t.text_muted.with_alpha(t.text_muted.a * prog));
    view.hit_map.push(close_r, HarborAction::ClosePanel);

    // 3-tab gliding segmented rail: General | Harbor | Zenith (open-ui ref 1188853640)
    let rail_y = panel.y + 42.0;
    let tabs = [
        (SettingsTab::General, "General"),
        (SettingsTab::Harbor, "Harbor"),
        (SettingsTab::Zenith, "Zenith"),
    ];
    let tw = (panel.w - pad * 2.0) / 3.0;
    let rail_r = Rect::new(panel.x + pad, rail_y, panel.w - pad * 2.0, 28.0);
    gpu.fill_rounded_rect(rail_r, 14.0, t.surface_subtle.with_alpha(t.surface_subtle.a * 1.4 * prog));
    let pill_x = rail_r.x + view.settings_tab_x.value.clamp(0.0, 2.0) * tw + 2.0;
    gpu.fill_rounded_rect(
        Rect::new(pill_x, rail_y + 2.0, tw - 4.0, 24.0),
        12.0,
        t.surface_pill.with_alpha(t.surface_pill.a * prog),
    );
    for (i, (tab, lbl)) in tabs.into_iter().enumerate() {
        let tr = Rect::new(rail_r.x + i as f32 * tw + 2.0, rail_y + 2.0, tw - 4.0, 24.0);
        let active = view.settings_tab == tab;
        gpu.draw_text(
            lbl,
            tr,
            11.0,
            if active {
                t.text_primary.with_alpha(t.text_primary.a * prog)
            } else {
                t.text_muted.with_alpha(t.text_muted.a * prog)
            },
            FontKind::BodyMedium,
            TextAlign::Center,
        );
        view.hit_map.push(tr, HarborAction::Settings(SettingsAction::SelectTab(tab)));
    }

    let content_top = rail_y + 38.0;
    let content_h = (panel.bottom() - content_top - 12.0).max(40.0);
    let content_w = panel.w - pad * 2.0 - 8.0;
    let content_r = Rect::new(panel.x + pad, content_top, content_w, content_h);
    let visible = |r: Rect| r.bottom() > content_r.y && r.y < content_r.bottom();

    gpu.push_clip(content_r);
    let start_y = content_top - view.settings_scroll;
    let mut ry = start_y;
    let cfg: &HorizonConfig = &snap.config;
    let draw_toggle = |gpu: &mut GpuSurface, view: &mut HarborView, key: &'static str, label: &str, on: bool, act: SettingsAction, y: &mut f32| {
        let row = Rect::new(content_r.x, *y, content_w, 30.0);
        let sw_t = view.touch_switch(key, on);
        if visible(row) {
            let hov = cursor.map(|c| content_r.contains(c) && row.contains(c)).unwrap_or(false);
            if hov {
                gpu.fill_rounded_rect(
                    row.expand(2.0),
                    8.0,
                    t.surface_subtle.with_alpha(t.surface_subtle.a * 1.3 * prog),
                );
            }
            gpu.draw_text(label, Rect::new(row.x + 2.0, row.y, row.w - 50.0, row.h), 11.5, t.text_primary.with_alpha(0.92 * prog), FontKind::Body, TextAlign::Left);
            let sw = Rect::new(row.right() - 38.0, row.center_y() - 9.5, 36.0, 19.0);
            gpu.draw_toggle_switch(sw, sw_t, snap.accent.rgb, hov, false, prog);
            view.hit_map.push(row, HarborAction::Settings(act));
        }
        *y += 33.0;
    };

    let draw_seg3 = |gpu: &mut GpuSurface, view: &mut HarborView, title: &str, slide_val: f32, items: [(&'static str, &'static str); 3], active_id: &str, y: &mut f32, make_action: &dyn Fn(String) -> SettingsAction| {
        let block = Rect::new(content_r.x, *y, content_w, 50.0);
        if visible(block) {
            gpu.draw_text(title, Rect::new(content_r.x, *y, 220.0, 18.0), 11.0, t.text_muted.with_alpha(t.text_muted.a * prog), FontKind::BodyMedium, TextAlign::Left);
            let seg_r = Rect::new(content_r.x, *y + 20.0, content_w, 28.0);
            gpu.fill_rounded_rect(seg_r, 10.0, t.surface_subtle.with_alpha(t.surface_subtle.a * 1.4 * prog));
            let sw = content_w / 3.0;
            let px = seg_r.x + slide_val.clamp(0.0, 2.0) * sw + 2.0;
            gpu.fill_rounded_rect(
                Rect::new(px, seg_r.y + 2.0, sw - 4.0, 24.0),
                8.0,
                t.surface_pill.with_alpha(t.surface_pill.a * prog),
            );
            for (i, (id, lbl)) in items.into_iter().enumerate() {
                let br = Rect::new(seg_r.x + i as f32 * sw + 2.0, seg_r.y + 2.0, sw - 4.0, 24.0);
                let active = active_id == id;
                gpu.draw_text(
                    lbl,
                    br,
                    11.0,
                    if active {
                        t.text_primary.with_alpha(t.text_primary.a * prog)
                    } else {
                        t.text_secondary.with_alpha(t.text_secondary.a * prog)
                    },
                    FontKind::BodyMedium,
                    TextAlign::Center,
                );
                view.hit_map.push(br, HarborAction::Settings(make_action(id.into())));
            }
        }
        *y += 58.0;
    };

    match view.settings_tab {
        SettingsTab::General => {
            let theme_val = view.theme_seg_x.value;
            draw_seg3(
                gpu,
                view,
                "Apariencia",
                theme_val,
                [("auto", "Auto"), ("dark", "Oscuro"), ("light", "Claro")],
                &cfg.theme_mode,
                &mut ry,
                &SettingsAction::SetThemeMode,
            );
            draw_toggle(gpu, view, "real_blur", "Blur real de fondo (Acrylic)", cfg.real_backdrop_blur, SettingsAction::ToggleRealBlur, &mut ry);
            draw_toggle(gpu, view, "autostart", "Iniciar con Windows", snap.autostart_enabled, SettingsAction::ToggleAutostart, &mut ry);
            draw_toggle(gpu, view, "hide_taskbar", "Ocultar barra nativa de Windows", cfg.hide_native_taskbar, SettingsAction::ToggleHideTaskbar, &mut ry);
            draw_toggle(gpu, view, "smart_hide", "Auto-ocultado inteligente (Smart)", cfg.smart_auto_hide, SettingsAction::ToggleSmartAutoHide, &mut ry);
            draw_toggle(gpu, view, "fs_hide", "Ocultar en pantalla completa", cfg.auto_hide_fullscreen, SettingsAction::ToggleFullscreenHide, &mut ry);

            ry += 4.0;
            let op_lbl_r = Rect::new(content_r.x, ry, 260.0, 20.0);
            let op_r = Rect::new(content_r.x, ry + 22.0, content_w, 20.0);
            if visible(Rect::new(content_r.x, ry, content_w, 44.0)) {
                gpu.draw_text(&format!("Opacidad del cristal · {:.0}%", cfg.glass_opacity * 100.0), op_lbl_r, 11.5, t.text_primary.with_alpha(0.92 * prog), FontKind::Body, TextAlign::Left);
                let frac = ((cfg.glass_opacity - 0.50) / 0.45).clamp(0.0, 1.0);
                let op_hov = cursor.map(|c| content_r.contains(c) && op_r.contains(c)).unwrap_or(false);
                gpu.draw_slider(op_r, frac, snap.accent.rgb, false, op_hov);
                view.hit_map.push(op_r, HarborAction::Settings(SettingsAction::OpacitySlider(op_r)));
            }
            ry += 50.0;

            let sp_val = view.spring_seg_x.value;
            draw_seg3(
                gpu,
                view,
                "Físicas de animación",
                sp_val,
                [("suave", "Suave"), ("gelatina", "Gelatina"), ("extremo", "Extremo")],
                &cfg.spring_preset,
                &mut ry,
                &SettingsAction::SetSpring,
            );

            let hk_row = Rect::new(content_r.x, ry, content_w, 30.0);
            if visible(hk_row) {
                gpu.draw_text("Atajo secundario del lanzador", Rect::new(hk_row.x, hk_row.y, 220.0, 30.0), 11.5, t.text_primary.with_alpha(0.92 * prog), FontKind::Body, TextAlign::Left);
                let hk_btn = Rect::new(hk_row.right() - 108.0, hk_row.center_y() - 12.0, 108.0, 24.0);
                gpu.fill_rounded_rect(hk_btn, 10.0, t.surface_hover.with_alpha(t.surface_hover.a * prog));
                let hk_lbl = match cfg.hotkey_preset.as_str() {
                    "ctrl_space" => "Ctrl + Esp",
                    "alt_q" => "Alt + Q",
                    "none" => "Desactivado",
                    _ => "Alt + Esp",
                };
                gpu.draw_text(hk_lbl, hk_btn, 10.5, t.text_primary.with_alpha(t.text_primary.a * prog), FontKind::Mono, TextAlign::Center);
                view.hit_map.push(hk_btn, HarborAction::Settings(SettingsAction::CycleHotkey));
            }
            ry += 38.0;

            let res_btn = Rect::new(content_r.x, ry, 210.0, 28.0);
            if visible(res_btn) {
                gpu.fill_rounded_rect(res_btn, 10.0, t.surface_hover.with_alpha(t.surface_hover.a * prog));
                gpu.draw_text("Restaurar barra nativa ahora", res_btn, 10.5, t.text_secondary.with_alpha(t.text_secondary.a * prog), FontKind::BodyMedium, TextAlign::Center);
                view.hit_map.push(res_btn, HarborAction::Settings(SettingsAction::RestoreTaskbarNow));
            }
            ry += 36.0;
        }
        SettingsTab::Harbor => {
            draw_toggle(gpu, view, "show_harbor", "Mostrar Dock inferior Harbor", cfg.show_harbor, SettingsAction::ToggleHarbor, &mut ry);
            ry += 4.0;
            let ic_val = view.icon_seg_x.value;
            draw_seg3(
                gpu,
                view,
                "Tamaño de iconos del Dock",
                ic_val,
                [("compacto", "Compacto"), ("estandar", "Estándar"), ("amplio", "Amplio")],
                &cfg.icon_size,
                &mut ry,
                &SettingsAction::SetIconSize,
            );

            draw_toggle(gpu, view, "hover_labels", "Mostrar etiquetas al pasar el ratón", cfg.show_hover_labels, SettingsAction::ToggleHoverLabels, &mut ry);
            draw_toggle(gpu, view, "quick_kill", "Quick-Kill con clic central en Dock", cfg.quick_kill_enabled, SettingsAction::ToggleQuickKill, &mut ry);
            draw_toggle(gpu, view, "min_click", "Minimizar app enfocada al hacer clic", cfg.minimize_on_click, SettingsAction::ToggleMinimizeOnClick, &mut ry);
            draw_toggle(gpu, view, "phone_link", "Mostrar Enlace Móvil (Phone Link) en Dock", cfg.show_phone_link, SettingsAction::TogglePhoneLink, &mut ry);
        }
        SettingsTab::Zenith => {
            draw_toggle(gpu, view, "show_zenith", "Mostrar barra superior Zenith", cfg.show_zenith, SettingsAction::ToggleZenith, &mut ry);
            draw_toggle(gpu, view, "use_24h", "Reloj formato 24h", cfg.use_24h, SettingsAction::Toggle24h, &mut ry);
            draw_toggle(gpu, view, "show_sec", "Mostrar segundos en reloj", cfg.show_seconds, SettingsAction::ToggleSeconds, &mut ry);

            ry += 4.0;
            if visible(Rect::new(content_r.x, ry, content_w, 16.0)) {
                gpu.draw_hairline_h(content_r.x, content_r.right(), ry);
                gpu.draw_text("Widgets visibles", Rect::new(content_r.x, ry + 6.0, 200.0, 16.0), 10.5, t.text_muted.with_alpha(t.text_muted.a * prog), FontKind::BodyMedium, TextAlign::Left);
            }
            ry += 26.0;

            let ew = &cfg.enabled_widgets;
            draw_toggle(gpu, view, "w_clock", "Reloj y Agenda (.ics)", ew.clock, SettingsAction::ToggleWidget("clock"), &mut ry);
            draw_toggle(gpu, view, "w_music", "Música y Letras LRCLIB", ew.music, SettingsAction::ToggleWidget("music"), &mut ry);
            draw_toggle(gpu, view, "w_timers", "Temporizadores y Cronómetro", ew.timers, SettingsAction::ToggleWidget("timers"), &mut ry);
            draw_toggle(gpu, view, "w_system", "Sistema, Clima y Bluetooth", ew.system, SettingsAction::ToggleWidget("system"), &mut ry);
            draw_toggle(gpu, view, "w_notifs", "Notificaciones Windows", ew.notifications, SettingsAction::ToggleWidget("notifications"), &mut ry);
            draw_toggle(gpu, view, "w_shelf", "Archivos (Shelf drag-and-drop)", ew.shelf, SettingsAction::ToggleWidget("shelf"), &mut ry);
            draw_toggle(gpu, view, "w_chat", "Antigravity (IA)", ew.chat, SettingsAction::ToggleWidget("chat"), &mut ry);

            ry += 4.0;
            if visible(Rect::new(content_r.x, ry, content_w, 16.0)) {
                gpu.draw_hairline_h(content_r.x, content_r.right(), ry);
                gpu.draw_text("Avisos, Clima y Voz", Rect::new(content_r.x, ry + 6.0, 220.0, 16.0), 10.5, t.text_muted.with_alpha(t.text_muted.a * prog), FontKind::BodyMedium, TextAlign::Left);
            }
            ry += 26.0;

            draw_toggle(gpu, view, "show_notifs", "Mostrar banners de notificaciones", cfg.show_notifications, SettingsAction::ToggleNotifications, &mut ry);
            draw_toggle(gpu, view, "dnd", "No molestar (silenciar avisos)", cfg.dnd_enabled, SettingsAction::ToggleDnd, &mut ry);
            draw_toggle(gpu, view, "hud_lyrics", "Letras sincronizadas en la píldora", cfg.hud_lyrics, SettingsAction::ToggleHudLyrics, &mut ry);
            draw_toggle(gpu, view, "call_hud", "HUD de llamadas y Discord Voice", cfg.show_call_hud, SettingsAction::ToggleCallHud, &mut ry);
            draw_toggle(gpu, view, "bt_hud", "Baterías Bluetooth / Gamepad", cfg.show_bluetooth_hud, SettingsAction::ToggleBluetoothHud, &mut ry);

            let field_r = Rect::new(content_r.x, ry + 4.0, content_w - 156.0, 26.0);
            if visible(Rect::new(content_r.x, ry, content_w, 32.0)) {
                let focused = view.active_settings_field == Some(SettingsField::WeatherCity);
                gpu.fill_rounded_rect(field_r, 8.0, if focused { t.surface_active.with_alpha(t.surface_active.a * prog) } else { t.surface_subtle.with_alpha(t.surface_subtle.a * 1.4 * prog) });
                let txt = if view.weather_city_input.is_empty() { "Ciudad clima (auto)" } else { &view.weather_city_input };
                gpu.draw_text(txt, Rect::new(field_r.x + 8.0, field_r.y, field_r.w - 16.0, field_r.h), 10.5, if view.weather_city_input.is_empty() { t.text_muted.with_alpha(t.text_muted.a * prog) } else { t.text_primary.with_alpha(t.text_primary.a * prog) }, FontKind::Body, TextAlign::Left);
                view.hit_map.push(field_r, HarborAction::Settings(SettingsAction::FocusWeatherCity));

                let save_r = Rect::new(field_r.right() + 6.0, field_r.y, 68.0, 26.0);
                gpu.fill_rounded_rect(save_r, 8.0, Color::from_rgb_f32(snap.accent.rgb, 0.90 * prog));
                gpu.draw_text("Guardar", save_r, 10.5, t.on_accent.with_alpha(prog), FontKind::BodyMedium, TextAlign::Center);
                view.hit_map.push(save_r, HarborAction::Settings(SettingsAction::SaveWeatherCity));

                let sync_r = Rect::new(save_r.right() + 6.0, field_r.y, 76.0, 26.0);
                gpu.fill_rounded_rect(sync_r, 8.0, t.surface_hover.with_alpha(t.surface_hover.a * prog));
                gpu.draw_text("Sync .ics", sync_r, 10.5, t.text_secondary.with_alpha(t.text_secondary.a * prog), FontKind::BodyMedium, TextAlign::Center);
                view.hit_map.push(sync_r, HarborAction::Settings(SettingsAction::SyncCalendars));
            }
            ry += 36.0;

            let cal_r = Rect::new(content_r.x, ry, content_w - 78.0, 24.0);
            if visible(Rect::new(content_r.x, ry, content_w, 26.0)) {
                let cal_foc = view.active_settings_field == Some(SettingsField::CalendarUrl);
                gpu.fill_rounded_rect(cal_r, 8.0, if cal_foc { t.surface_active.with_alpha(t.surface_active.a * prog) } else { t.surface_subtle.with_alpha(t.surface_subtle.a * 1.4 * prog) });
                let cal_txt = if view.calendar_url_input.is_empty() { "Pegar URL calendario .ics" } else { &view.calendar_url_input };
                gpu.draw_text(cal_txt, Rect::new(cal_r.x + 8.0, cal_r.y, cal_r.w - 16.0, cal_r.h), 10.0, if view.calendar_url_input.is_empty() { t.text_muted.with_alpha(t.text_muted.a * prog) } else { t.text_primary.with_alpha(t.text_primary.a * prog) }, FontKind::Body, TextAlign::Left);
                view.hit_map.push(cal_r, HarborAction::Settings(SettingsAction::FocusCalendarUrl));

                let add_cal_r = Rect::new(cal_r.right() + 6.0, ry, 72.0, 24.0);
                gpu.fill_rounded_rect(add_cal_r, 8.0, t.surface_hover.with_alpha(t.surface_hover.a * prog));
                gpu.draw_text("+ .ics", add_cal_r, 10.0, t.text_primary.with_alpha(t.text_primary.a * prog), FontKind::Mono, TextAlign::Center);
                view.hit_map.push(add_cal_r, HarborAction::Settings(SettingsAction::AddCalendar));
            }
            ry += 32.0;

            let mode_btn = Rect::new(content_r.x, ry, 210.0, 24.0);
            if visible(mode_btn) {
                gpu.fill_rounded_rect(mode_btn, 8.0, t.surface_hover.with_alpha(t.surface_hover.a * prog));
                gpu.draw_text(&format!("Modo IA: {} ({} cal)", if cfg.agy_mode == "deep" { "Profundo" } else { "Rápido" }, cfg.calendars.len()), mode_btn, 10.0, t.text_secondary.with_alpha(t.text_secondary.a * prog), FontKind::Mono, TextAlign::Center);
                view.hit_map.push(mode_btn, HarborAction::Settings(SettingsAction::ToggleAgyMode));
            }
            ry += 34.0;

            if visible(Rect::new(content_r.x, ry, content_w, 22.0)) {
                gpu.draw_hairline_h(content_r.x, content_r.right(), ry);
                gpu.draw_text("Discord Voice RPC (DPAPI cifrado)", Rect::new(content_r.x, ry + 6.0, 260.0, 16.0), 10.5, t.text_muted.with_alpha(t.text_muted.a * prog), FontKind::BodyMedium, TextAlign::Left);
            }
            ry += 28.0;

            let id_r = Rect::new(content_r.x, ry, content_w, 26.0);
            if visible(id_r) {
                let id_foc = view.active_settings_field == Some(SettingsField::DiscordClientId);
                gpu.fill_rounded_rect(id_r, 8.0, if id_foc { t.surface_active.with_alpha(t.surface_active.a * prog) } else { t.surface_subtle.with_alpha(t.surface_subtle.a * 1.4 * prog) });
                let id_txt = if view.discord_client_id_input.is_empty() { "Discord Client ID" } else { &view.discord_client_id_input };
                gpu.draw_text(id_txt, Rect::new(id_r.x + 8.0, id_r.y, id_r.w - 16.0, id_r.h), 10.5, if view.discord_client_id_input.is_empty() { t.text_muted.with_alpha(t.text_muted.a * prog) } else { t.text_primary.with_alpha(t.text_primary.a * prog) }, FontKind::Mono, TextAlign::Left);
                view.hit_map.push(id_r, HarborAction::Settings(SettingsAction::FocusDiscordClientId));
            }
            ry += 32.0;

            let sec_r = Rect::new(content_r.x, ry, content_w, 26.0);
            if visible(sec_r) {
                let sec_foc = view.active_settings_field == Some(SettingsField::DiscordSecret);
                gpu.fill_rounded_rect(sec_r, 8.0, if sec_foc { t.surface_active.with_alpha(t.surface_active.a * prog) } else { t.surface_subtle.with_alpha(t.surface_subtle.a * 1.4 * prog) });
                let masked: String = if view.discord_secret_input.is_empty() {
                    "Client Secret (opcional si ya guardado)".to_string()
                } else {
                    "•".repeat(view.discord_secret_input.chars().count().min(32))
                };
                gpu.draw_text(&masked, Rect::new(sec_r.x + 8.0, sec_r.y, sec_r.w - 16.0, sec_r.h), 10.5, if view.discord_secret_input.is_empty() { t.text_muted.with_alpha(t.text_muted.a * prog) } else { t.text_primary.with_alpha(t.text_primary.a * prog) }, FontKind::Mono, TextAlign::Left);
                view.hit_map.push(sec_r, HarborAction::Settings(SettingsAction::FocusDiscordSecret));
            }
            ry += 34.0;

            let conn_r = Rect::new(content_r.x, ry, 130.0, 28.0);
            if visible(conn_r) {
                gpu.fill_rounded_rect(conn_r, 9.0, Color::from_rgb_f32(snap.accent.rgb, 0.90 * prog));
                gpu.draw_text("Conectar RPC", conn_r, 11.0, t.on_accent.with_alpha(prog), FontKind::BodyMedium, TextAlign::Center);
                view.hit_map.push(conn_r, HarborAction::Settings(SettingsAction::ConnectDiscord));

                let disc_r = Rect::new(conn_r.right() + 8.0, ry, 108.0, 28.0);
                gpu.fill_rounded_rect(disc_r, 9.0, t.surface_hover.with_alpha(t.surface_hover.a * prog));
                gpu.draw_text("Desconectar", disc_r, 11.0, t.text_secondary.with_alpha(t.text_secondary.a * prog), FontKind::Body, TextAlign::Center);
                view.hit_map.push(disc_r, HarborAction::Settings(SettingsAction::DisconnectDiscord));

                if let Some(ref st) = snap.discord_status {
                    gpu.draw_text(st, Rect::new(disc_r.right() + 10.0, ry, content_r.right() - disc_r.right() - 10.0, 28.0), 10.0, t.text_secondary.with_alpha(t.text_secondary.a * prog), FontKind::Body, TextAlign::Left);
                }
            }
            ry += 36.0;
        }
    }
    gpu.pop_clip();

    let total_h = (ry - start_y).max(0.0);
    view.settings_max_scroll = (total_h - content_h).max(0.0);
    view.settings_scroll = view.settings_scroll.clamp(0.0, view.settings_max_scroll);

    if view.settings_max_scroll > 1.0 && content_h > 12.0 && total_h > 1.0 {
        let sb_hover = cursor
            .map(|c| panel.contains(c) && c.x >= panel.right() - 20.0)
            .unwrap_or(false);
        let sb_alpha = view.settings_sb_alpha.value.clamp(0.0, 1.0) * prog;
        let track_r = Rect::new(panel.right() - 11.0, content_top + 2.0, 6.0, content_h - 4.0);
        gpu.draw_scrollbar(
            track_r,
            content_h / total_h,
            view.settings_scroll / view.settings_max_scroll,
            sb_alpha,
            sb_hover,
        );
    }

    gpu.pop_clip();
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsField {
    WeatherCity,
    CalendarUrl,
    DiscordClientId,
    DiscordSecret,
}
