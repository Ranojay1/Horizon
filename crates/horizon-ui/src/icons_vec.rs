use crate::color::Color;
use crate::d2d::GpuSurface;
use crate::geom::Rect;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VectorIcon {
    LauncherGrid,
    Search,
    VolumeHigh,
    VolumeLow,
    VolumeMute,
    Desktop,
    Play,
    Pause,
    Prev,
    Next,
    Close,
    Check,
    Battery { percent: u8, charging: bool },
    WeatherSun,
    WeatherCloud,
    WeatherRain,
    Clock,
    Music,
    Timer,
    Bell,
    BellOff,
    Sparkles,
    Folder,
    Cpu,
    Settings,
    Phone,
    Mic,
    MicOff,
    Headphones,
    HeadphoneOff,
    Bluetooth,
    Gamepad,
    Calendar,
    Plus,
    Minus,
    Trash,
    Shield,
    ExternalLink,
    Copy,
    Pin,
    Refresh,
    Send,
    RotateCcw,
    Flag,
    PhoneCall,
    PhoneOff,
    Video,
    Terminal,
    Camera,
    Lock,
    Moon,
    Power,
}

/// Draws crisp, uniform 1.5px Direct2D geometric icons (zero emojis, zero bitmaps).
pub fn draw_vector_icon(gpu: &GpuSurface, icon: VectorIcon, rect: Rect, color: Color) {
    let cx = rect.center_x();
    let cy = rect.center_y();
    let s = rect.w.min(rect.h);
    let u = s / 18.0; // normalized 18x18 icon grid
    let sw = (1.5 * u).clamp(1.15, 2.0);

    match icon {
        VectorIcon::LauncherGrid => {
            let cell = 5.0 * u;
            let gap = 2.6 * u;
            let half = cell + gap * 0.5;
            let r = 1.4 * u;
            for (ox, oy) in [
                (-half, -half),
                (gap * 0.5, -half),
                (-half, gap * 0.5),
                (gap * 0.5, gap * 0.5),
            ] {
                gpu.stroke_rounded_rect_round(
                    Rect::new(cx + ox, cy + oy, cell, cell),
                    r,
                    color,
                    sw,
                );
            }
        }
        VectorIcon::Search => {
            let r = 4.8 * u;
            let ox = cx - 1.5 * u;
            let oy = cy - 1.5 * u;
            gpu.stroke_circle(ox, oy, r, color, sw);
            gpu.draw_line_round(ox + 3.6 * u, oy + 3.6 * u, cx + 6.4 * u, cy + 6.4 * u, color, sw);
        }
        VectorIcon::VolumeHigh | VectorIcon::VolumeLow | VectorIcon::VolumeMute => {
            // Speaker cone body
            gpu.fill_rounded_rect(
                Rect::new(cx - 6.8 * u, cy - 2.3 * u, 3.0 * u, 4.6 * u),
                0.8 * u,
                color,
            );
            gpu.fill_triangle(
                (cx - 4.4 * u, cy - 2.2 * u),
                (cx - 1.0 * u, cy - 5.2 * u),
                (cx - 1.0 * u, cy + 5.2 * u),
                color,
            );
            gpu.fill_triangle(
                (cx - 4.4 * u, cy - 2.2 * u),
                (cx - 1.0 * u, cy + 5.2 * u),
                (cx - 4.4 * u, cy + 2.2 * u),
                color,
            );
            match icon {
                VectorIcon::VolumeLow => {
                    gpu.draw_line_round(cx + 2.0 * u, cy - 2.4 * u, cx + 2.8 * u, cy, color, sw);
                    gpu.draw_line_round(cx + 2.8 * u, cy, cx + 2.0 * u, cy + 2.4 * u, color, sw);
                }
                VectorIcon::VolumeHigh => {
                    gpu.draw_line_round(cx + 1.8 * u, cy - 2.2 * u, cx + 2.6 * u, cy, color, sw);
                    gpu.draw_line_round(cx + 2.6 * u, cy, cx + 1.8 * u, cy + 2.2 * u, color, sw);
                    gpu.draw_line_round(cx + 4.4 * u, cy - 4.4 * u, cx + 5.8 * u, cy, color, sw);
                    gpu.draw_line_round(cx + 5.8 * u, cy, cx + 4.4 * u, cy + 4.4 * u, color, sw);
                }
                VectorIcon::VolumeMute => {
                    gpu.draw_line_round(
                        cx + 1.8 * u,
                        cy - 2.6 * u,
                        cx + 6.4 * u,
                        cy + 2.6 * u,
                        color,
                        sw,
                    );
                    gpu.draw_line_round(
                        cx + 6.4 * u,
                        cy - 2.6 * u,
                        cx + 1.8 * u,
                        cy + 2.6 * u,
                        color,
                        sw,
                    );
                }
                _ => {}
            }
        }
        VectorIcon::Desktop => {
            gpu.stroke_rounded_rect_round(
                Rect::new(cx - 6.8 * u, cy - 4.8 * u, 13.6 * u, 9.0 * u),
                1.8 * u,
                color,
                sw,
            );
            gpu.draw_line_round(cx - 3.6 * u, cy + 6.2 * u, cx + 3.6 * u, cy + 6.2 * u, color, sw);
        }
        VectorIcon::Play => {
            gpu.fill_triangle(
                (cx - 3.2 * u, cy - 4.8 * u),
                (cx + 5.0 * u, cy),
                (cx - 3.2 * u, cy + 4.8 * u),
                color,
            );
        }
        VectorIcon::Pause => {
            gpu.fill_rounded_rect(
                Rect::new(cx - 4.2 * u, cy - 4.8 * u, 2.8 * u, 9.6 * u),
                1.2 * u,
                color,
            );
            gpu.fill_rounded_rect(
                Rect::new(cx + 1.4 * u, cy - 4.8 * u, 2.8 * u, 9.6 * u),
                1.2 * u,
                color,
            );
        }
        VectorIcon::Prev => {
            gpu.fill_rounded_rect(
                Rect::new(cx - 4.8 * u, cy - 4.2 * u, 1.8 * u, 8.4 * u),
                0.9 * u,
                color,
            );
            gpu.fill_triangle(
                (cx + 4.6 * u, cy - 4.2 * u),
                (cx - 2.2 * u, cy),
                (cx + 4.6 * u, cy + 4.2 * u),
                color,
            );
        }
        VectorIcon::Next => {
            gpu.fill_rounded_rect(
                Rect::new(cx + 3.0 * u, cy - 4.2 * u, 1.8 * u, 8.4 * u),
                0.9 * u,
                color,
            );
            gpu.fill_triangle(
                (cx - 4.6 * u, cy - 4.2 * u),
                (cx + 2.2 * u, cy),
                (cx - 4.6 * u, cy + 4.2 * u),
                color,
            );
        }
        VectorIcon::Close => {
            let d = 3.6 * u;
            gpu.draw_line_round(cx - d, cy - d, cx + d, cy + d, color, sw);
            gpu.draw_line_round(cx + d, cy - d, cx - d, cy + d, color, sw);
        }
        VectorIcon::Check => {
            gpu.draw_line_round(cx - 4.2 * u, cy + 0.2 * u, cx - 1.2 * u, cy + 3.2 * u, color, sw);
            gpu.draw_line_round(cx - 1.2 * u, cy + 3.2 * u, cx + 4.6 * u, cy - 3.2 * u, color, sw);
        }
        VectorIcon::Battery { percent, charging } => {
            let body = Rect::new(cx - 7.4 * u, cy - 4.0 * u, 13.0 * u, 8.0 * u);
            gpu.stroke_rounded_rect_round(body, 2.0 * u, color.with_alpha(color.a * 0.78), sw * 0.85);
            // Terminal nub
            gpu.fill_rounded_rect(
                Rect::new(body.right() + 1.0 * u, cy - 1.6 * u, 1.4 * u, 3.2 * u),
                0.7 * u,
                color.with_alpha(color.a * 0.65),
            );
            let frac = (percent as f32 / 100.0).clamp(0.06, 1.0);
            let fill_color = if charging {
                Color::OK
            } else if percent <= 20 {
                Color::DANGER
            } else {
                color
            };
            let inner = body.inset(1.8 * u);
            gpu.fill_rounded_rect(
                Rect::new(inner.x, inner.y, inner.w * frac, inner.h),
                0.9 * u,
                fill_color,
            );
        }
        VectorIcon::WeatherSun => {
            gpu.stroke_circle(cx, cy, 3.3 * u, color, sw);
            for i in 0..8 {
                let ang = (i as f32) * std::f32::consts::FRAC_PI_4;
                let (sn, cs) = ang.sin_cos();
                gpu.draw_line_round(
                    cx + cs * 5.2 * u,
                    cy + sn * 5.2 * u,
                    cx + cs * 6.8 * u,
                    cy + sn * 6.8 * u,
                    color,
                    sw * 0.9,
                );
            }
        }
        VectorIcon::WeatherCloud => {
            gpu.fill_rounded_rect(
                Rect::new(cx - 6.2 * u, cy - 0.8 * u, 12.4 * u, 5.2 * u),
                2.6 * u,
                color,
            );
            gpu.fill_circle(cx - 2.0 * u, cy - 1.4 * u, 3.4 * u, color);
            gpu.fill_circle(cx + 2.0 * u, cy - 0.2 * u, 2.7 * u, color);
        }
        VectorIcon::WeatherRain => {
            gpu.fill_rounded_rect(
                Rect::new(cx - 6.0 * u, cy - 2.4 * u, 12.0 * u, 4.6 * u),
                2.3 * u,
                color,
            );
            gpu.fill_circle(cx - 2.0 * u, cy - 3.0 * u, 3.1 * u, color);
            gpu.fill_circle(cx + 2.0 * u, cy - 1.8 * u, 2.5 * u, color);
            for dx in [-3.2_f32, 0.2, 3.4] {
                gpu.draw_line_round(
                    cx + dx * u,
                    cy + 3.6 * u,
                    cx + (dx - 0.8) * u,
                    cy + 6.2 * u,
                    color.with_alpha(color.a * 0.78),
                    sw * 0.85,
                );
            }
        }
        VectorIcon::Clock => {
            gpu.stroke_circle(cx, cy, 6.2 * u, color, sw);
            gpu.draw_line_round(cx, cy, cx, cy - 3.4 * u, color, sw);
            gpu.draw_line_round(cx, cy, cx + 2.6 * u, cy + 1.4 * u, color, sw);
        }
        VectorIcon::Music => {
            gpu.draw_line_round(cx - 2.6 * u, cy + 4.4 * u, cx - 2.6 * u, cy - 4.4 * u, color, sw);
            gpu.draw_line_round(cx + 4.6 * u, cy + 3.2 * u, cx + 4.6 * u, cy - 5.6 * u, color, sw);
            gpu.draw_line_round(cx - 2.6 * u, cy - 4.4 * u, cx + 4.6 * u, cy - 5.6 * u, color, sw);
            gpu.fill_circle(cx - 4.2 * u, cy + 4.6 * u, 2.0 * u, color);
            gpu.fill_circle(cx + 3.0 * u, cy + 3.4 * u, 2.0 * u, color);
        }
        VectorIcon::Timer => {
            gpu.stroke_circle(cx, cy + 1.0 * u, 5.4 * u, color, sw);
            gpu.draw_line_round(cx - 2.4 * u, cy - 6.4 * u, cx + 2.4 * u, cy - 6.4 * u, color, sw);
            gpu.draw_line_round(cx, cy + 1.0 * u, cx, cy - 2.0 * u, color, sw);
            gpu.draw_line_round(cx, cy + 1.0 * u, cx + 2.2 * u, cy + 2.4 * u, color, sw);
        }
        VectorIcon::Bell | VectorIcon::BellOff => {
            gpu.stroke_rounded_rect_round(
                Rect::new(cx - 4.8 * u, cy - 4.6 * u, 9.6 * u, 8.2 * u),
                3.8 * u,
                color,
                sw,
            );
            gpu.draw_line_round(cx - 6.2 * u, cy + 3.8 * u, cx + 6.2 * u, cy + 3.8 * u, color, sw);
            gpu.draw_line_round(cx - 1.4 * u, cy + 6.0 * u, cx + 1.4 * u, cy + 6.0 * u, color, sw);
            if matches!(icon, VectorIcon::BellOff) {
                gpu.draw_line_round(
                    cx - 6.2 * u,
                    cy - 6.0 * u,
                    cx + 6.2 * u,
                    cy + 6.0 * u,
                    color,
                    sw,
                );
            }
        }
        VectorIcon::Sparkles => {
            gpu.draw_line_round(cx, cy - 6.2 * u, cx, cy + 6.2 * u, color, sw);
            gpu.draw_line_round(cx - 6.2 * u, cy, cx + 6.2 * u, cy, color, sw);
            gpu.draw_line_round(cx - 3.0 * u, cy - 3.0 * u, cx + 3.0 * u, cy + 3.0 * u, color, sw * 0.75);
            gpu.draw_line_round(cx + 3.0 * u, cy - 3.0 * u, cx - 3.0 * u, cy + 3.0 * u, color, sw * 0.75);
        }
        VectorIcon::Folder => {
            gpu.stroke_rounded_rect_round(
                Rect::new(cx - 6.6 * u, cy - 3.8 * u, 13.2 * u, 9.4 * u),
                1.6 * u,
                color,
                sw,
            );
            gpu.draw_line_round(cx - 6.2 * u, cy - 5.6 * u, cx - 1.2 * u, cy - 5.6 * u, color, sw);
            gpu.draw_line_round(cx - 1.2 * u, cy - 5.6 * u, cx + 0.6 * u, cy - 3.8 * u, color, sw);
        }
        VectorIcon::Cpu => {
            gpu.stroke_rounded_rect_round(
                Rect::new(cx - 4.4 * u, cy - 4.4 * u, 8.8 * u, 8.8 * u),
                1.4 * u,
                color,
                sw,
            );
            for off in [-2.2_f32, 2.2] {
                gpu.draw_line_round(cx + off * u, cy - 4.4 * u, cx + off * u, cy - 6.8 * u, color, sw * 0.85);
                gpu.draw_line_round(cx + off * u, cy + 4.4 * u, cx + off * u, cy + 6.8 * u, color, sw * 0.85);
                gpu.draw_line_round(cx - 4.4 * u, cy + off * u, cx - 6.8 * u, cy + off * u, color, sw * 0.85);
                gpu.draw_line_round(cx + 4.4 * u, cy + off * u, cx + 6.8 * u, cy + off * u, color, sw * 0.85);
            }
        }
        VectorIcon::Settings => {
            gpu.stroke_circle(cx, cy, 2.6 * u, color, sw);
            for i in 0..6 {
                let ang = (i as f32) * std::f32::consts::FRAC_PI_3;
                let (sn, cs) = ang.sin_cos();
                gpu.draw_line_round(
                    cx + cs * 4.4 * u,
                    cy + sn * 4.4 * u,
                    cx + cs * 6.4 * u,
                    cy + sn * 6.4 * u,
                    color,
                    sw * 1.15,
                );
            }
            gpu.stroke_circle(cx, cy, 4.7 * u, color.with_alpha(color.a * 0.55), sw * 0.75);
        }
        VectorIcon::Phone => {
            gpu.stroke_rounded_rect_round(
                Rect::new(cx - 4.2 * u, cy - 6.6 * u, 8.4 * u, 13.2 * u),
                1.8 * u,
                color,
                sw,
            );
            gpu.draw_line_round(cx - 1.4 * u, cy + 4.4 * u, cx + 1.4 * u, cy + 4.4 * u, color, sw);
        }
        VectorIcon::Mic | VectorIcon::MicOff => {
            gpu.stroke_rounded_rect_round(
                Rect::new(cx - 2.4 * u, cy - 6.4 * u, 4.8 * u, 7.8 * u),
                2.4 * u,
                color,
                sw,
            );
            gpu.draw_line_round(cx - 4.8 * u, cy - 0.6 * u, cx - 4.8 * u, cy + 1.6 * u, color, sw);
            gpu.draw_line_round(cx + 4.8 * u, cy - 0.6 * u, cx + 4.8 * u, cy + 1.6 * u, color, sw);
            gpu.draw_line_round(cx - 4.8 * u, cy + 1.6 * u, cx + 4.8 * u, cy + 1.6 * u, color, sw);
            gpu.draw_line_round(cx, cy + 1.6 * u, cx, cy + 5.8 * u, color, sw);
            gpu.draw_line_round(cx - 2.6 * u, cy + 5.8 * u, cx + 2.6 * u, cy + 5.8 * u, color, sw);
            if matches!(icon, VectorIcon::MicOff) {
                gpu.draw_line_round(cx - 6.0 * u, cy - 5.6 * u, cx + 6.0 * u, cy + 5.6 * u, color, sw);
            }
        }
        VectorIcon::Headphones | VectorIcon::HeadphoneOff => {
            gpu.draw_line_round(cx - 5.4 * u, cy + 0.6 * u, cx - 5.4 * u, cy - 2.4 * u, color, sw);
            gpu.draw_line_round(cx + 5.4 * u, cy + 0.6 * u, cx + 5.4 * u, cy - 2.4 * u, color, sw);
            gpu.draw_line_round(cx - 5.4 * u, cy - 2.4 * u, cx, cy - 5.8 * u, color, sw);
            gpu.draw_line_round(cx, cy - 5.8 * u, cx + 5.4 * u, cy - 2.4 * u, color, sw);
            gpu.fill_rounded_rect(Rect::new(cx - 6.6 * u, cy + 0.4 * u, 2.8 * u, 5.2 * u), 1.2 * u, color);
            gpu.fill_rounded_rect(Rect::new(cx + 3.8 * u, cy + 0.4 * u, 2.8 * u, 5.2 * u), 1.2 * u, color);
            if matches!(icon, VectorIcon::HeadphoneOff) {
                gpu.draw_line_round(cx - 6.2 * u, cy - 5.8 * u, cx + 6.2 * u, cy + 5.8 * u, color, sw);
            }
        }
        VectorIcon::Bluetooth => {
            gpu.draw_line_round(cx, cy - 6.2 * u, cx, cy + 6.2 * u, color, sw);
            gpu.draw_line_round(cx, cy - 6.2 * u, cx + 3.8 * u, cy - 2.8 * u, color, sw);
            gpu.draw_line_round(cx + 3.8 * u, cy - 2.8 * u, cx - 3.6 * u, cy + 2.8 * u, color, sw);
            gpu.draw_line_round(cx - 3.6 * u, cy - 2.8 * u, cx + 3.8 * u, cy + 2.8 * u, color, sw);
            gpu.draw_line_round(cx + 3.8 * u, cy + 2.8 * u, cx, cy + 6.2 * u, color, sw);
        }
        VectorIcon::Gamepad => {
            gpu.stroke_rounded_rect_round(
                Rect::new(cx - 6.8 * u, cy - 3.6 * u, 13.6 * u, 7.6 * u),
                3.2 * u,
                color,
                sw,
            );
            gpu.draw_line_round(cx - 3.8 * u, cy + 0.2 * u, cx - 1.4 * u, cy + 0.2 * u, color, sw * 0.9);
            gpu.draw_line_round(cx - 2.6 * u, cy - 1.0 * u, cx - 2.6 * u, cy + 1.4 * u, color, sw * 0.9);
            gpu.fill_circle(cx + 2.6 * u, cy - 0.6 * u, 1.0 * u, color);
            gpu.fill_circle(cx + 4.2 * u, cy + 1.0 * u, 1.0 * u, color);
        }
        VectorIcon::Calendar => {
            gpu.stroke_rounded_rect_round(
                Rect::new(cx - 6.0 * u, cy - 4.2 * u, 12.0 * u, 10.2 * u),
                1.8 * u,
                color,
                sw,
            );
            gpu.draw_line_round(cx - 6.0 * u, cy - 0.8 * u, cx + 6.0 * u, cy - 0.8 * u, color, sw * 0.85);
            gpu.draw_line_round(cx - 3.0 * u, cy - 6.2 * u, cx - 3.0 * u, cy - 3.6 * u, color, sw);
            gpu.draw_line_round(cx + 3.0 * u, cy - 6.2 * u, cx + 3.0 * u, cy - 3.6 * u, color, sw);
        }
        VectorIcon::Plus => {
            gpu.draw_line_round(cx - 5.0 * u, cy, cx + 5.0 * u, cy, color, sw);
            gpu.draw_line_round(cx, cy - 5.0 * u, cx, cy + 5.0 * u, color, sw);
        }
        VectorIcon::Minus => {
            gpu.draw_line_round(cx - 5.0 * u, cy, cx + 5.0 * u, cy, color, sw);
        }
        VectorIcon::Trash => {
            gpu.draw_line_round(cx - 5.4 * u, cy - 3.8 * u, cx + 5.4 * u, cy - 3.8 * u, color, sw);
            gpu.draw_line_round(cx - 2.0 * u, cy - 5.8 * u, cx + 2.0 * u, cy - 5.8 * u, color, sw);
            gpu.stroke_rounded_rect_round(
                Rect::new(cx - 4.2 * u, cy - 3.6 * u, 8.4 * u, 9.8 * u),
                1.2 * u,
                color,
                sw,
            );
        }
        VectorIcon::Shield => {
            gpu.draw_line_round(cx, cy - 6.2 * u, cx + 5.2 * u, cy - 3.8 * u, color, sw);
            gpu.draw_line_round(cx + 5.2 * u, cy - 3.8 * u, cx + 4.4 * u, cy + 1.8 * u, color, sw);
            gpu.draw_line_round(cx + 4.4 * u, cy + 1.8 * u, cx, cy + 6.2 * u, color, sw);
            gpu.draw_line_round(cx, cy + 6.2 * u, cx - 4.4 * u, cy + 1.8 * u, color, sw);
            gpu.draw_line_round(cx - 4.4 * u, cy + 1.8 * u, cx - 5.2 * u, cy - 3.8 * u, color, sw);
            gpu.draw_line_round(cx - 5.2 * u, cy - 3.8 * u, cx, cy - 6.2 * u, color, sw);
        }
        VectorIcon::ExternalLink => {
            gpu.stroke_rounded_rect_round(
                Rect::new(cx - 5.6 * u, cy - 2.4 * u, 8.4 * u, 8.4 * u),
                1.4 * u,
                color,
                sw,
            );
            gpu.draw_line_round(cx - 0.6 * u, cy + 0.6 * u, cx + 5.8 * u, cy - 5.8 * u, color, sw);
            gpu.draw_line_round(cx + 1.6 * u, cy - 5.8 * u, cx + 5.8 * u, cy - 5.8 * u, color, sw);
            gpu.draw_line_round(cx + 5.8 * u, cy - 5.8 * u, cx + 5.8 * u, cy - 1.6 * u, color, sw);
        }
        VectorIcon::Copy => {
            gpu.stroke_rounded_rect_round(
                Rect::new(cx - 2.0 * u, cy - 2.0 * u, 7.6 * u, 7.6 * u),
                1.2 * u,
                color,
                sw,
            );
            gpu.draw_line_round(cx - 5.2 * u, cy + 2.4 * u, cx - 5.2 * u, cy - 5.2 * u, color, sw);
            gpu.draw_line_round(cx - 5.2 * u, cy - 5.2 * u, cx + 2.4 * u, cy - 5.2 * u, color, sw);
        }
        VectorIcon::Pin => {
            gpu.draw_line_round(cx - 3.0 * u, cy - 5.2 * u, cx + 3.0 * u, cy - 5.2 * u, color, sw);
            gpu.draw_line_round(cx - 2.0 * u, cy - 5.2 * u, cx - 3.4 * u, cy + 0.8 * u, color, sw);
            gpu.draw_line_round(cx + 2.0 * u, cy - 5.2 * u, cx + 3.4 * u, cy + 0.8 * u, color, sw);
            gpu.draw_line_round(cx - 4.4 * u, cy + 0.8 * u, cx + 4.4 * u, cy + 0.8 * u, color, sw);
            gpu.draw_line_round(cx, cy + 0.8 * u, cx, cy + 6.0 * u, color, sw);
        }
        VectorIcon::Refresh | VectorIcon::RotateCcw => {
            gpu.stroke_circle(cx, cy, 4.8 * u, color, sw);
            let dir = if matches!(icon, VectorIcon::Refresh) { 1.0 } else { -1.0 };
            gpu.draw_line_round(cx + dir * 2.2 * u, cy - 5.4 * u, cx + dir * 5.2 * u, cy - 3.2 * u, color, sw);
            gpu.draw_line_round(cx + dir * 5.2 * u, cy - 3.2 * u, cx + dir * 2.8 * u, cy - 1.4 * u, color, sw);
        }
        VectorIcon::Send => {
            gpu.draw_line_round(cx - 5.8 * u, cy + 5.2 * u, cx + 5.8 * u, cy - 5.2 * u, color, sw);
            gpu.draw_line_round(cx + 5.8 * u, cy - 5.2 * u, cx + 1.8 * u, cy + 5.8 * u, color, sw);
            gpu.draw_line_round(cx + 5.8 * u, cy - 5.2 * u, cx - 5.8 * u, cy - 1.2 * u, color, sw);
        }
        VectorIcon::Flag => {
            gpu.draw_line_round(cx - 4.2 * u, cy - 6.0 * u, cx - 4.2 * u, cy + 6.2 * u, color, sw);
            gpu.stroke_rounded_rect_round(
                Rect::new(cx - 4.2 * u, cy - 5.4 * u, 9.0 * u, 5.6 * u),
                1.0 * u,
                color,
                sw,
            );
        }
        VectorIcon::PhoneCall => {
            gpu.draw_line_round(cx - 4.8 * u, cy - 4.2 * u, cx + 4.2 * u, cy + 4.8 * u, color, sw * 1.3);
            gpu.fill_circle(cx - 4.4 * u, cy - 3.8 * u, 1.9 * u, color);
            gpu.fill_circle(cx + 3.8 * u, cy + 4.4 * u, 1.9 * u, color);
        }
        VectorIcon::PhoneOff => {
            gpu.draw_line_round(cx - 5.6 * u, cy + 1.2 * u, cx + 5.6 * u, cy + 1.2 * u, color, sw * 1.3);
            gpu.fill_circle(cx - 5.2 * u, cy + 2.2 * u, 1.7 * u, color);
            gpu.fill_circle(cx + 5.2 * u, cy + 2.2 * u, 1.7 * u, color);
        }
        VectorIcon::Video => {
            gpu.stroke_rounded_rect_round(
                Rect::new(cx - 6.4 * u, cy - 3.8 * u, 9.0 * u, 7.6 * u),
                1.4 * u,
                color,
                sw,
            );
            gpu.fill_triangle(
                (cx + 2.8 * u, cy - 1.2 * u),
                (cx + 6.8 * u, cy - 3.4 * u),
                (cx + 6.8 * u, cy + 3.4 * u),
                color,
            );
        }
        VectorIcon::Terminal => {
            gpu.stroke_rounded_rect_round(
                Rect::new(cx - 6.6 * u, cy - 5.0 * u, 13.2 * u, 10.0 * u),
                1.8 * u,
                color,
                sw,
            );
            gpu.draw_line_round(cx - 3.6 * u, cy - 1.8 * u, cx - 1.2 * u, cy + 0.2 * u, color, sw);
            gpu.draw_line_round(cx - 1.2 * u, cy + 0.2 * u, cx - 3.6 * u, cy + 2.2 * u, color, sw);
            gpu.draw_line_round(cx + 0.6 * u, cy + 2.2 * u, cx + 3.6 * u, cy + 2.2 * u, color, sw);
        }
        VectorIcon::Camera => {
            gpu.stroke_rounded_rect_round(
                Rect::new(cx - 6.6 * u, cy - 3.6 * u, 13.2 * u, 8.8 * u),
                1.8 * u,
                color,
                sw,
            );
            gpu.draw_line_round(cx - 2.6 * u, cy - 3.6 * u, cx - 1.8 * u, cy - 5.6 * u, color, sw);
            gpu.draw_line_round(cx - 1.8 * u, cy - 5.6 * u, cx + 1.8 * u, cy - 5.6 * u, color, sw);
            gpu.draw_line_round(cx + 1.8 * u, cy - 5.6 * u, cx + 2.6 * u, cy - 3.6 * u, color, sw);
            gpu.stroke_circle(cx, cy + 0.8 * u, 2.5 * u, color, sw);
        }
        VectorIcon::Lock => {
            gpu.stroke_rounded_rect_round(
                Rect::new(cx - 4.8 * u, cy - 0.8 * u, 9.6 * u, 6.8 * u),
                1.6 * u,
                color,
                sw,
            );
            gpu.draw_line_round(cx - 2.8 * u, cy - 0.8 * u, cx - 2.8 * u, cy - 3.6 * u, color, sw);
            gpu.draw_line_round(cx + 2.8 * u, cy - 0.8 * u, cx + 2.8 * u, cy - 3.6 * u, color, sw);
            gpu.draw_line_round(cx - 2.8 * u, cy - 3.6 * u, cx - 1.2 * u, cy - 5.6 * u, color, sw);
            gpu.draw_line_round(cx - 1.2 * u, cy - 5.6 * u, cx + 1.2 * u, cy - 5.6 * u, color, sw);
            gpu.draw_line_round(cx + 1.2 * u, cy - 5.6 * u, cx + 2.8 * u, cy - 3.6 * u, color, sw);
            gpu.fill_circle(cx, cy + 2.6 * u, 1.1 * u, color);
        }
        VectorIcon::Moon => {
            let pts = [
                (cx + 1.4 * u, cy - 5.6 * u),
                (cx - 3.0 * u, cy - 4.0 * u),
                (cx - 4.8 * u, cy + 0.2 * u),
                (cx - 2.6 * u, cy + 4.4 * u),
                (cx + 1.8 * u, cy + 5.6 * u),
                (cx + 5.4 * u, cy + 3.2 * u),
            ];
            for w in pts.windows(2) {
                gpu.draw_line_round(w[0].0, w[0].1, w[1].0, w[1].1, color, sw);
            }
            let inner = [
                (cx + 1.4 * u, cy - 5.6 * u),
                (cx + 0.0 * u, cy - 1.6 * u),
                (cx + 1.8 * u, cy + 2.0 * u),
                (cx + 5.4 * u, cy + 3.2 * u),
            ];
            for w in inner.windows(2) {
                gpu.draw_line_round(w[0].0, w[0].1, w[1].0, w[1].1, color, sw);
            }
        }
        VectorIcon::Power => {
            let r = 5.2 * u;
            let ocy = cy + 0.6 * u;
            let segs = 10;
            let start = -std::f32::consts::FRAC_PI_2 + 0.62;
            let end = start + std::f32::consts::TAU - 1.24;
            for i in 0..segs {
                let t0 = start + (end - start) * (i as f32 / segs as f32);
                let t1 = start + (end - start) * ((i + 1) as f32 / segs as f32);
                let (s0, c0) = t0.sin_cos();
                let (s1, c1) = t1.sin_cos();
                gpu.draw_line_round(cx + c0 * r, ocy + s0 * r, cx + c1 * r, ocy + s1 * r, color, sw);
            }
            gpu.draw_line_round(cx, cy - 6.0 * u, cx, cy - 0.6 * u, color, sw);
        }
    }
}
