use crate::state::AppSnapshot;
use crate::zenith_view::{ZenithAction, ZenithView};
use chrono::{Datelike, Local, NaiveDate};
use horizon_core::calendar::upcoming_events_for_today;
use horizon_core::icons;
use horizon_core::system_stats::weather_description_es;
use horizon_core::timers::{TimerMode, TimerStatus, format_hms, format_stopwatch_ms};
use horizon_ui::color::Color;
use horizon_ui::d2d::{FontKind, GpuSurface, TextAlign};
use horizon_ui::geom::{Point, Rect};
use horizon_ui::icons_vec::{VectorIcon, draw_vector_icon};

fn weather_icon(code: u32) -> VectorIcon {
    match code {
        0..=1 => VectorIcon::WeatherSun,
        51..=67 | 80..=99 => VectorIcon::WeatherRain,
        _ => VectorIcon::WeatherCloud,
    }
}

fn bt_icon(kind: &str) -> VectorIcon {
    match kind {
        "earbuds" | "headphones" => VectorIcon::Headphones,
        "gamepad" => VectorIcon::Gamepad,
        _ => VectorIcon::Bluetooth,
    }
}

fn fmt_time(secs: f64) -> String {
    let total = secs.max(0.0) as u32;
    format!("{}:{:02}", total / 60, total % 60)
}

pub fn render_clock_tab(
    gpu: &mut GpuSurface,
    snap: &AppSnapshot,
    body: Rect,
    a: f32,
    hhmm: &str,
    sec_str: &str,
) {
    let t = gpu.theme();
    let now = Local::now();

    // Left column: Apple HIG display clock + Spanish date
    gpu.draw_text(
        hhmm,
        Rect::new(body.x, body.y - 2.0, 148.0, 50.0),
        40.0,
        t.text_primary.with_alpha(t.text_primary.a * a),
        FontKind::DisplaySemiBold,
        TextAlign::Left,
    );
    if snap.config.show_seconds {
        gpu.draw_text(
            sec_str,
            Rect::new(body.x + 124.0, body.y + 13.0, 52.0, 28.0),
            16.5,
            t.text_muted.with_alpha(t.text_muted.a * a),
            FontKind::Mono,
            TextAlign::Left,
        );
    }

    let day_name = match now.weekday() {
        chrono::Weekday::Mon => "Lunes",
        chrono::Weekday::Tue => "Martes",
        chrono::Weekday::Wed => "Miércoles",
        chrono::Weekday::Thu => "Jueves",
        chrono::Weekday::Fri => "Viernes",
        chrono::Weekday::Sat => "Sábado",
        chrono::Weekday::Sun => "Domingo",
    };
    let month_name = match now.month() {
        1 => "enero",
        2 => "febrero",
        3 => "marzo",
        4 => "abril",
        5 => "mayo",
        6 => "junio",
        7 => "julio",
        8 => "agosto",
        9 => "septiembre",
        10 => "octubre",
        11 => "noviembre",
        _ => "diciembre",
    };
    gpu.draw_text(
        &format!("{} {} de {}", day_name, now.day(), month_name),
        Rect::new(body.x, body.y + 46.0, 228.0, 20.0),
        12.5,
        t.text_secondary.with_alpha(t.text_secondary.a * a),
        FontKind::Body,
        TextAlign::Left,
    );

    // Subtle weather summary on right side
    let div_x = body.x + 252.0;
    gpu.draw_hairline_v(div_x, body.y + 4.0, body.y + 64.0);

    let wx_x = div_x + 16.0;
    let wx_w = body.right() - wx_x;
    if let Some(ref wdata) = snap.weather {
        draw_vector_icon(
            gpu,
            weather_icon(wdata.weather_code),
            Rect::new(wx_x, body.y + 8.0, 22.0, 22.0),
            t.text_secondary.with_alpha(t.text_secondary.a * a),
        );
        gpu.draw_text(
            &format!("{:.0}°", wdata.temp_c),
            Rect::new(wx_x + 28.0, body.y, 76.0, 38.0),
            28.0,
            t.text_primary.with_alpha(t.text_primary.a * a),
            FontKind::DisplaySemiBold,
            TextAlign::Left,
        );
        gpu.draw_text(
            &wdata.city,
            Rect::new(wx_x, body.y + 36.0, wx_w, 16.0),
            11.5,
            t.text_primary.with_alpha(0.86 * a),
            FontKind::BodyMedium,
            TextAlign::Left,
        );
        gpu.draw_text(
            weather_description_es(wdata.weather_code),
            Rect::new(wx_x, body.y + 51.0, wx_w, 15.0),
            10.5,
            t.text_muted.with_alpha(t.text_muted.a * a),
            FontKind::Body,
            TextAlign::Left,
        );
    } else {
        gpu.draw_text(
            "Clima no disponible",
            Rect::new(wx_x, body.y + 20.0, wx_w, 22.0),
            11.5,
            t.text_muted.with_alpha(t.text_muted.a * a),
            FontKind::Body,
            TextAlign::Left,
        );
    }

    // Agenda section (upcoming ICS events for next 7 days)
    let agenda_top = body.y + 82.0;
    gpu.draw_hairline_h(body.x, body.right(), agenda_top);

    draw_vector_icon(
        gpu,
        VectorIcon::Calendar,
        Rect::new(body.x, agenda_top + 11.0, 14.0, 14.0),
        t.text_muted.with_alpha(t.text_muted.a * a),
    );
    gpu.draw_text(
        "Próximos eventos",
        Rect::new(body.x + 20.0, agenda_top + 9.0, 180.0, 18.0),
        11.0,
        t.text_muted.with_alpha(t.text_muted.a * a),
        FontKind::BodyMedium,
        TextAlign::Left,
    );

    let upcoming = upcoming_events_for_today(&snap.calendar_events, 4);
    let mut ey = agenda_top + 34.0;
    if upcoming.is_empty() {
        let msg = if snap.config.calendars.is_empty() {
            "Añade un calendario .ics en Ajustes para ver tu agenda"
        } else {
            "Sin eventos próximos en los siguientes 7 días"
        };
        gpu.draw_text(
            msg,
            Rect::new(body.x, ey + 18.0, body.w, 24.0),
            11.5,
            t.text_muted.with_alpha(0.85 * a),
            FontKind::Body,
            TextAlign::Center,
        );
    } else {
        let today = now.date_naive();
        for ev in upcoming {
            if ey + 26.0 > body.bottom() - 2.0 {
                break;
            }
            let dot_col = Color::from_hex(&ev.color)
                .unwrap_or(Color::from_rgb_f32(snap.accent.rgb, 1.0))
                .with_alpha(a);
            gpu.fill_circle(body.x + 5.0, ey + 11.0, 3.2, dot_col);

            let date_label = if let Ok(d) = NaiveDate::parse_from_str(&ev.date, "%Y-%m-%d") {
                if d == today {
                    "Hoy".to_string()
                } else if d == today + chrono::Duration::days(1) {
                    "Mañana".to_string()
                } else {
                    format!("{:02}/{:02}", d.day(), d.month())
                }
            } else {
                ev.date.clone()
            };
            let time_label = if ev.all_day {
                format!("{} · Todo el día", date_label)
            } else if let Some(ref st) = ev.start_time {
                format!("{} · {}", date_label, st)
            } else {
                date_label
            };

            gpu.draw_text(
                &ev.title,
                Rect::new(body.x + 16.0, ey, body.w - 138.0, 22.0),
                12.0,
                t.text_primary.with_alpha(0.92 * a),
                FontKind::BodyMedium,
                TextAlign::Left,
            );
            gpu.draw_text(
                &time_label,
                Rect::new(body.right() - 118.0, ey, 118.0, 22.0),
                10.5,
                t.text_muted.with_alpha(t.text_muted.a * a),
                FontKind::Mono,
                TextAlign::Right,
            );
            ey += 26.0;
        }
    }
}

pub fn render_music_tab(
    view: &mut ZenithView,
    gpu: &mut GpuSurface,
    snap: &AppSnapshot,
    body: Rect,
    a: f32,
) {
    let t = gpu.theme();
    if !snap.media.has_session {
        draw_vector_icon(
            gpu,
            VectorIcon::Music,
            Rect::new(body.center_x() - 14.0, body.center_y() - 28.0, 28.0, 28.0),
            t.text_muted.with_alpha(0.65 * a),
        );
        gpu.draw_text(
            "Nada en reproducción",
            Rect::new(body.x, body.center_y() + 8.0, body.w, 22.0),
            12.5,
            t.text_muted.with_alpha(t.text_muted.a * a),
            FontKind::Body,
            TextAlign::Center,
        );
        return;
    }

    let art_sz = 64.0;
    let art_rect = Rect::new(body.x, body.y + 2.0, art_sz, art_sz);
    let art_drawn = snap
        .media
        .art_key
        .as_deref()
        .and_then(icons::get_cached_icon)
        .map(|bmp| {
            let key = snap.media.art_key.as_deref().unwrap_or_default();
            gpu.draw_bgra_bitmap_rounded(key, &bmp, art_rect, 11.0, a);
        })
        .is_some();
    if !art_drawn {
        gpu.fill_rounded_rect(art_rect, 11.0, t.surface_hover.with_alpha(t.surface_hover.a * a));
        draw_vector_icon(
            gpu,
            VectorIcon::Music,
            art_rect.inset(20.0),
            t.text_muted.with_alpha(t.text_muted.a * a),
        );
    }

    let info_x = art_rect.right() + 14.0;
    let info_w = body.right() - info_x;
    gpu.draw_text_top(
        &snap.media.title,
        Rect::new(info_x, body.y + 2.0, info_w, 24.0),
        16.5,
        t.text_primary.with_alpha(t.text_primary.a * a),
        FontKind::DisplaySemiBold,
        TextAlign::Left,
    );
    let sub = if snap.media.album.is_empty() {
        snap.media.artist.clone()
    } else {
        format!("{} · {}", snap.media.artist, snap.media.album)
    };
    gpu.draw_text_top(
        &sub,
        Rect::new(info_x, body.y + 26.0, info_w, 18.0),
        11.5,
        t.text_secondary.with_alpha(t.text_secondary.a * a),
        FontKind::Body,
        TextAlign::Left,
    );

    // Compact transport buttons aligned inside header row
    let btn_y = body.y + 48.0;
    let btns = [
        (
            Rect::new(info_x, btn_y - 4.0, 26.0, 26.0),
            ZenithAction::MediaPrev,
            VectorIcon::Prev,
            false,
        ),
        (
            Rect::new(info_x + 32.0, btn_y - 6.0, 30.0, 30.0),
            ZenithAction::MediaPlayPause,
            if snap.media.is_playing {
                VectorIcon::Pause
            } else {
                VectorIcon::Play
            },
            true,
        ),
        (
            Rect::new(info_x + 68.0, btn_y - 4.0, 26.0, 26.0),
            ZenithAction::MediaNext,
            VectorIcon::Next,
            false,
        ),
    ];
    for (r, act, icon, is_main) in btns {
        let hovered = view.hover == Some(act);
        let sc = if view.pressed == Some(act) {
            view.press_scale.value
        } else {
            1.0
        };
        let bg = if is_main {
            t.text_primary.with_alpha(if hovered { a } else { 0.92 * a })
        } else if hovered {
            t.surface_active.with_alpha(t.surface_active.a * a)
        } else {
            t.surface_subtle.with_alpha(t.surface_subtle.a * a)
        };
        gpu.fill_circle(r.center_x(), r.center_y(), r.w * 0.5 * sc, bg);
        let fg = if is_main {
            t.on_primary_btn.with_alpha(a)
        } else {
            t.text_primary.with_alpha(if hovered { a } else { 0.80 * a })
        };
        draw_vector_icon(gpu, icon, r.inset(if is_main { 8.0 } else { 6.5 }), fg);
        view.hit_map.push(r, act);
    }

    // Interactive seek scrubber track
    let scrub_y = body.y + 82.0;
    let frac = if snap.media.duration_secs > 0.1 {
        (snap.media.position_secs / snap.media.duration_secs) as f32
    } else {
        0.0
    };
    let scrub_hit = Rect::new(body.x, scrub_y - 6.0, body.w, 16.0);
    let track = Rect::new(body.x, scrub_y, body.w, 3.5);
    gpu.fill_rounded_rect(track, 1.75, t.surface_active.with_alpha(t.surface_active.a * a));
    let fill_w = track.w * frac.clamp(0.0, 1.0);
    if fill_w > 1.0 {
        let col = snap
            .media
            .accent_rgb
            .map(|rgb| Color::from_rgb_f32(rgb, 0.96 * a))
            .unwrap_or_else(|| t.text_primary.with_alpha(0.92 * a));
        gpu.fill_rounded_rect(Rect::new(track.x, track.y, fill_w, track.h), 1.75, col);
        gpu.fill_circle(
            track.x + fill_w,
            track.center_y(),
            if view.dragging_scrubber { 6.0 } else { 4.5 },
            if t.light_t > 0.5 {
                Color::WHITE.with_alpha(a)
            } else {
                t.text_primary.with_alpha(a)
            },
        );
    }
    view.last_scrubber_rect = Some(scrub_hit);
    view.hit_map.push(scrub_hit, ZenithAction::MediaSeek);

    gpu.draw_text(
        &fmt_time(snap.media.position_secs),
        Rect::new(body.x, scrub_y + 7.0, 56.0, 14.0),
        10.0,
        t.text_muted.with_alpha(t.text_muted.a * a),
        FontKind::Mono,
        TextAlign::Left,
    );
    gpu.draw_text(
        &fmt_time(snap.media.duration_secs),
        Rect::new(body.right() - 56.0, scrub_y + 7.0, 56.0, 14.0),
        10.0,
        t.text_muted.with_alpha(t.text_muted.a * a),
        FontKind::Mono,
        TextAlign::Right,
    );

    // Synced / plain lyrics panel
    let lyr_top = body.y + 108.0;
    gpu.draw_hairline_h(body.x, body.right(), lyr_top);
    let lyr_area = Rect::new(
        body.x,
        lyr_top + 8.0,
        body.w,
        (body.bottom() - lyr_top - 10.0).max(20.0),
    );

    if !snap.lyrics.lines.is_empty() {
        let lines = &snap.lyrics.lines;
        let scroll_pos = view.lyric_scroll_idx.value;
        let row_h = 22.0;
        let center_y = lyr_area.center_y();
        let start_idx = (scroll_pos.floor() as isize - 4).max(0) as usize;
        let end_idx = (scroll_pos.ceil() as usize + 4).min(lines.len().saturating_sub(1));
        gpu.push_clip(lyr_area);
        for (idx, line) in lines
            .iter()
            .enumerate()
            .skip(start_idx)
            .take(end_idx.saturating_sub(start_idx) + 1)
        {
            let delta = idx as f32 - scroll_pos;
            let y = center_y + delta * row_h - row_h * 0.5;
            if y + row_h < lyr_area.y - row_h || y > lyr_area.bottom() + row_h {
                continue;
            }
            let dist = delta.abs();
            let focus = (1.0 - dist).clamp(0.0, 1.0);
            let mut alpha_mult = (1.0 / (1.0 + dist * 0.85)).clamp(0.16, 1.0);
            let dist_to_edge = (y + row_h * 0.5 - lyr_area.y)
                .min(lyr_area.bottom() - (y + row_h * 0.5));
            if dist_to_edge < 18.0 {
                alpha_mult *= (dist_to_edge / 18.0).clamp(0.0, 1.0);
            }
            let font_size = 11.2 + 2.0 * focus;
            let r = Rect::new(lyr_area.x, y, lyr_area.w, row_h);
            gpu.draw_text(
                &line.text,
                r,
                font_size,
                t.text_primary.with_alpha(alpha_mult * a),
                if dist < 0.45 {
                    FontKind::BodySemiBold
                } else {
                    FontKind::Body
                },
                TextAlign::Center,
            );
        }
        gpu.pop_clip();
    } else if !snap.lyrics.plain.is_empty() {
        let row_h = 19.0;
        let max_rows = (lyr_area.h / row_h).floor() as usize;
        for (slot, line) in snap.lyrics.plain.iter().take(max_rows.max(1)).enumerate() {
            let r = Rect::new(lyr_area.x, lyr_area.y + slot as f32 * row_h, lyr_area.w, row_h);
            gpu.draw_text(
                line,
                r,
                11.0,
                t.text_secondary.with_alpha(0.75 * a),
                FontKind::Body,
                TextAlign::Center,
            );
        }
    } else {
        gpu.draw_text(
            "Letras sincronizadas no disponibles para esta pista",
            lyr_area,
            11.0,
            t.text_muted.with_alpha(0.8 * a),
            FontKind::Body,
            TextAlign::Center,
        );
    }
}

pub fn render_timers_tab(
    view: &mut ZenithView,
    gpu: &mut GpuSurface,
    snap: &AppSnapshot,
    body: Rect,
    a: f32,
) {
    let th = gpu.theme();
    let t = &snap.timer;
    let sw_mode = t.mode == TimerMode::Stopwatch;

    // Gliding segmented mode toggle: Cuenta atrás | Cronómetro (open-ui ref 1188853640)
    let seg_w = 216.0;
    let seg_h = 26.0;
    let seg_x = body.center_x() - seg_w * 0.5;
    let seg_rect = Rect::new(seg_x, body.y, seg_w, seg_h);
    gpu.fill_rounded_rect(seg_rect, 13.0, th.surface_subtle.with_alpha(th.surface_subtle.a * 1.4 * a));

    let half_w = seg_w * 0.5 - 2.0;
    let slide = view.timer_mode_x.value.clamp(0.0, 1.0);
    let pill_x = seg_x + 2.0 + slide * (half_w);
    gpu.fill_rounded_rect(
        Rect::new(pill_x, body.y + 2.0, half_w, seg_h - 4.0),
        11.0,
        th.surface_pill.with_alpha(th.surface_pill.a * a),
    );
    let left_seg = Rect::new(seg_x + 2.0, body.y + 2.0, half_w, seg_h - 4.0);
    let right_seg = Rect::new(seg_x + seg_w * 0.5, body.y + 2.0, half_w, seg_h - 4.0);
    gpu.draw_text(
        "Cuenta atrás",
        left_seg,
        11.0,
        if !sw_mode {
            th.text_primary.with_alpha(th.text_primary.a * a)
        } else {
            th.text_muted.with_alpha(th.text_muted.a * a)
        },
        FontKind::BodyMedium,
        TextAlign::Center,
    );
    gpu.draw_text(
        "Cronómetro",
        right_seg,
        11.0,
        if sw_mode {
            th.text_primary.with_alpha(th.text_primary.a * a)
        } else {
            th.text_muted.with_alpha(th.text_muted.a * a)
        },
        FontKind::BodyMedium,
        TextAlign::Center,
    );
    view.hit_map.push(left_seg, ZenithAction::TimerSetMode(TimerMode::Countdown));
    view.hit_map.push(right_seg, ZenithAction::TimerSetMode(TimerMode::Stopwatch));

    if !sw_mode {
        let secs = t.remaining_ms.div_ceil(1000);
        let h = secs / 3600;
        let m = (secs % 3600) / 60;
        let s = secs % 60;
        let editable = t.status != TimerStatus::Running;

        // H · M · S unit columns
        let col_w = 72.0;
        let col_gap = 14.0;
        let total_w = col_w * 3.0 + col_gap * 2.0;
        let start_x = body.center_x() - total_w * 0.5;
        let digits_y = body.y + 42.0;

        for (i, (unit, val, lbl)) in [('h', h, "H"), ('m', m, "M"), ('s', s, "S")]
            .into_iter()
            .enumerate()
        {
            let cx = start_x + i as f32 * (col_w + col_gap);
            let card = Rect::new(cx, digits_y, col_w, 66.0);
            gpu.fill_rounded_rect(card, 12.0, th.surface_subtle.with_alpha(th.surface_subtle.a * a));
            gpu.draw_text(
                &format!("{:02}", val),
                Rect::new(cx, digits_y + 6.0, col_w, 40.0),
                30.0,
                if t.status == TimerStatus::Finished {
                    Color::OK.with_alpha(a)
                } else {
                    th.text_primary.with_alpha(th.text_primary.a * a)
                },
                FontKind::DisplaySemiBold,
                TextAlign::Center,
            );
            gpu.draw_text(
                lbl,
                Rect::new(cx, digits_y + 46.0, col_w, 14.0),
                9.5,
                th.text_muted.with_alpha(th.text_muted.a * a),
                FontKind::Mono,
                TextAlign::Center,
            );

            if editable {
                let plus_r = Rect::new(cx + col_w - 20.0, digits_y + 4.0, 16.0, 16.0);
                let minus_r = Rect::new(cx + 4.0, digits_y + 4.0, 16.0, 16.0);
                draw_vector_icon(gpu, VectorIcon::Plus, plus_r.inset(3.0), th.text_muted.with_alpha(th.text_muted.a * a));
                draw_vector_icon(gpu, VectorIcon::Minus, minus_r.inset(3.0), th.text_muted.with_alpha(th.text_muted.a * a));
                view.hit_map.push(plus_r, ZenithAction::TimerAdjust(unit, 1));
                view.hit_map.push(minus_r, ZenithAction::TimerAdjust(unit, -1));
            }
        }

        // Progress bar
        let bar = Rect::new(body.x + 28.0, digits_y + 78.0, body.w - 56.0, 3.0);
        gpu.fill_rounded_rect(bar, 1.5, th.surface_active.with_alpha(th.surface_active.a * a));
        let p = t.progress_fraction();
        if p > 0.005 {
            gpu.fill_rounded_rect(
                Rect::new(bar.x, bar.y, bar.w * p, bar.h),
                1.5,
                Color::from_rgb_f32(snap.accent.rgb, 0.92 * a),
            );
        }

        // Presets row
        let preset_y = digits_y + 92.0;
        let pw = 56.0;
        let pgap = 8.0;
        let pcount = t.presets.len().min(4);
        let ptotal = pcount as f32 * pw + pcount.saturating_sub(1) as f32 * pgap;
        let mut px = body.center_x() - ptotal * 0.5;
        for preset in t.presets.iter().take(4) {
            let pr = Rect::new(px, preset_y, pw, 24.0);
            let hovered = view.hover == Some(ZenithAction::TimerPreset(preset.seconds));
            gpu.fill_rounded_rect(
                pr,
                12.0,
                if hovered {
                    th.surface_active.with_alpha(th.surface_active.a * a)
                } else {
                    th.surface_hover.with_alpha(th.surface_hover.a * a)
                },
            );
            gpu.draw_text(
                &preset.label,
                pr,
                11.0,
                th.text_primary.with_alpha(0.9 * a),
                FontKind::Mono,
                TextAlign::Center,
            );
            view.hit_map.push(pr, ZenithAction::TimerPreset(preset.seconds));
            px += pw + pgap;
        }

        // Primary controls: Reset | Play/Pause
        let ctrl_y = body.bottom() - 40.0;
        let play_r = Rect::new(body.center_x() - 22.0, ctrl_y, 44.0, 40.0);
        gpu.fill_rounded_rect(play_r, 20.0, th.text_primary.with_alpha(0.94 * a));
        draw_vector_icon(
            gpu,
            if t.status == TimerStatus::Running {
                VectorIcon::Pause
            } else {
                VectorIcon::Play
            },
            play_r.inset(11.0),
            th.on_primary_btn.with_alpha(a),
        );
        view.hit_map.push(play_r, ZenithAction::TimerToggle);

        let reset_r = Rect::new(body.center_x() + 34.0, ctrl_y + 4.0, 32.0, 32.0);
        gpu.fill_circle(
            reset_r.center_x(),
            reset_r.center_y(),
            16.0,
            th.surface_hover.with_alpha(th.surface_hover.a * a),
        );
        draw_vector_icon(
            gpu,
            VectorIcon::RotateCcw,
            reset_r.inset(8.0),
            th.text_secondary.with_alpha(th.text_secondary.a * a),
        );
        view.hit_map.push(reset_r, ZenithAction::TimerReset);

        if t.status == TimerStatus::Finished {
            gpu.draw_text(
                "¡Tiempo cumplido!",
                Rect::new(body.x, ctrl_y + 8.0, 160.0, 24.0),
                11.5,
                Color::OK.with_alpha(a),
                FontKind::BodyMedium,
                TextAlign::Left,
            );
        }
    } else {
        // Stopwatch mode
        gpu.draw_text(
            &format_stopwatch_ms(t.stopwatch.elapsed_ms),
            Rect::new(body.x, body.y + 42.0, body.w, 48.0),
            36.0,
            th.text_primary.with_alpha(th.text_primary.a * a),
            FontKind::DisplaySemiBold,
            TextAlign::Center,
        );

        let ctrl_y = body.y + 98.0;
        let toggle_r = Rect::new(body.center_x() - 22.0, ctrl_y, 44.0, 36.0);
        gpu.fill_rounded_rect(toggle_r, 18.0, th.text_primary.with_alpha(0.94 * a));
        draw_vector_icon(
            gpu,
            if t.stopwatch.running {
                VectorIcon::Pause
            } else {
                VectorIcon::Play
            },
            toggle_r.inset(9.5),
            th.on_primary_btn.with_alpha(a),
        );
        view.hit_map.push(toggle_r, ZenithAction::StopwatchToggle);

        let lap_r = Rect::new(body.center_x() - 68.0, ctrl_y + 2.0, 32.0, 32.0);
        gpu.fill_circle(
            lap_r.center_x(),
            lap_r.center_y(),
            16.0,
            th.surface_hover.with_alpha(th.surface_hover.a * a),
        );
        draw_vector_icon(gpu, VectorIcon::Flag, lap_r.inset(8.0), th.text_secondary.with_alpha(th.text_secondary.a * a));
        view.hit_map.push(lap_r, ZenithAction::StopwatchLap);

        let reset_r = Rect::new(body.center_x() + 36.0, ctrl_y + 2.0, 32.0, 32.0);
        gpu.fill_circle(
            reset_r.center_x(),
            reset_r.center_y(),
            16.0,
            th.surface_hover.with_alpha(th.surface_hover.a * a),
        );
        draw_vector_icon(
            gpu,
            VectorIcon::RotateCcw,
            reset_r.inset(8.0),
            th.text_secondary.with_alpha(th.text_secondary.a * a),
        );
        view.hit_map.push(reset_r, ZenithAction::StopwatchReset);

        let mut ly = body.y + 148.0;
        gpu.draw_hairline_h(body.x + 24.0, body.right() - 24.0, ly - 6.0);
        let total_laps = t.stopwatch.laps.len();
        for (i, lap_ms) in t.stopwatch.laps.iter().take(4).enumerate() {
            if ly + 18.0 > body.bottom() {
                break;
            }
            gpu.draw_text(
                &format!("Vuelta {}", total_laps - i),
                Rect::new(body.x + 36.0, ly, 120.0, 18.0),
                11.0,
                th.text_muted.with_alpha(th.text_muted.a * a),
                FontKind::Body,
                TextAlign::Left,
            );
            gpu.draw_text(
                &format_stopwatch_ms(*lap_ms),
                Rect::new(body.right() - 160.0, ly, 124.0, 18.0),
                11.0,
                th.text_primary.with_alpha(0.9 * a),
                FontKind::Mono,
                TextAlign::Right,
            );
            ly += 20.0;
        }
    }
}

pub fn render_system_tab(
    view: &ZenithView,
    gpu: &mut GpuSurface,
    snap: &AppSnapshot,
    body: Rect,
    a: f32,
) {
    let t = gpu.theme();
    // Detailed weather header
    if let Some(ref wdata) = snap.weather {
        draw_vector_icon(
            gpu,
            weather_icon(wdata.weather_code),
            Rect::new(body.x, body.y + 6.0, 26.0, 26.0),
            t.text_primary.with_alpha(t.text_primary.a * a),
        );
        gpu.draw_text(
            &format!("{:.0}°C", wdata.temp_c),
            Rect::new(body.x + 34.0, body.y, 92.0, 36.0),
            26.0,
            t.text_primary.with_alpha(t.text_primary.a * a),
            FontKind::DisplaySemiBold,
            TextAlign::Left,
        );
        gpu.draw_text(
            &format!("{} · {}", wdata.city, weather_description_es(wdata.weather_code)),
            Rect::new(body.x + 122.0, body.y + 2.0, body.w - 122.0, 18.0),
            12.0,
            t.text_primary.with_alpha(0.9 * a),
            FontKind::BodyMedium,
            TextAlign::Right,
        );
        gpu.draw_text(
            &format!(
                "Sensación {:.0}° · {:.0}–{:.0}° · Viento {:.0} km/h",
                wdata.feels_like_c, wdata.min_c, wdata.max_c, wdata.wind_kmh
            ),
            Rect::new(body.x + 122.0, body.y + 20.0, body.w - 122.0, 16.0),
            10.5,
            t.text_muted.with_alpha(t.text_muted.a * a),
            FontKind::Mono,
            TextAlign::Right,
        );
    } else {
        gpu.draw_text(
            "Previsión meteorológica no cargada",
            Rect::new(body.x, body.y + 8.0, body.w, 22.0),
            12.0,
            t.text_muted.with_alpha(t.text_muted.a * a),
            FontKind::Body,
            TextAlign::Left,
        );
    }

    let metrics_top = body.y + 52.0;
    gpu.draw_hairline_h(body.x, body.right(), metrics_top);

    let rows = [
        (
            "CPU",
            view.cpu_anim.value,
            format!("{}%", snap.stats.cpu_percent),
        ),
        (
            "RAM",
            view.ram_anim.value,
            format!(
                "{:.1} / {:.1} GB",
                snap.stats.ram_used_gb, snap.stats.ram_total_gb
            ),
        ),
    ];
    for (i, (label, pct_f, detail)) in rows.iter().enumerate() {
        let row_y = metrics_top + 14.0 + i as f32 * 28.0;
        gpu.draw_text(
            label,
            Rect::new(body.x, row_y, 40.0, 18.0),
            11.0,
            t.text_muted.with_alpha(t.text_muted.a * a),
            FontKind::Mono,
            TextAlign::Left,
        );
        let track = Rect::new(body.x + 48.0, row_y + 7.5, body.w - 160.0, 3.5);
        gpu.fill_rounded_rect(track, 1.75, t.surface_active.with_alpha(t.surface_active.a * a));
        let fill_w = track.w * (*pct_f / 100.0).clamp(0.0, 1.0);
        if fill_w > 1.0 {
            gpu.fill_rounded_rect(
                Rect::new(track.x, track.y, fill_w, track.h),
                1.75,
                t.text_primary.with_alpha(0.86 * a),
            );
        }
        gpu.draw_text(
            detail,
            Rect::new(body.right() - 104.0, row_y, 104.0, 18.0),
            11.0,
            t.text_secondary.with_alpha(t.text_secondary.a * a),
            FontKind::Mono,
            TextAlign::Right,
        );
    }

    // Battery + Bluetooth devices section
    let bt_top = metrics_top + 78.0;
    gpu.draw_hairline_h(body.x, body.right(), bt_top);
    let mut dy = bt_top + 12.0;

    if snap.power.has_battery {
        draw_vector_icon(
            gpu,
            VectorIcon::Battery {
                percent: snap.power.percent,
                charging: snap.power.charging,
            },
            Rect::new(body.x, dy, 18.0, 18.0),
            t.text_secondary.with_alpha(t.text_secondary.a * a),
        );
        let bat_txt = if snap.power.charging {
            format!("Batería PC · {}% · Cargando", snap.power.percent)
        } else {
            format!("Batería PC · {}%", snap.power.percent)
        };
        gpu.draw_text(
            &bat_txt,
            Rect::new(body.x + 24.0, dy, 260.0, 18.0),
            11.0,
            t.text_secondary.with_alpha(t.text_secondary.a * a),
            FontKind::Mono,
            TextAlign::Left,
        );
        dy += 26.0;
    }

    if snap.config.show_bluetooth_hud {
        draw_vector_icon(
            gpu,
            VectorIcon::Bluetooth,
            Rect::new(body.x, dy + 1.0, 14.0, 14.0),
            t.text_muted.with_alpha(t.text_muted.a * a),
        );
        gpu.draw_text(
            "Periféricos Bluetooth",
            Rect::new(body.x + 20.0, dy - 1.0, 180.0, 18.0),
            10.5,
            t.text_muted.with_alpha(t.text_muted.a * a),
            FontKind::BodyMedium,
            TextAlign::Left,
        );
        dy += 22.0;

        if snap.bluetooth.is_empty() {
            gpu.draw_text(
                "Sin dispositivos Bluetooth con batería detectados",
                Rect::new(body.x, dy, body.w, 20.0),
                11.0,
                t.text_muted.with_alpha(0.78 * a),
                FontKind::Body,
                TextAlign::Left,
            );
        } else {
            for dev in snap.bluetooth.iter().take(3) {
                if dy + 22.0 > body.bottom() {
                    break;
                }
                draw_vector_icon(
                    gpu,
                    bt_icon(&dev.kind),
                    Rect::new(body.x + 2.0, dy + 3.0, 15.0, 15.0),
                    t.text_secondary.with_alpha(t.text_secondary.a * a),
                );
                gpu.draw_text(
                    &dev.name,
                    Rect::new(body.x + 24.0, dy, body.w - 92.0, 20.0),
                    11.5,
                    t.text_primary.with_alpha(0.9 * a),
                    FontKind::Body,
                    TextAlign::Left,
                );
                if let Some(pct) = dev.battery {
                    gpu.draw_text(
                        &format!("{}%", pct),
                        Rect::new(body.right() - 60.0, dy, 60.0, 20.0),
                        11.0,
                        if pct <= 20 {
                            Color::DANGER.with_alpha(a)
                        } else {
                            t.text_secondary.with_alpha(t.text_secondary.a * a)
                        },
                        FontKind::Mono,
                        TextAlign::Right,
                    );
                }
                dy += 22.0;
            }
        }
    }
}

pub fn timer_compact_label(snap: &AppSnapshot) -> Option<(String, f32, bool)> {
    let t = &snap.timer;
    match t.status {
        TimerStatus::Running => Some((format_hms(t.remaining_ms), t.progress_fraction(), false)),
        TimerStatus::Finished => Some(("00:00".to_string(), 0.0, true)),
        _ => None,
    }
}

pub fn render_notifications_tab(
    view: &mut ZenithView,
    gpu: &mut GpuSurface,
    snap: &AppSnapshot,
    body: Rect,
    a: f32,
) {
    let t = gpu.theme();
    // Top bar: DND toggle + unread count + refresh
    let dnd = snap.config.dnd_enabled;
    let dnd_r = Rect::new(body.x, body.y, 132.0, 26.0);
    gpu.fill_rounded_rect(
        dnd_r,
        13.0,
        if dnd {
            Color::WARN.with_alpha(0.22 * a)
        } else {
            t.surface_hover.with_alpha(t.surface_hover.a * a)
        },
    );
    draw_vector_icon(
        gpu,
        if dnd { VectorIcon::BellOff } else { VectorIcon::Bell },
        Rect::new(dnd_r.x + 9.0, dnd_r.center_y() - 7.0, 14.0, 14.0),
        if dnd {
            Color::WARN.with_alpha(a)
        } else {
            t.text_secondary.with_alpha(t.text_secondary.a * a)
        },
    );
    gpu.draw_text(
        if dnd { "No molestar" } else { "Avisos activos" },
        Rect::new(dnd_r.x + 28.0, dnd_r.y, dnd_r.w - 34.0, dnd_r.h),
        10.5,
        if dnd {
            Color::WARN.with_alpha(a)
        } else {
            t.text_primary.with_alpha(0.9 * a)
        },
        FontKind::BodyMedium,
        TextAlign::Left,
    );
    view.hit_map.push(dnd_r, ZenithAction::ToggleDnd);

    let count_txt = format!("{} recientes", snap.notifications.len());
    let has_notifs = !snap.notifications.is_empty();
    let count_right = if has_notifs {
        body.right() - 108.0
    } else {
        body.right() - 32.0
    };
    gpu.draw_text(
        &count_txt,
        Rect::new(count_right - 96.0, body.y, 96.0, 26.0),
        10.5,
        t.text_muted.with_alpha(t.text_muted.a * a),
        FontKind::Mono,
        TextAlign::Right,
    );
    if has_notifs {
        let clr_r = Rect::new(body.right() - 102.0, body.y, 70.0, 26.0);
        let clr_hov = view.hover == Some(ZenithAction::ClearNotifications);
        gpu.fill_rounded_rect(
            clr_r,
            13.0,
            if clr_hov {
                t.surface_active.with_alpha(t.surface_active.a * a)
            } else {
                t.surface_hover.with_alpha(t.surface_hover.a * a)
            },
        );
        draw_vector_icon(
            gpu,
            VectorIcon::Trash,
            Rect::new(clr_r.x + 8.0, clr_r.center_y() - 6.0, 12.0, 12.0),
            if clr_hov {
                t.text_primary.with_alpha(t.text_primary.a * a)
            } else {
                t.text_muted.with_alpha(t.text_muted.a * a)
            },
        );
        gpu.draw_text(
            "Limpiar",
            Rect::new(clr_r.x + 22.0, clr_r.y, clr_r.w - 26.0, clr_r.h),
            10.2,
            if clr_hov {
                t.text_primary.with_alpha(t.text_primary.a * a)
            } else {
                t.text_secondary.with_alpha(t.text_secondary.a * a)
            },
            FontKind::BodyMedium,
            TextAlign::Left,
        );
        view.hit_map.push(clr_r, ZenithAction::ClearNotifications);
    }
    let ref_r = Rect::new(body.right() - 26.0, body.y, 26.0, 26.0);
    gpu.fill_circle(
        ref_r.center_x(),
        ref_r.center_y(),
        13.0,
        t.surface_hover.with_alpha(t.surface_hover.a * a),
    );
    draw_vector_icon(
        gpu,
        VectorIcon::Refresh,
        ref_r.inset(6.5),
        t.text_secondary.with_alpha(t.text_secondary.a * a),
    );
    view.hit_map.push(ref_r, ZenithAction::RefreshNotifications);

    let list_top = body.y + 34.0;
    gpu.draw_hairline_h(body.x, body.right(), list_top);

    if snap.notifications.is_empty() {
        gpu.draw_text(
            "Sin notificaciones recientes en Windows",
            Rect::new(body.x, list_top + 12.0, body.w, body.bottom() - list_top - 12.0),
            12.0,
            t.text_muted.with_alpha(t.text_muted.a * a),
            FontKind::Body,
            TextAlign::Center,
        );
        return;
    }

    let now_ms = horizon_core::timers::now_epoch_ms() as i64;
    let row_h = 44.0;
    let gap = 4.0;
    let max_scroll = (snap.notifications.len().saturating_sub(4)) as f32 * (row_h + gap);
    view.notif_scroll = view.notif_scroll.clamp(0.0, max_scroll);
    let skip = (view.notif_scroll / (row_h + gap)).floor() as usize;

    let mut ry = list_top + 8.0;
    for (idx, n) in snap.notifications.iter().enumerate().skip(skip) {
        if ry + row_h > body.bottom() {
            break;
        }
        let rr = Rect::new(body.x, ry, body.w, row_h);
        let del_r = Rect::new(rr.right() - 28.0, rr.center_y() - 11.0, 22.0, 22.0);
        let del_hov = view.hover == Some(ZenithAction::DismissNotification(n.id));
        let hovered = view.hover == Some(ZenithAction::ClickNotification(idx)) || del_hov;
        gpu.fill_rounded_rect(
            rr,
            10.0,
            if hovered {
                t.surface_hover.with_alpha(t.surface_hover.a * a)
            } else {
                t.surface_subtle.with_alpha(t.surface_subtle.a * a)
            },
        );

        let av_r = Rect::new(rr.x + 8.0, rr.center_y() - 13.0, 26.0, 26.0);
        let drawn = n
            .avatar_key
            .as_deref()
            .and_then(icons::get_cached_icon)
            .map(|bmp| {
                let k = n.avatar_key.as_deref().unwrap_or_default();
                gpu.draw_bgra_bitmap_rounded(k, &bmp, av_r, 8.0, a);
            })
            .is_some();
        if !drawn {
            gpu.fill_rounded_rect(av_r, 8.0, t.surface_active.with_alpha(t.surface_active.a * a));
            let ch = n.app.chars().next().unwrap_or('W').to_string();
            gpu.draw_text(&ch, av_r, 11.5, t.text_primary.with_alpha(t.text_primary.a * a), FontKind::DisplaySemiBold, TextAlign::Center);
        }

        let age_s = ((now_ms - n.timestamp_ms) / 1000).max(0);
        let age_txt = if age_s < 60 {
            "ahora".to_string()
        } else if age_s < 3600 {
            format!("{}m", age_s / 60)
        } else if age_s < 86_400 {
            format!("{}h", age_s / 3600)
        } else {
            format!("{}d", age_s / 86_400)
        };

        gpu.draw_text(
            &format!("{} · {}", n.title, n.app),
            Rect::new(av_r.right() + 10.0, rr.y + 4.0, rr.w - 118.0, 18.0),
            11.5,
            t.text_primary.with_alpha(0.95 * a),
            FontKind::BodyMedium,
            TextAlign::Left,
        );
        gpu.draw_text(
            &age_txt,
            Rect::new(del_r.x - 44.0, rr.y + 4.0, 40.0, 18.0),
            9.5,
            t.text_muted.with_alpha(t.text_muted.a * a),
            FontKind::Mono,
            TextAlign::Right,
        );
        if !n.body.is_empty() {
            gpu.draw_text(
                &n.body,
                Rect::new(av_r.right() + 10.0, rr.y + 22.0, rr.w - 82.0, 16.0),
                10.5,
                t.text_secondary.with_alpha(0.86 * a),
                FontKind::Body,
                TextAlign::Left,
            );
        }
        if del_hov {
            gpu.fill_circle(
                del_r.center_x(),
                del_r.center_y(),
                10.5,
                Color::rgba(1.0, 0.35, 0.35, 0.24 * a),
            );
        }
        draw_vector_icon(
            gpu,
            VectorIcon::Close,
            del_r.inset(5.5),
            if del_hov {
                Color::DANGER.with_alpha(a)
            } else {
                t.text_muted.with_alpha(0.8 * a)
            },
        );
        view.hit_map.push(rr, ZenithAction::ClickNotification(idx));
        view.hit_map.push(del_r, ZenithAction::DismissNotification(n.id));
        ry += row_h + gap;
    }
}

pub fn render_shelf_tab(
    view: &mut ZenithView,
    gpu: &mut GpuSurface,
    snap: &AppSnapshot,
    body: Rect,
    a: f32,
) {
    let t = gpu.theme();
    // Top bar: Add files + count + Clear
    let add_r = Rect::new(body.x, body.y, 108.0, 26.0);
    gpu.fill_rounded_rect(add_r, 13.0, t.surface_active.with_alpha(t.surface_active.a * a));
    draw_vector_icon(
        gpu,
        VectorIcon::Plus,
        Rect::new(add_r.x + 8.0, add_r.center_y() - 6.5, 13.0, 13.0),
        t.text_primary.with_alpha(t.text_primary.a * a),
    );
    gpu.draw_text(
        "Añadir archivo",
        Rect::new(add_r.x + 24.0, add_r.y, add_r.w - 30.0, add_r.h),
        10.5,
        t.text_primary.with_alpha(t.text_primary.a * a),
        FontKind::BodyMedium,
        TextAlign::Left,
    );
    view.hit_map.push(add_r, ZenithAction::ShelfAddFiles);

    if !snap.shelf_items.is_empty() {
        let clr_r = Rect::new(body.right() - 74.0, body.y, 74.0, 26.0);
        gpu.fill_rounded_rect(clr_r, 13.0, t.surface_hover.with_alpha(t.surface_hover.a * a));
        draw_vector_icon(
            gpu,
            VectorIcon::Trash,
            Rect::new(clr_r.x + 8.0, clr_r.center_y() - 6.0, 12.0, 12.0),
            t.text_muted.with_alpha(t.text_muted.a * a),
        );
        gpu.draw_text(
            "Vaciar",
            Rect::new(clr_r.x + 23.0, clr_r.y, clr_r.w - 28.0, clr_r.h),
            10.5,
            t.text_secondary.with_alpha(t.text_secondary.a * a),
            FontKind::Body,
            TextAlign::Left,
        );
        view.hit_map.push(clr_r, ZenithAction::ShelfClear);
    }

    let list_top = body.y + 34.0;
    gpu.draw_hairline_h(body.x, body.right(), list_top);

    if snap.shelf_items.is_empty() {
        let drop_zone = Rect::new(body.x, list_top + 16.0, body.w, body.bottom() - list_top - 24.0);
        gpu.stroke_rounded_rect(
            drop_zone,
            14.0,
            t.hairline.with_alpha(t.hairline.a * 1.5 * a),
            1.2,
        );
        draw_vector_icon(
            gpu,
            VectorIcon::Folder,
            Rect::new(drop_zone.center_x() - 14.0, drop_zone.center_y() - 28.0, 28.0, 28.0),
            t.text_muted.with_alpha(0.7 * a),
        );
        gpu.draw_text(
            "Arrastra archivos aquí o pulsa «Añadir archivo»",
            Rect::new(drop_zone.x, drop_zone.center_y() + 8.0, drop_zone.w, 22.0),
            11.5,
            t.text_muted.with_alpha(t.text_muted.a * a),
            FontKind::Body,
            TextAlign::Center,
        );
        return;
    }

    let row_h = 40.0;
    let gap = 4.0;
    let max_scroll = (snap.shelf_items.len().saturating_sub(4)) as f32 * (row_h + gap);
    view.shelf_scroll = view.shelf_scroll.clamp(0.0, max_scroll);
    let skip = (view.shelf_scroll / (row_h + gap)).floor() as usize;

    let mut ry = list_top + 8.0;
    for (idx, item) in snap.shelf_items.iter().enumerate().skip(skip) {
        if ry + row_h > body.bottom() {
            break;
        }
        let rr = Rect::new(body.x, ry, body.w, row_h);
        let row_hov = view.hover == Some(ZenithAction::ShelfOpen(idx));
        gpu.fill_rounded_rect(
            rr,
            10.0,
            if row_hov {
                t.surface_hover.with_alpha(t.surface_hover.a * a)
            } else {
                t.surface_subtle.with_alpha(t.surface_subtle.a * a)
            },
        );

        let icon_r = Rect::new(rr.x + 8.0, rr.center_y() - 11.0, 22.0, 22.0);
        let drawn = item
            .icon_key
            .as_deref()
            .and_then(icons::get_cached_icon)
            .map(|bmp| {
                let k = item.icon_key.as_deref().unwrap_or_default();
                gpu.draw_bgra_bitmap(k, &bmp, icon_r, a);
            })
            .is_some();
        if !drawn {
            draw_vector_icon(gpu, VectorIcon::Folder, icon_r.inset(2.0), t.text_secondary.with_alpha(t.text_secondary.a * a));
        }

        let open_r = Rect::new(rr.x, rr.y, rr.w - 84.0, rr.h);
        gpu.draw_text(
            &item.name,
            Rect::new(icon_r.right() + 10.0, rr.y + 3.0, open_r.w - 48.0, 18.0),
            11.5,
            if item.exists {
                t.text_primary.with_alpha(0.95 * a)
            } else {
                Color::DANGER.with_alpha(a)
            },
            FontKind::BodyMedium,
            TextAlign::Left,
        );
        let sub = if !item.exists {
            "No encontrado".to_string()
        } else if item.is_dir {
            format!("Carpeta · {} elementos", item.child_count.unwrap_or(0))
        } else if let Some(ref snip) = item.text_snippet {
            snip.clone()
        } else {
            horizon_core::shelf::format_file_size(item.size_bytes)
        };
        gpu.draw_text(
            &sub,
            Rect::new(icon_r.right() + 10.0, rr.y + 20.0, open_r.w - 48.0, 15.0),
            10.0,
            t.text_muted.with_alpha(t.text_muted.a * a),
            FontKind::Body,
            TextAlign::Left,
        );
        view.hit_map.push(open_r, ZenithAction::ShelfOpen(idx));

        // Action icons: Copy path | Reveal in Explorer | Remove
        let copy_r = Rect::new(rr.right() - 78.0, rr.center_y() - 11.0, 22.0, 22.0);
        let rev_r = Rect::new(rr.right() - 52.0, rr.center_y() - 11.0, 22.0, 22.0);
        let del_r = Rect::new(rr.right() - 26.0, rr.center_y() - 11.0, 22.0, 22.0);
        let copy_hov = view.hover == Some(ZenithAction::ShelfCopyPath(idx));
        let rev_hov = view.hover == Some(ZenithAction::ShelfReveal(idx));
        let del_hov = view.hover == Some(ZenithAction::ShelfRemove(idx));
        if copy_hov {
            gpu.fill_circle(copy_r.center_x(), copy_r.center_y(), 10.5, t.surface_active.with_alpha(t.surface_active.a * a));
        }
        if rev_hov {
            gpu.fill_circle(rev_r.center_x(), rev_r.center_y(), 10.5, t.surface_active.with_alpha(t.surface_active.a * a));
        }
        if del_hov {
            gpu.fill_circle(del_r.center_x(), del_r.center_y(), 10.5, Color::rgba(1.0, 0.35, 0.35, 0.24 * a));
        }
        draw_vector_icon(
            gpu,
            VectorIcon::Copy,
            copy_r.inset(4.5),
            if copy_hov {
                t.text_primary.with_alpha(t.text_primary.a * a)
            } else {
                t.text_muted.with_alpha(t.text_muted.a * a)
            },
        );
        draw_vector_icon(
            gpu,
            VectorIcon::ExternalLink,
            rev_r.inset(4.5),
            if rev_hov {
                t.text_primary.with_alpha(t.text_primary.a * a)
            } else {
                t.text_muted.with_alpha(t.text_muted.a * a)
            },
        );
        draw_vector_icon(
            gpu,
            VectorIcon::Trash,
            del_r.inset(4.5),
            if del_hov {
                Color::DANGER.with_alpha(a)
            } else {
                Color::DANGER.with_alpha(0.8 * a)
            },
        );
        view.hit_map.push(copy_r, ZenithAction::ShelfCopyPath(idx));
        view.hit_map.push(rev_r, ZenithAction::ShelfReveal(idx));
        view.hit_map.push(del_r, ZenithAction::ShelfRemove(idx));

        ry += row_h + gap;
    }
}

pub fn render_chat_tab(
    view: &mut ZenithView,
    gpu: &mut GpuSurface,
    snap: &AppSnapshot,
    body: Rect,
    a: f32,
    cursor: Option<Point>,
) {
    let t = gpu.theme();
    // Top bar: mode badge + New chat
    let mode_lbl = if snap.config.agy_mode == "deep" {
        "Modo: Profundo"
    } else {
        "Modo: Rápido"
    };
    let mode_r = Rect::new(body.x, body.y, 114.0, 24.0);
    gpu.fill_rounded_rect(mode_r, 12.0, t.surface_hover.with_alpha(t.surface_hover.a * a));
    gpu.draw_text(
        mode_lbl,
        mode_r,
        10.0,
        t.text_secondary.with_alpha(t.text_secondary.a * a),
        FontKind::Mono,
        TextAlign::Center,
    );
    view.hit_map.push(mode_r, ZenithAction::ChatToggleMode);

    let new_r = Rect::new(body.right() - 88.0, body.y, 88.0, 24.0);
    gpu.fill_rounded_rect(new_r, 12.0, t.surface_hover.with_alpha(t.surface_hover.a * a));
    gpu.draw_text(
        "Nuevo chat",
        new_r,
        10.0,
        t.text_secondary.with_alpha(t.text_secondary.a * a),
        FontKind::Body,
        TextAlign::Center,
    );
    view.hit_map.push(new_r, ZenithAction::ChatReset);

    let msgs_top = body.y + 32.0;
    let input_h = 34.0;
    let msgs_bottom = body.bottom() - input_h - 8.0;
    gpu.draw_hairline_h(body.x, body.right(), msgs_top);

    let area = Rect::new(body.x, msgs_top + 6.0, body.w, (msgs_bottom - msgs_top - 10.0).max(20.0));
    if snap.agy.messages.is_empty() && !snap.agy.streaming {
        draw_vector_icon(
            gpu,
            VectorIcon::Sparkles,
            Rect::new(area.center_x() - 12.0, area.center_y() - 24.0, 24.0, 24.0),
            t.text_muted.with_alpha(0.75 * a),
        );
        gpu.draw_text(
            "Pregúntale algo a Antigravity o pide una acción del PC",
            Rect::new(area.x, area.center_y() + 6.0, area.w, 20.0),
            11.0,
            t.text_muted.with_alpha(t.text_muted.a * a),
            FontKind::Body,
            TextAlign::Center,
        );
    } else {
        let base_w = area.w - 8.0;
        let pad_in = 8.0;
        let mut heights: Vec<(f32, f32)> = Vec::with_capacity(snap.agy.messages.len());
        let mut total_h = 0.0f32;
        for msg in &snap.agy.messages {
            let is_user = msg.role == "user";
            let bw = if is_user { base_w * 0.78 } else { base_w * 0.96 };
            let text_h =
                gpu.measure_text_wrapped_height(&msg.text, bw - pad_in * 2.0, 11.0, FontKind::Body);
            let bh = text_h + pad_in * 2.0;
            heights.push((bw, bh));
            total_h += bh + 6.0 + msg.actions.len() as f32 * 26.0;
        }
        let streaming_h = if snap.agy.streaming {
            let st_txt = if !snap.agy.partial_text.is_empty() {
                snap.agy.partial_text.as_str()
            } else {
                snap.agy.status.as_deref().unwrap_or("Pensando…")
            };
            let sw = base_w * 0.96;
            let text_h =
                gpu.measure_text_wrapped_height(st_txt, sw - pad_in * 2.0, 11.0, FontKind::Body);
            let sh = (text_h + pad_in * 2.0).max(34.0);
            total_h += sh + 4.0;
            Some((sw, sh, st_txt))
        } else {
            None
        };

        view.chat_max_scroll = (total_h - area.h).max(0.0);
        let content_sig = snap.agy.messages.len() * 10_000
            + snap.agy.messages.last().map(|m| m.text.len()).unwrap_or(0)
            + snap.agy.partial_text.len();
        if content_sig != view.chat_last_content_len {
            if view.chat_auto_bottom {
                view.chat_scroll = view.chat_max_scroll;
            }
            view.chat_last_content_len = content_sig;
        }
        view.chat_scroll = view.chat_scroll.clamp(0.0, view.chat_max_scroll);

        gpu.push_clip(area);
        let mut my = area.y - view.chat_scroll;
        for (mi, msg) in snap.agy.messages.iter().enumerate() {
            let is_user = msg.role == "user";
            let (bw, bh) = heights[mi];
            let bx = if is_user {
                area.x + base_w - bw
            } else {
                area.x
            };
            let bubble = Rect::new(bx, my, bw, bh);
            if bubble.bottom() >= area.y - 20.0 && bubble.y <= area.bottom() + 20.0 {
                gpu.fill_rounded_rect(
                    bubble,
                    10.0,
                    if is_user {
                        Color::from_rgb_f32(snap.accent.rgb, 0.24 * a)
                    } else if msg.role == "error" {
                        Color::DANGER.with_alpha(0.20 * a)
                    } else {
                        t.surface_subtle.with_alpha(t.surface_subtle.a * 1.25 * a)
                    },
                );
                gpu.draw_text_wrapped(
                    &msg.text,
                    bubble.inset(pad_in),
                    11.0,
                    t.text_primary.with_alpha(0.95 * a),
                    FontKind::Body,
                    TextAlign::Left,
                );
            }
            my += bh + 6.0;
            for (ai, act) in msg.actions.iter().enumerate() {
                let ar = Rect::new(area.x, my, 190.0, 22.0);
                if ar.bottom() >= area.y && ar.y <= area.bottom() {
                    gpu.fill_rounded_rect(
                        ar,
                        8.0,
                        if act.executed {
                            Color::OK.with_alpha(0.22 * a)
                        } else {
                            Color::from_rgb_f32(snap.accent.rgb, 0.28 * a)
                        },
                    );
                    let lbl = if act.executed {
                        format!("✓ {}", act.label)
                    } else {
                        format!("Ejecutar: {}", act.label)
                    };
                    gpu.draw_text(
                        &lbl,
                        ar,
                        9.8,
                        t.text_primary.with_alpha(t.text_primary.a * a),
                        FontKind::BodyMedium,
                        TextAlign::Center,
                    );
                    if !act.executed {
                        view.hit_map.push(ar, ZenithAction::ChatRunAction(mi, ai));
                    }
                }
                my += 26.0;
            }
        }
        if let Some((sw, sh, st_txt)) = streaming_h {
            let br = Rect::new(area.x, my, sw, sh);
            if br.bottom() >= area.y - 20.0 && br.y <= area.bottom() + 20.0 {
                gpu.fill_rounded_rect(br, 10.0, t.surface_subtle.with_alpha(t.surface_subtle.a * a));
                gpu.draw_text_wrapped(
                    st_txt,
                    br.inset(pad_in),
                    11.0,
                    t.text_secondary.with_alpha(t.text_secondary.a * a),
                    FontKind::Body,
                    TextAlign::Left,
                );
            }
        }
        gpu.pop_clip();

        if view.chat_max_scroll > 1.0 && area.h > 12.0 && total_h > 1.0 {
            let sb_hover = cursor
                .map(|c| area.contains(c) && c.x >= area.right() - 18.0)
                .unwrap_or(false);
            let sb_alpha = view.chat_sb_alpha.value.clamp(0.0, 1.0) * a;
            let track_r = Rect::new(area.right() - 6.0, area.y + 2.0, 6.0, area.h - 4.0);
            gpu.draw_scrollbar(
                track_r,
                area.h / total_h,
                view.chat_scroll / view.chat_max_scroll,
                sb_alpha,
                sb_hover,
            );
        }
    }

    // Input bar
    let input_r = Rect::new(body.x, body.bottom() - input_h, body.w - 38.0, input_h);
    gpu.fill_rounded_rect(
        input_r,
        12.0,
        if view.chat_focused {
            t.surface_active.with_alpha(t.surface_active.a * a)
        } else {
            t.surface_hover.with_alpha(t.surface_hover.a * a)
        },
    );
    let shown = if view.chat_input.is_empty() {
        "Escribe a Antigravity…".to_string()
    } else if view.chat_focused {
        format!("{}│", view.chat_input)
    } else {
        view.chat_input.clone()
    };
    gpu.draw_text(
        &shown,
        Rect::new(input_r.x + 12.0, input_r.y, input_r.w - 20.0, input_r.h),
        11.5,
        if view.chat_input.is_empty() {
            t.text_muted.with_alpha(t.text_muted.a * a)
        } else {
            t.text_primary.with_alpha(t.text_primary.a * a)
        },
        FontKind::Body,
        TextAlign::Left,
    );
    view.hit_map.push(input_r, ZenithAction::ChatFocusInput);

    let send_r = Rect::new(body.right() - 32.0, body.bottom() - input_h + 1.0, 32.0, 32.0);
    gpu.fill_circle(
        send_r.center_x(),
        send_r.center_y(),
        16.0,
        Color::from_rgb_f32(snap.accent.rgb, 0.90 * a),
    );
    draw_vector_icon(gpu, VectorIcon::Send, send_r.inset(8.0), t.on_accent.with_alpha(a));
    view.hit_map.push(send_r, ZenithAction::ChatSend);
}
