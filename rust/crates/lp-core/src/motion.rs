#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum AnimationMode {
    Off,
    Fast,
    #[default]
    Balanced,
    Smooth,
}

impl From<&str> for AnimationMode {
    fn from(value: &str) -> Self {
        match value {
            "Off" => Self::Off,
            "Fast" => Self::Fast,
            "Smooth" | "Optimized" => Self::Smooth,
            _ => Self::Balanced,
        }
    }
}

impl From<&String> for AnimationMode {
    fn from(value: &String) -> Self {
        Self::from(value.as_str())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Easing {
    Linear,
    CubicOut,
    QuinticOut,
}

impl Easing {
    pub fn ease(self, t: f32) -> f32 {
        let clamped = if t.is_nan() { 0.0 } else { t.clamp(0.0, 1.0) };
        match self {
            Self::Linear => clamped,
            Self::CubicOut => 1.0 - (1.0 - clamped).powi(3),
            Self::QuinticOut => 1.0 - (1.0 - clamped).powi(5),
        }
    }
}

pub fn duration_ms(
    mode: impl Into<AnimationMode>,
    system_animations_enabled: bool,
    balanced_ms: f32,
) -> f32 {
    if !system_animations_enabled {
        return 0.0;
    }
    match mode.into() {
        AnimationMode::Off => 0.0,
        AnimationMode::Fast => balanced_ms * 0.7,
        AnimationMode::Balanced => balanced_ms,
        AnimationMode::Smooth => balanced_ms * 1.5,
    }
}

pub fn easing(mode: impl Into<AnimationMode>) -> Easing {
    match mode.into() {
        AnimationMode::Off | AnimationMode::Fast => Easing::Linear,
        AnimationMode::Balanced => Easing::CubicOut,
        AnimationMode::Smooth => Easing::QuinticOut,
    }
}
