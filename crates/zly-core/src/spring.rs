//! Closed-form analytical interruptible damped harmonic spring physics.
//!
//! Preserves velocity `v` across mid-flight target changes (zero snap-back)
//! and supports exact rest detection so the GPU compositor can enter
//! Zero-Draw Idle (`0.00%` GPU/CPU) the instant all springs settle.

/// Spring response presets matching macOS Tahoe / Sequoia motion curves.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpringParams {
    /// Damping ratio (`zeta`). `< 1.0` underdamped, `1.0` critically damped.
    pub damping_ratio: f32,
    /// Natural angular frequency (`omega_n`) in rad/s.
    pub angular_freq: f32,
    /// Position epsilon below which the spring snaps to rest.
    pub pos_eps: f32,
    /// Velocity epsilon below which the spring snaps to rest.
    pub vel_eps: f32,
}

impl SpringParams {
    /// Crisp, zero-overshoot response for Spotlight selection, menus, and hover states.
    pub const SNAPPY: Self = Self {
        damping_ratio: 0.90,
        angular_freq: 34.0,
        pos_eps: 0.05,
        vel_eps: 0.2,
    };

    /// Silky, weighted motion for Dock magnification and window transitions.
    pub const FLUID: Self = Self {
        damping_ratio: 0.80,
        angular_freq: 22.0,
        pos_eps: 0.05,
        vel_eps: 0.2,
    };

    /// Lightly buoyant response for Lasso previews and Dropover shelves.
    pub const TACTILE: Self = Self {
        damping_ratio: 0.68,
        angular_freq: 26.0,
        pos_eps: 0.05,
        vel_eps: 0.2,
    };
}

/// Scalar interruptible spring with exact analytical integration (stable at any `dt`).
#[derive(Debug, Clone, Copy)]
pub struct Spring {
    pub value: f32,
    pub velocity: f32,
    pub target: f32,
    pub params: SpringParams,
}

impl Spring {
    #[inline]
    pub const fn new(initial: f32, params: SpringParams) -> Self {
        Self {
            value: initial,
            velocity: 0.0,
            target: initial,
            params,
        }
    }

    /// Redirects the spring mid-flight while preserving its current velocity vector.
    #[inline]
    pub fn set_target(&mut self, target: f32) {
        self.target = target;
    }

    /// Teleports without animation (useful on initial layout).
    #[inline]
    pub fn snap_to(&mut self, value: f32) {
        self.value = value;
        self.target = value;
        self.velocity = 0.0;
    }

    /// Returns `true` if the spring is completely settled (Zero-Draw Idle eligible).
    #[inline]
    pub fn is_settled(&self) -> bool {
        (self.value - self.target).abs() <= self.params.pos_eps
            && self.velocity.abs() <= self.params.vel_eps
    }

    /// Advances the spring by `dt` seconds using the closed-form analytical solution.
    /// Returns `true` if the spring is still active (needs another frame).
    pub fn step(&mut self, dt: f32) -> bool {
        if self.is_settled() {
            self.value = self.target;
            self.velocity = 0.0;
            return false;
        }

        // Clamp large frame stalls (e.g., wake from sleep) to keep motion organic.
        let dt = dt.clamp(0.0, 0.05);
        let x0 = self.value - self.target;
        let v0 = self.velocity;
        let z = self.params.damping_ratio;
        let w = self.params.angular_freq;

        let (x_new, v_new) = if z < 1.0 - 1e-4 {
            // Underdamped analytical solution
            let wd = w * (1.0 - z * z).sqrt();
            let decay = (-z * w * dt).exp();
            let c1 = x0;
            let c2 = (v0 + z * w * x0) / wd;
            let cos_t = (wd * dt).cos();
            let sin_t = (wd * dt).sin();
            let x = decay * (c1 * cos_t + c2 * sin_t);
            let v = decay * ((-z * w * c1 + wd * c2) * cos_t + (-z * w * c2 - wd * c1) * sin_t);
            (x, v)
        } else {
            // Critically damped analytical solution
            let decay = (-w * dt).exp();
            let c1 = x0;
            let c2 = v0 + w * x0;
            let x = decay * (c1 + c2 * dt);
            let v = decay * (c2 - w * (c1 + c2 * dt));
            (x, v)
        };

        self.value = self.target + x_new;
        self.velocity = v_new;

        if self.is_settled() {
            self.value = self.target;
            self.velocity = 0.0;
            false
        } else {
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spring_converges_and_settles_for_zero_draw_idle() {
        let mut s = Spring::new(0.0, SpringParams::SNAPPY);
        s.set_target(100.0);

        let mut frames = 0;
        while s.step(1.0 / 144.0) && frames < 1000 {
            frames += 1;
        }

        assert!(s.is_settled());
        assert_eq!(s.value, 100.0);
        assert!(frames > 10 && frames < 200, "unexpected settle frames: {frames}");
    }

    #[test]
    fn spring_preserves_velocity_when_interrupted_mid_flight() {
        let mut s = Spring::new(0.0, SpringParams::FLUID);
        s.set_target(200.0);
        for _ in 0..8 {
            s.step(1.0 / 120.0);
        }
        let vel_before = s.velocity;
        assert!(vel_before > 10.0);

        // Redirect mid-flight
        s.set_target(50.0);
        assert_eq!(s.velocity, vel_before, "velocity must be preserved on redirect");
    }
}
