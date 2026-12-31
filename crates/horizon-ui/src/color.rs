#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Color {
    pub const TRANSPARENT: Self = Self::rgba(0.0, 0.0, 0.0, 0.0);
    pub const WHITE: Self = Self::rgba(1.0, 1.0, 1.0, 1.0);

    // Apple HIG + MUJI neutral graphite palette ("Silencio Nativo")
    pub const GLASS_BASE: Self = Self::rgb_u8(22, 23, 26); // #16171A
    pub const GLASS_ELEVATED: Self = Self::rgb_u8(30, 31, 36); // #1E1F24
    pub const OBSIDIAN: Self = Self::GLASS_BASE;
    pub const HAIRLINE: Self = Self::rgba(1.0, 1.0, 1.0, 0.085);
    pub const GLASS_RIM: Self = Self::rgba(1.0, 1.0, 1.0, 0.11);
    pub const GLASS_SPECULAR: Self = Self::rgba(1.0, 1.0, 1.0, 0.22);

    pub const TEXT_PRIMARY: Self = Self::rgba_u8(245, 245, 247, 245); // #F5F5F7
    pub const TEXT_SECONDARY: Self = Self::rgba_u8(154, 154, 160, 224); // #9A9AA0
    pub const TEXT_MUTED: Self = Self::rgba_u8(104, 104, 112, 195); // #686870

    // Quiet semantic colors (no neon)
    pub const OK: Self = Self::rgb_u8(108, 203, 95);
    pub const WARN: Self = Self::rgb_u8(232, 179, 86);
    pub const DANGER: Self = Self::rgb_u8(229, 98, 98);

    // Backwards-compatible aliases
    pub const EMERALD: Self = Self::OK;
    pub const AMBER: Self = Self::WARN;
    pub const ROSE: Self = Self::DANGER;

    pub const fn rgba(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    pub const fn rgb_u8(r: u8, g: u8, b: u8) -> Self {
        Self {
            r: r as f32 / 255.0,
            g: g as f32 / 255.0,
            b: b as f32 / 255.0,
            a: 1.0,
        }
    }

    pub const fn rgba_u8(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self {
            r: r as f32 / 255.0,
            g: g as f32 / 255.0,
            b: b as f32 / 255.0,
            a: a as f32 / 255.0,
        }
    }

    pub fn from_rgb_f32(rgb: [f32; 3], a: f32) -> Self {
        Self {
            r: rgb[0].clamp(0.0, 1.0),
            g: rgb[1].clamp(0.0, 1.0),
            b: rgb[2].clamp(0.0, 1.0),
            a: a.clamp(0.0, 1.0),
        }
    }

    pub fn with_alpha(self, a: f32) -> Self {
        Self {
            a: a.clamp(0.0, 1.0),
            ..self
        }
    }

    pub fn lerp(self, other: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        Self {
            r: self.r + (other.r - self.r) * t,
            g: self.g + (other.g - self.g) * t,
            b: self.b + (other.b - self.b) * t,
            a: self.a + (other.a - self.a) * t,
        }
    }

    pub fn from_hex(hex: &str) -> Option<Self> {
        let s = hex.trim().strip_prefix('#').unwrap_or(hex.trim());
        match s.len() {
            6 => {
                let r = u8::from_str_radix(&s[0..2], 16).ok()?;
                let g = u8::from_str_radix(&s[2..4], 16).ok()?;
                let b = u8::from_str_radix(&s[4..6], 16).ok()?;
                Some(Self::rgb_u8(r, g, b))
            }
            8 => {
                let r = u8::from_str_radix(&s[0..2], 16).ok()?;
                let g = u8::from_str_radix(&s[2..4], 16).ok()?;
                let b = u8::from_str_radix(&s[4..6], 16).ok()?;
                let a = u8::from_str_radix(&s[6..8], 16).ok()?;
                Some(Self::rgba_u8(r, g, b, a))
            }
            _ => None,
        }
    }
}

/// Computes a mathematically concentric inner border radius (`outer - padding`, min 4.0).
pub const fn nested_radius(outer: f32, padding: f32) -> f32 {
    let r = outer - padding;
    if r < 4.0 { 4.0 } else { r }
}

/// Adaptive Apple HIG + Windows 11 Fluent 2 glass palette supporting smooth Dark <-> Light crossfades.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ThemePalette {
    pub light_t: f32,
    pub glass_base: Color,
    pub glass_elevated: Color,
    pub glass_rim: Color,
    pub glass_outer_rim: Color,
    pub glass_specular: Color,
    pub hairline: Color,
    pub surface_subtle: Color,
    pub surface_hover: Color,
    pub surface_active: Color,
    pub surface_pill: Color,
    pub text_primary: Color,
    pub text_secondary: Color,
    pub text_muted: Color,
    pub on_accent: Color,
    pub on_primary_btn: Color,
    pub shadow_alpha: f32,
    pub grain_opacity: f32,
}

impl ThemePalette {
    pub const fn dark() -> Self {
        Self {
            light_t: 0.0,
            glass_base: Color::rgb_u8(22, 23, 26),
            glass_elevated: Color::rgb_u8(31, 32, 38),
            glass_rim: Color::rgba(1.0, 1.0, 1.0, 0.14),
            glass_outer_rim: Color::rgba(0.0, 0.0, 0.0, 0.28),
            glass_specular: Color::rgba(1.0, 1.0, 1.0, 0.28),
            hairline: Color::rgba(1.0, 1.0, 1.0, 0.085),
            surface_subtle: Color::rgba(1.0, 1.0, 1.0, 0.055),
            surface_hover: Color::rgba(1.0, 1.0, 1.0, 0.10),
            surface_active: Color::rgba(1.0, 1.0, 1.0, 0.16),
            surface_pill: Color::rgba(1.0, 1.0, 1.0, 0.16),
            text_primary: Color::rgba(245.0 / 255.0, 245.0 / 255.0, 247.0 / 255.0, 0.96),
            text_secondary: Color::rgba(162.0 / 255.0, 163.0 / 255.0, 170.0 / 255.0, 0.90),
            text_muted: Color::rgba(110.0 / 255.0, 112.0 / 255.0, 122.0 / 255.0, 0.84),
            on_accent: Color::WHITE,
            on_primary_btn: Color::rgb_u8(22, 23, 26),
            shadow_alpha: 0.42,
            grain_opacity: 0.24,
        }
    }

    pub const fn light() -> Self {
        Self {
            light_t: 1.0,
            glass_base: Color::rgb_u8(244, 245, 248),
            glass_elevated: Color::rgb_u8(255, 255, 255),
            glass_rim: Color::rgba(1.0, 1.0, 1.0, 0.75),
            glass_outer_rim: Color::rgba(0.06, 0.07, 0.10, 0.11),
            glass_specular: Color::rgba(1.0, 1.0, 1.0, 0.92),
            hairline: Color::rgba(0.08, 0.09, 0.12, 0.10),
            surface_subtle: Color::rgba(0.08, 0.09, 0.12, 0.045),
            surface_hover: Color::rgba(0.08, 0.09, 0.12, 0.08),
            surface_active: Color::rgba(0.08, 0.09, 0.12, 0.13),
            surface_pill: Color::rgba(1.0, 1.0, 1.0, 0.90),
            text_primary: Color::rgba(22.0 / 255.0, 23.0 / 255.0, 26.0 / 255.0, 0.96),
            text_secondary: Color::rgba(70.0 / 255.0, 72.0 / 255.0, 82.0 / 255.0, 0.90),
            text_muted: Color::rgba(108.0 / 255.0, 111.0 / 255.0, 122.0 / 255.0, 0.82),
            on_accent: Color::WHITE,
            on_primary_btn: Color::WHITE,
            shadow_alpha: 0.22,
            grain_opacity: 0.14,
        }
    }

    pub fn lerp_dark_light(t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        if t <= 0.001 {
            return Self::dark();
        }
        if t >= 0.999 {
            return Self::light();
        }
        let d = Self::dark();
        let l = Self::light();
        Self {
            light_t: t,
            glass_base: d.glass_base.lerp(l.glass_base, t),
            glass_elevated: d.glass_elevated.lerp(l.glass_elevated, t),
            glass_rim: d.glass_rim.lerp(l.glass_rim, t),
            glass_outer_rim: d.glass_outer_rim.lerp(l.glass_outer_rim, t),
            glass_specular: d.glass_specular.lerp(l.glass_specular, t),
            hairline: d.hairline.lerp(l.hairline, t),
            surface_subtle: d.surface_subtle.lerp(l.surface_subtle, t),
            surface_hover: d.surface_hover.lerp(l.surface_hover, t),
            surface_active: d.surface_active.lerp(l.surface_active, t),
            surface_pill: d.surface_pill.lerp(l.surface_pill, t),
            text_primary: d.text_primary.lerp(l.text_primary, t),
            text_secondary: d.text_secondary.lerp(l.text_secondary, t),
            text_muted: d.text_muted.lerp(l.text_muted, t),
            on_accent: d.on_accent.lerp(l.on_accent, t),
            on_primary_btn: d.on_primary_btn.lerp(l.on_primary_btn, t),
            shadow_alpha: d.shadow_alpha + (l.shadow_alpha - d.shadow_alpha) * t,
            grain_opacity: d.grain_opacity + (l.grain_opacity - d.grain_opacity) * t,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_parsing_and_lerp() {
        let c = Color::from_hex("#0078D4").unwrap();
        assert!((c.r - 0.0).abs() < 0.01);
        assert!((c.g - 120.0 / 255.0).abs() < 0.01);
        assert!((c.b - 212.0 / 255.0).abs() < 0.01);
        assert!(Color::from_hex("bad").is_none());

        let mid = Color::rgba(0.0, 0.0, 0.0, 0.0).lerp(Color::WHITE, 0.5);
        assert!((mid.r - 0.5).abs() < 1e-5);
        assert!((mid.a - 0.5).abs() < 1e-5);
    }

    #[test]
    fn nested_radius_is_concentric_with_floor() {
        assert!((nested_radius(20.0, 6.0) - 14.0).abs() < 1e-5);
        assert!((nested_radius(22.0, 10.0) - 12.0).abs() < 1e-5);
        assert!((nested_radius(8.0, 10.0) - 4.0).abs() < 1e-5);
    }

    #[test]
    fn theme_palette_dark_light_and_midpoint() {
        let dark = ThemePalette::dark();
        let light = ThemePalette::light();
        let mid = ThemePalette::lerp_dark_light(0.5);
        assert!((dark.light_t - 0.0).abs() < 1e-5);
        assert!((light.light_t - 1.0).abs() < 1e-5);
        assert!((mid.light_t - 0.5).abs() < 1e-5);
        assert!(mid.shadow_alpha < dark.shadow_alpha && mid.shadow_alpha > light.shadow_alpha);
        assert!(mid.glass_base.r > dark.glass_base.r && mid.glass_base.r < light.glass_base.r);
    }
}
