#[derive(Debug, Clone, Copy)]
pub struct SpringConfig {
    pub stiffness: f32,
    pub damping: f32,
    pub mass: f32,
}

impl SpringConfig {
    pub const fn apple_quiet() -> Self {
        Self {
            stiffness: 380.0,
            damping: 36.0,
            mass: 1.0,
        }
    }

    pub const fn apple_exit() -> Self {
        Self {
            stiffness: 520.0,
            damping: 42.0,
            mass: 0.9,
        }
    }

    pub const fn dock_mag() -> Self {
        Self {
            stiffness: 460.0,
            damping: 28.0,
            mass: 0.82,
        }
    }

    pub const fn press() -> Self {
        Self {
            stiffness: 700.0,
            damping: 40.0,
            mass: 0.8,
        }
    }

    pub const fn suave() -> Self {
        Self {
            stiffness: 220.0,
            damping: 26.0,
            mass: 1.0,
        }
    }

    pub const fn gelatina() -> Self {
        Self {
            stiffness: 360.0,
            damping: 24.0,
            mass: 0.92,
        }
    }

    pub const fn extremo() -> Self {
        Self {
            stiffness: 460.0,
            damping: 21.0,
            mass: 0.88,
        }
    }

    pub const fn snappy() -> Self {
        Self {
            stiffness: 540.0,
            damping: 36.0,
            mass: 0.82,
        }
    }

    pub fn from_preset(name: &str) -> Self {
        match name {
            "suave" => Self::suave(),
            "extremo" => Self::extremo(),
            "snappy" => Self::snappy(),
            _ => Self::gelatina(),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Spring {
    pub value: f32,
    pub velocity: f32,
    pub target: f32,
    pub config: SpringConfig,
}

impl Spring {
    pub fn new(initial: f32, config: SpringConfig) -> Self {
        Self {
            value: initial,
            velocity: 0.0,
            target: initial,
            config,
        }
    }

    pub fn set_target(&mut self, target: f32) {
        self.target = target;
    }

    pub fn set_config(&mut self, config: SpringConfig) {
        self.config = config;
    }

    pub fn snap(&mut self, value: f32) {
        self.value = value;
        self.target = value;
        self.velocity = 0.0;
    }

    pub fn is_settled_eps(&self, eps: f32) -> bool {
        (self.target - self.value).abs() < eps && self.velocity.abs() < eps * 2.5
    }

    pub fn is_settled(&self) -> bool {
        self.is_settled_eps(0.004)
    }

    /// Advances the damped harmonic oscillator using fixed sub-steps for stability at any FPS.
    pub fn step(&mut self, dt_secs: f32) -> f32 {
        let clamped_dt = dt_secs.clamp(0.0, 0.05);
        if self.is_settled() {
            self.value = self.target;
            self.velocity = 0.0;
            return self.value;
        }

        const SUB_DT: f32 = 1.0 / 240.0;
        let mut remaining = clamped_dt;
        while remaining > 0.0 {
            let h = remaining.min(SUB_DT);
            let force = -self.config.stiffness * (self.value - self.target);
            let drag = -self.config.damping * self.velocity;
            let accel = (force + drag) / self.config.mass.max(0.1);
            self.velocity += accel * h;
            self.value += self.velocity * h;
            remaining -= h;
        }

        if self.is_settled() {
            self.value = self.target;
            self.velocity = 0.0;
        }
        self.value
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spring_converges_cleanly() {
        let mut s = Spring::new(0.0, SpringConfig::apple_quiet());
        s.set_target(100.0);
        for _ in 0..240 {
            s.step(1.0 / 120.0);
        }
        assert!(s.is_settled());
        assert!((s.value - 100.0).abs() < 0.01);
    }

    #[test]
    fn normalized_spring_does_not_snap_early() {
        let mut s = Spring::new(0.0, SpringConfig::apple_quiet());
        s.set_target(1.0);
        // After a single short step it must still be smoothly moving, not snapped
        s.step(1.0 / 120.0);
        assert!(!s.is_settled_eps(0.002));
        for _ in 0..180 {
            s.step(1.0 / 120.0);
        }
        assert!(s.is_settled_eps(0.002));
        assert!((s.value - 1.0).abs() < 0.002);
    }

    #[test]
    fn spring_handles_large_dt_without_exploding() {
        let mut s = Spring::new(0.0, SpringConfig::extremo());
        s.set_target(250.0);
        s.step(10.0); // clamped to 0.05s
        assert!(s.value.is_finite());
        assert!(s.velocity.is_finite());
    }
}
