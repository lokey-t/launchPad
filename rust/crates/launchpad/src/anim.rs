use std::time::Instant;

use lp_core::motion::{AnimationMode, duration_ms, easing};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnimKind {
    Opening,
    Closing,
}

#[derive(Debug, Clone, Copy)]
pub struct ActiveTransition {
    pub kind: AnimKind,
    pub started_at: Instant,
    pub duration_ms: f32,
    pub from_opacity: f32,
    pub to_opacity: f32,
    pub from_scale: f32,
    pub to_scale: f32,
    pub mode: AnimationMode,
}

/// Drives window open (220ms, 0.965->1.0) and close (160ms, 1.0->0.975) animations
/// scaled and eased via `lp_core::motion`.
#[derive(Debug, Clone)]
pub struct WindowAnim {
    pub opacity: f32,
    pub scale: f32,
    active: Option<ActiveTransition>,
}

impl WindowAnim {
    pub fn new_hidden() -> Self {
        Self {
            opacity: 0.0,
            scale: 0.965,
            active: None,
        }
    }

    pub fn is_active(&self) -> bool {
        self.active.is_some()
    }

    pub fn is_closing(&self) -> bool {
        matches!(self.active, Some(t) if t.kind == AnimKind::Closing)
    }

    pub fn start_open(&mut self, mode_str: &str, system_animations: bool) {
        let mode = AnimationMode::from(mode_str);
        let dur = duration_ms(mode, system_animations, 220.0);
        if dur <= 0.0 {
            self.opacity = 1.0;
            self.scale = 1.0;
            self.active = None;
            return;
        }
        let from_opacity = if self.active.is_some() {
            self.opacity
        } else {
            0.0
        };
        let from_scale = if self.active.is_some() && from_opacity > 0.0 {
            self.scale
        } else {
            0.965
        };
        self.opacity = from_opacity;
        self.scale = from_scale;
        self.active = Some(ActiveTransition {
            kind: AnimKind::Opening,
            started_at: Instant::now(),
            duration_ms: dur,
            from_opacity,
            to_opacity: 1.0,
            from_scale,
            to_scale: 1.0,
            mode,
        });
    }

    /// Starts closing animation. Returns `true` immediately if duration is 0 and hide should complete now.
    pub fn start_close(&mut self, mode_str: &str, system_animations: bool) -> bool {
        let mode = AnimationMode::from(mode_str);
        let dur = duration_ms(mode, system_animations, 160.0);
        if dur <= 0.0 {
            self.opacity = 0.0;
            self.scale = 0.975;
            self.active = None;
            return true;
        }
        let from_opacity = self.opacity.clamp(0.0, 1.0);
        let from_scale = self.scale;
        self.active = Some(ActiveTransition {
            kind: AnimKind::Closing,
            started_at: Instant::now(),
            duration_ms: dur,
            from_opacity,
            to_opacity: 0.0,
            from_scale,
            to_scale: 0.975,
            mode,
        });
        false
    }

    /// Advances animation state at `now`. Returns `Some(AnimKind)` if a transition just finished.
    pub fn step(&mut self, now: Instant) -> Option<AnimKind> {
        let t = self.active?;
        let elapsed_ms = now.saturating_duration_since(t.started_at).as_secs_f32() * 1000.0;
        let raw = (elapsed_ms / t.duration_ms.max(0.001)).clamp(0.0, 1.0);
        let k = easing(t.mode).ease(raw);
        self.opacity = t.from_opacity + (t.to_opacity - t.from_opacity) * k;
        self.scale = t.from_scale + (t.to_scale - t.from_scale) * k;

        if raw >= 1.0 {
            self.opacity = t.to_opacity;
            self.scale = t.to_scale;
            self.active = None;
            Some(t.kind)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn open_and_close_progress_and_finish() {
        let mut anim = WindowAnim::new_hidden();
        anim.start_open("Balanced", true);
        assert!(anim.is_active());
        let start = anim.active.expect("active").started_at;
        assert_eq!(anim.step(start + Duration::from_millis(110)), None);
        assert!(anim.opacity > 0.5 && anim.opacity < 1.0);
        assert_eq!(
            anim.step(start + Duration::from_millis(230)),
            Some(AnimKind::Opening)
        );
        assert!(!anim.is_active());
        assert!((anim.opacity - 1.0).abs() < 1e-4);
        assert!((anim.scale - 1.0).abs() < 1e-4);

        assert!(!anim.start_close("Balanced", true));
        assert!(anim.is_closing());
        let close_start = anim.active.expect("active").started_at;
        assert_eq!(
            anim.step(close_start + Duration::from_millis(170)),
            Some(AnimKind::Closing)
        );
        assert!(!anim.is_active());
        assert!(anim.opacity.abs() < 1e-4);
    }

    #[test]
    fn off_mode_completes_synchronously() {
        let mut anim = WindowAnim::new_hidden();
        anim.start_open("Off", true);
        assert!(!anim.is_active());
        assert!((anim.opacity - 1.0).abs() < 1e-4);

        assert!(anim.start_close("Balanced", false));
        assert!(!anim.is_active());
        assert!(anim.opacity.abs() < 1e-4);
    }
}
