use std::time::Instant;

use egui::Color32;
use lp_core::config::ThemeProfile;
use lp_core::motion::{AnimationMode, duration_ms, easing};
use lp_core::theme::{glass_surface_color, parse_color};

/// Base XAML palette compiled from `Themes/Light.xaml` and `Themes/Dark.xaml`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    pub window_bg: Color32,
    pub panel_bg: Color32,
    pub sub_panel_bg: Color32,
    pub border: Color32,
    pub divider: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_hint: Color32,
    pub tab_active_bg: Color32,
    pub tab_active_text: Color32,
    pub accent: Color32,
    pub accent_light: Color32,
    pub accent_deep: Color32,
    pub folder: Color32,
    pub hover: Color32,
    pub search_bg: Color32,
    pub drag_highlight: Color32,
    pub folder_surface: Color32,
    pub folder_backdrop: Color32,
}

pub const LIGHT_XAML_PALETTE: Palette = Palette {
    window_bg: Color32::from_rgb(0xF7, 0xF6, 0xF3),
    panel_bg: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    sub_panel_bg: Color32::from_rgb(0xFA, 0xFA, 0xF8),
    border: Color32::from_rgb(0xE8, 0xE7, 0xE3),
    divider: Color32::from_rgb(0xEF, 0xEE, 0xEA),
    text_primary: Color32::from_rgb(0x1F, 0x23, 0x28),
    text_secondary: Color32::from_rgb(0x6B, 0x72, 0x80),
    text_hint: Color32::from_rgb(0x9C, 0xA3, 0xAF),
    tab_active_bg: Color32::from_rgb(0x1F, 0x23, 0x28),
    tab_active_text: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    accent: Color32::from_rgb(0xA3, 0xD5, 0xE8),
    accent_light: Color32::from_rgb(0xDC, 0xEF, 0xF7),
    accent_deep: Color32::from_rgb(0x2E, 0x6D, 0x99),
    folder: Color32::from_rgb(0xA3, 0xD5, 0xE8),
    hover: Color32::from_rgb(0xF1, 0xF0, 0xED),
    search_bg: Color32::from_rgb(0xF5, 0xF4, 0xF1),
    drag_highlight: Color32::from_rgb(0x2E, 0x6D, 0x99),
    folder_surface: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    folder_backdrop: Color32::from_rgba_premultiplied(0, 0, 0, 0x50),
};

pub const DARK_XAML_PALETTE: Palette = Palette {
    window_bg: Color32::from_rgb(0x1A, 0x1B, 0x1E),
    panel_bg: Color32::from_rgb(0x23, 0x24, 0x29),
    sub_panel_bg: Color32::from_rgb(0x1E, 0x1F, 0x23),
    border: Color32::from_rgb(0x33, 0x34, 0x3A),
    divider: Color32::from_rgb(0x2C, 0x2D, 0x33),
    text_primary: Color32::from_rgb(0xF2, 0xF3, 0xF5),
    text_secondary: Color32::from_rgb(0xB0, 0xB3, 0xBC),
    text_hint: Color32::from_rgb(0x7A, 0x7D, 0x87),
    tab_active_bg: Color32::from_rgb(0xF2, 0xF3, 0xF5),
    tab_active_text: Color32::from_rgb(0x1A, 0x1B, 0x1E),
    accent: Color32::from_rgb(0x4E, 0x93, 0xC9),
    accent_light: Color32::from_rgb(0x2C, 0x46, 0x5C),
    accent_deep: Color32::from_rgb(0x7F, 0xBF, 0xEA),
    folder: Color32::from_rgb(0x4E, 0x93, 0xC9),
    hover: Color32::from_rgb(0x2C, 0x2D, 0x33),
    search_bg: Color32::from_rgb(0x2A, 0x2B, 0x30),
    drag_highlight: Color32::from_rgb(0x7F, 0xBF, 0xEA),
    folder_surface: Color32::from_rgb(0x23, 0x24, 0x29),
    folder_backdrop: Color32::from_rgba_premultiplied(0, 0, 0, 0x50),
};

/// Resolved runtime UI colors derived from base XAML palette + `ThemeProfile`, matching C# `ThemeService.Apply`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolvedStyle {
    pub is_dark: bool,
    pub is_frosted: bool,
    pub blur_per_mille: u16,
    pub window_surface: Color32,
    pub panel_bg: Color32,
    pub sub_panel_bg: Color32,
    pub search_bg: Color32,
    pub border: Color32,
    pub divider: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_hint: Color32,
    pub accent: Color32,
    pub accent_light: Color32,
    pub accent_deep: Color32,
    pub tab_active_bg: Color32,
    pub tab_active_text: Color32,
    pub hover: Color32,
    pub popup_surface: Color32,
    pub popup_text: Color32,
    pub popup_border: Color32,
    pub popup_hover: Color32,
    pub folder_surface: Color32,
    pub folder_backdrop: Color32,
    pub badge_bg: Color32,
    pub drag_highlight: Color32,
}

impl ResolvedStyle {
    pub fn from_profile(profile: &ThemeProfile) -> Self {
        let is_dark = profile.base_theme == "Dark";
        let is_frosted = profile.material == "Frosted";
        let base = if is_dark {
            DARK_XAML_PALETTE
        } else {
            LIGHT_XAML_PALETTE
        };

        let surface_rgba = parse_color(&profile.surface, "#FFFFFF");
        let text_rgba = parse_color(&profile.text, "#1F2328");
        let accent_rgba = parse_color(&profile.accent, "#2E6D99");

        let surface = Color32::from_rgb(surface_rgba[0], surface_rgba[1], surface_rgba[2]);
        let text = Color32::from_rgb(text_rgba[0], text_rgba[1], text_rgba[2]);
        let accent = Color32::from_rgb(accent_rgba[0], accent_rgba[1], accent_rgba[2]);

        let win_rgba = glass_surface_color(profile);
        let window_surface =
            Color32::from_rgba_unmultiplied(win_rgba[0], win_rgba[1], win_rgba[2], win_rgba[3]);

        let mut sub_panel_bg = mix_rgb(surface, text, 0.035);
        let mut search_bg = mix_rgb(surface, text, 0.05);
        let mut hover = mix_rgb(surface, accent, 0.10);
        if is_frosted {
            sub_panel_bg = with_alpha(sub_panel_bg, 185);
            search_bg = with_alpha(search_bg, 185);
            hover = with_alpha(hover, 185);
        }

        let accent_lum = luma(accent);
        let tab_active_text = if accent_lum > 155.0 {
            Color32::from_rgb(25, 28, 35)
        } else {
            Color32::WHITE
        };

        let popup_surface = surface;
        let popup_text = if luma(surface) > 145.0 {
            Color32::from_rgb(31, 35, 40)
        } else {
            Color32::from_rgb(242, 244, 248)
        };
        let popup_border = mix_rgb(popup_surface, popup_text, 0.20);
        let popup_hover = mix_rgb(popup_surface, popup_text, 0.08);

        let folder_surface = if is_frosted {
            with_alpha(surface, 185)
        } else {
            surface
        };
        let folder_backdrop =
            Color32::from_rgba_unmultiplied(0, 0, 0, if is_frosted { 45 } else { 80 });

        Self {
            is_dark,
            is_frosted,
            blur_per_mille: if is_frosted {
                (lp_core::theme::glass_strength(profile) * 1000.).round() as u16
            } else {
                0
            },
            window_surface,
            panel_bg: surface,
            sub_panel_bg,
            search_bg,
            border: mix_rgb(surface, text, 0.14),
            divider: mix_rgb(surface, text, 0.08),
            text_primary: text,
            text_secondary: mix_rgb(text, surface, 0.22),
            text_hint: mix_rgb(text, surface, 0.40),
            accent,
            accent_light: mix_rgb(surface, accent, 0.17),
            accent_deep: accent,
            tab_active_bg: accent,
            tab_active_text,
            hover,
            popup_surface,
            popup_text,
            popup_border,
            popup_hover,
            folder_surface,
            folder_backdrop,
            badge_bg: base.drag_highlight.max_rgb(accent),
            drag_highlight: accent,
        }
    }

    pub fn lerp(&self, to: &Self, k: f32) -> Self {
        let k = k.clamp(0.0, 1.0);
        if k <= 0.0 {
            return *self;
        }
        if k >= 1.0 {
            return *to;
        }
        Self {
            is_dark: if k < 0.5 { self.is_dark } else { to.is_dark },
            is_frosted: if k < 0.5 {
                self.is_frosted
            } else {
                to.is_frosted
            },
            blur_per_mille: (self.blur_per_mille as f32
                + (to.blur_per_mille as f32 - self.blur_per_mille as f32) * k)
                .round() as u16,
            window_surface: lerp_color(self.window_surface, to.window_surface, k),
            panel_bg: lerp_color(self.panel_bg, to.panel_bg, k),
            sub_panel_bg: lerp_color(self.sub_panel_bg, to.sub_panel_bg, k),
            search_bg: lerp_color(self.search_bg, to.search_bg, k),
            border: lerp_color(self.border, to.border, k),
            divider: lerp_color(self.divider, to.divider, k),
            text_primary: lerp_color(self.text_primary, to.text_primary, k),
            text_secondary: lerp_color(self.text_secondary, to.text_secondary, k),
            text_hint: lerp_color(self.text_hint, to.text_hint, k),
            accent: lerp_color(self.accent, to.accent, k),
            accent_light: lerp_color(self.accent_light, to.accent_light, k),
            accent_deep: lerp_color(self.accent_deep, to.accent_deep, k),
            tab_active_bg: lerp_color(self.tab_active_bg, to.tab_active_bg, k),
            tab_active_text: lerp_color(self.tab_active_text, to.tab_active_text, k),
            hover: lerp_color(self.hover, to.hover, k),
            popup_surface: lerp_color(self.popup_surface, to.popup_surface, k),
            popup_text: lerp_color(self.popup_text, to.popup_text, k),
            popup_border: lerp_color(self.popup_border, to.popup_border, k),
            popup_hover: lerp_color(self.popup_hover, to.popup_hover, k),
            folder_surface: lerp_color(self.folder_surface, to.folder_surface, k),
            folder_backdrop: lerp_color(self.folder_backdrop, to.folder_backdrop, k),
            badge_bg: lerp_color(self.badge_bg, to.badge_bg, k),
            drag_highlight: lerp_color(self.drag_highlight, to.drag_highlight, k),
        }
    }
}

/// 280ms color cross-fade controller on category/theme transitions (zero idle work once settled).
#[derive(Debug, Clone)]
pub struct StyleTransition {
    current: ResolvedStyle,
    from: ResolvedStyle,
    target: ResolvedStyle,
    started_at: Option<Instant>,
    duration_ms: f32,
    mode: AnimationMode,
}

impl StyleTransition {
    pub fn new(initial: ResolvedStyle) -> Self {
        Self {
            current: initial,
            from: initial,
            target: initial,
            started_at: None,
            duration_ms: 0.0,
            mode: AnimationMode::Balanced,
        }
    }

    pub fn is_active(&self) -> bool {
        self.started_at.is_some()
    }

    pub fn current(&self) -> ResolvedStyle {
        self.current
    }

    pub fn set_target(
        &mut self,
        next: ResolvedStyle,
        mode_str: &str,
        system_animations: bool,
        now: Instant,
    ) {
        let mode = AnimationMode::from(mode_str);
        let dur = duration_ms(mode, system_animations, 280.0);
        if self.target == next && (self.started_at.is_none() || (dur > 0. && mode == self.mode)) {
            return;
        }
        if dur <= 0.0 {
            self.current = next;
            self.from = next;
            self.target = next;
            self.started_at = None;
            return;
        }
        self.from = self.current;
        self.target = next;
        self.duration_ms = dur;
        self.mode = mode;
        self.started_at = Some(now);
    }

    pub fn step(&mut self, now: Instant) -> ResolvedStyle {
        let Some(started) = self.started_at else {
            return self.current;
        };
        let elapsed_ms = now.saturating_duration_since(started).as_secs_f32() * 1000.0;
        let raw = (elapsed_ms / self.duration_ms.max(0.001)).clamp(0.0, 1.0);
        let k = easing(self.mode).ease(raw);
        self.current = self.from.lerp(&self.target, k);
        if raw >= 1.0 {
            self.current = self.target;
            self.started_at = None;
        }
        self.current
    }
}

trait ColorExt {
    fn max_rgb(self, other: Color32) -> Color32;
}

impl ColorExt for Color32 {
    fn max_rgb(self, other: Color32) -> Color32 {
        let _ = self;
        other
    }
}

pub fn with_opacity(c: Color32, opacity: f32) -> Color32 {
    if opacity >= 0.999 {
        return c;
    }
    c.gamma_multiply(opacity.clamp(0., 1.))
}

pub fn with_alpha(c: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), alpha)
}

pub fn mix_rgb(a: Color32, b: Color32, t: f32) -> Color32 {
    let mix = |ca: u8, cb: u8| -> u8 {
        (f32::from(ca) + (f32::from(cb) - f32::from(ca)) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Color32::from_rgb(mix(a.r(), b.r()), mix(a.g(), b.g()), mix(a.b(), b.b()))
}

pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let mix = |ca: u8, cb: u8| -> u8 {
        (f32::from(ca) + (f32::from(cb) - f32::from(ca)) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Color32::from_rgba_premultiplied(
        mix(a.r(), b.r()),
        mix(a.g(), b.g()),
        mix(a.b(), b.b()),
        mix(a.a(), b.a()),
    )
}

fn luma(c: Color32) -> f32 {
    f32::from(c.r()) * 0.299 + f32::from(c.g()) * 0.587 + f32::from(c.b()) * 0.114
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn resolved_style_derives_light_dark_and_frosted_colors() {
        let light = ThemeProfile::default();
        let light_style = ResolvedStyle::from_profile(&light);
        assert!(!light_style.is_dark);
        assert!(!light_style.is_frosted);
        assert_eq!(light_style.panel_bg, Color32::from_rgb(0xFF, 0xFF, 0xFF));
        assert_eq!(light_style.popup_text, Color32::from_rgb(31, 35, 40));

        let dark_frosted = ThemeProfile {
            base_theme: "Dark".to_string(),
            material: "Frosted".to_string(),
            surface: "#20242C".to_string(),
            text: "#F2F4F8".to_string(),
            accent: "#93B4FA".to_string(),
            glass_color_depth: 0.7,
            ..ThemeProfile::default()
        };
        let dark_style = ResolvedStyle::from_profile(&dark_frosted);
        assert!(dark_style.is_dark);
        assert!(dark_style.is_frosted);
        assert_eq!(dark_style.folder_surface.a(), 185);
        assert_eq!(dark_style.search_bg.a(), 185);
        assert_eq!(dark_style.folder_backdrop.a(), 45);
        // Light accent luminance > 155 -> dark text on active tab.
        assert_eq!(dark_style.tab_active_text, Color32::from_rgb(25, 28, 35));
    }

    #[test]
    fn style_transition_cross_fades_280ms_and_settles() {
        let light = ResolvedStyle::from_profile(&ThemeProfile::default());
        let dark = ResolvedStyle::from_profile(&ThemeProfile {
            base_theme: "Dark".to_string(),
            surface: "#20242C".to_string(),
            text: "#F2F4F8".to_string(),
            accent: "#4E93C9".to_string(),
            ..ThemeProfile::default()
        });
        let t0 = Instant::now();
        let mut tr = StyleTransition::new(light);
        assert!(!tr.is_active());
        tr.set_target(dark, "Balanced", true, t0);
        assert!(tr.is_active());

        // The render loop resubmits the resolved profile every frame.
        tr.set_target(dark, "Balanced", true, t0 + Duration::from_millis(140));
        let mid = tr.step(t0 + Duration::from_millis(140));
        assert!(tr.is_active());
        assert_ne!(mid.panel_bg, light.panel_bg);
        assert_ne!(mid.panel_bg, dark.panel_bg);

        tr.set_target(dark, "Balanced", true, t0 + Duration::from_millis(290));
        let done = tr.step(t0 + Duration::from_millis(290));
        assert!(!tr.is_active());
        assert_eq!(done.panel_bg, dark.panel_bg);
    }
}
