//! Apple-style springs (visualDuration + bounce) and easing presets matching `src/design/motion.ts`.

use std::f32::consts::PI;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpringSpec {
    pub visual_duration: f32,
    pub bounce: f32,
}

pub const SPRING_OPEN: SpringSpec = SpringSpec { visual_duration: 0.42, bounce: 0.24 };
pub const SPRING_CLOSE: SpringSpec = SpringSpec { visual_duration: 0.32, bounce: 0.04 };
pub const SPRING_PEEK: SpringSpec = SpringSpec { visual_duration: 0.26, bounce: 0.32 };
pub const SPRING_MORPH: SpringSpec = SpringSpec { visual_duration: 0.36, bounce: 0.14 };
pub const SPRING_SNAPPY: SpringSpec = SpringSpec { visual_duration: 0.24, bounce: 0.12 };
pub const SPRING_REDUCED: SpringSpec = SpringSpec { visual_duration: 0.20, bounce: 0.0 };

pub const FADE_DUR: f32 = 0.16;
pub const LYRICS_ROLL_DUR: f32 = 0.44;
pub const CONTENT_ENTER_DUR: f32 = 0.24;
pub const CONTENT_ENTER_DELAY: f32 = 0.05;
pub const CONTENT_EXIT_DUR: f32 = 0.12;
pub const ARTWORK_ENTER_DUR: f32 = 0.45;
pub const POPOVER_ENTER_DUR: f32 = 0.16;
pub const POPOVER_EXIT_DUR: f32 = 0.10;
pub const SHAKE_DUR: f32 = 0.38;

pub fn reduced_motion() -> bool {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::UI::WindowsAndMessaging::{
            SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION,
        };
        let mut enabled: i32 = 1;
        if SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some(&mut enabled as *mut _ as *mut _),
            Default::default(),
        )
        .is_ok()
        {
            return enabled == 0;
        }
    }
    false
}

/// cubic-bezier(0.23, 1, 0.32, 1) — Apple easeOut curve.
pub fn ease_out(t: f32) -> f32 {
    cubic_bezier_y(t.clamp(0.0, 1.0), 0.23, 1.0, 0.32, 1.0)
}

pub fn ease_in_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
    }
}

fn cubic_bezier_y(x: f32, x1: f32, y1: f32, x2: f32, y2: f32) -> f32 {
    if x <= 0.0 { return 0.0; }
    if x >= 1.0 { return 1.0; }
    let mut t = x;
    for _ in 0..8 {
        let bx = sample_bezier(t, x1, x2) - x;
        let dx = sample_bezier_deriv(t, x1, x2);
        if bx.abs() < 1e-5 || dx.abs() < 1e-5 { break; }
        t = (t - bx / dx).clamp(0.0, 1.0);
    }
    sample_bezier(t, y1, y2)
}

#[inline]
fn sample_bezier(t: f32, p1: f32, p2: f32) -> f32 {
    let u = 1.0 - t;
    3.0 * u * u * t * p1 + 3.0 * u * t * t * p2 + t * t * t
}

#[inline]
fn sample_bezier_deriv(t: f32, p1: f32, p2: f32) -> f32 {
    let u = 1.0 - t;
    3.0 * u * u * p1 + 6.0 * u * t * (p2 - p1) + 3.0 * t * t * (1.0 - p2)
}

/// Velocity-preserving spring (semi-implicit Euler with sub-stepping for exact stability).
#[derive(Clone, Copy, Debug)]
pub struct SpringVal {
    pub value: f32,
    pub target: f32,
    pub velocity: f32,
    pub spec: SpringSpec,
}

impl SpringVal {
    pub fn new(initial: f32) -> Self {
        Self {
            value: initial,
            target: initial,
            velocity: 0.0,
            spec: SPRING_MORPH,
        }
    }

    pub fn set_target(&mut self, target: f32, spec: SpringSpec) {
        self.target = target;
        self.spec = if reduced_motion() { SPRING_REDUCED } else { spec };
    }

    pub fn snap(&mut self, value: f32) {
        self.value = value;
        self.target = value;
        self.velocity = 0.0;
    }

    pub fn is_settled(&self) -> bool {
        (self.value - self.target).abs() < 0.01 && self.velocity.abs() < 0.1
    }

    /// Advances simulation by `dt` seconds. Returns `true` if still animating.
    pub fn step(&mut self, dt: f32) -> bool {
        if !dt.is_finite() || !self.value.is_finite() || !self.target.is_finite() || !self.velocity.is_finite() {
            let t = if self.target.is_finite() { self.target } else { 0.0 };
            self.value = t;
            self.target = t;
            self.velocity = 0.0;
            return false;
        }
        if self.is_settled() {
            self.value = self.target;
            self.velocity = 0.0;
            return false;
        }
        let dt = dt.clamp(0.0, 0.05);
        let dur = self.spec.visual_duration.max(0.05);
        let bounce = self.spec.bounce.clamp(-0.5, 0.85);
        // SwiftUI mapping: omega = 2π / visualDuration, zeta = 1 - bounce.
        let omega = (2.0 * PI) / dur;
        let zeta = (1.0 - bounce).max(0.1);
        let stiffness = omega * omega;
        let damping = 2.0 * zeta * omega;

        // Substep to 240Hz minimum so springs stay smooth and rock-solid even at 30fps.
        let steps = ((dt * 240.0).ceil() as usize).max(1);
        let h = dt / steps as f32;
        for _ in 0..steps {
            let x = self.value - self.target;
            let acc = -stiffness * x - damping * self.velocity;
            self.velocity += acc * h;
            self.value += self.velocity * h;
        }
        if self.is_settled() {
            self.value = self.target;
            self.velocity = 0.0;
            false
        } else {
            true
        }
    }
}

/// Simple eased tween for opacity/color/blur transitions.
#[derive(Clone, Copy, Debug)]
pub struct TweenVal {
    pub value: f32,
    from: f32,
    to: f32,
    elapsed: f32,
    duration: f32,
    delay: f32,
    ease_in_out: bool,
}

impl TweenVal {
    pub fn new(initial: f32) -> Self {
        Self {
            value: initial,
            from: initial,
            to: initial,
            elapsed: 1.0,
            duration: 0.0,
            delay: 0.0,
            ease_in_out: false,
        }
    }

    pub fn animate_to(&mut self, to: f32, duration: f32, delay: f32) {
        if (self.to - to).abs() < 0.0001 && self.elapsed >= self.duration + self.delay {
            return;
        }
        self.from = self.value;
        self.to = to;
        self.elapsed = 0.0;
        self.duration = if reduced_motion() { duration.min(0.08) } else { duration.max(0.001) };
        self.delay = if reduced_motion() { 0.0 } else { delay.max(0.0) };
        self.ease_in_out = false;
    }

    pub fn animate_inout(&mut self, to: f32, duration: f32) {
        self.animate_to(to, duration, 0.0);
        self.ease_in_out = true;
    }

    pub fn snap(&mut self, v: f32) {
        self.value = v;
        self.from = v;
        self.to = v;
        self.elapsed = 1.0;
        self.duration = 0.0;
        self.delay = 0.0;
    }

    pub fn is_animating(&self) -> bool {
        self.elapsed < self.duration + self.delay
    }

    pub fn step(&mut self, dt: f32) -> bool {
        if !self.is_animating() {
            self.value = self.to;
            return false;
        }
        self.elapsed += dt.clamp(0.0, 0.05);
        if self.elapsed < self.delay {
            return true;
        }
        let t = ((self.elapsed - self.delay) / self.duration).clamp(0.0, 1.0);
        let e = if self.ease_in_out { ease_in_out(t) } else { ease_out(t) };
        self.value = self.from + (self.to - self.from) * e;
        if t >= 1.0 {
            self.value = self.to;
            false
        } else {
            true
        }
    }
}

/// Damped shake offset matching `motion.ts`: [0, -9, 7, -5, 3, 0] px over 0.38s.
#[derive(Clone, Copy, Debug, Default)]
pub struct ShakeAnim {
    elapsed: f32,
    active: bool,
}

impl ShakeAnim {
    pub fn trigger(&mut self) {
        if reduced_motion() { return; }
        self.elapsed = 0.0;
        self.active = true;
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn step(&mut self, dt: f32) -> f32 {
        if !self.active { return 0.0; }
        self.elapsed += dt.clamp(0.0, 0.05);
        if self.elapsed >= SHAKE_DUR {
            self.active = false;
            return 0.0;
        }
        const KF: [f32; 6] = [0.0, -9.0, 7.0, -5.0, 3.0, 0.0];
        let p = (self.elapsed / SHAKE_DUR) * (KF.len() - 1) as f32;
        let idx = (p.floor() as usize).min(KF.len() - 2);
        let frac = ease_out(p - idx as f32);
        KF[idx] + (KF[idx + 1] - KF[idx]) * frac
    }
}

/// Animated RGB color (for `--accent` 500ms ease crossfade).
#[derive(Clone, Copy, Debug)]
pub struct ColorTween {
    pub current: [f32; 3],
    from: [f32; 3],
    to: [f32; 3],
    elapsed: f32,
    duration: f32,
}

impl ColorTween {
    pub fn new(rgb: [f32; 3]) -> Self {
        Self { current: rgb, from: rgb, to: rgb, elapsed: 1.0, duration: 0.0 }
    }

    pub fn set_target(&mut self, rgb: [f32; 3], duration: f32) {
        if (self.to[0] - rgb[0]).abs() < 0.004
            && (self.to[1] - rgb[1]).abs() < 0.004
            && (self.to[2] - rgb[2]).abs() < 0.004
        {
            return;
        }
        self.from = self.current;
        self.to = rgb;
        self.elapsed = 0.0;
        self.duration = if reduced_motion() { 0.0 } else { duration };
    }

    pub fn step(&mut self, dt: f32) -> bool {
        if self.elapsed >= self.duration {
            self.current = self.to;
            return false;
        }
        self.elapsed += dt.clamp(0.0, 0.05);
        let t = ease_in_out((self.elapsed / self.duration.max(0.001)).clamp(0.0, 1.0));
        self.current = [
            self.from[0] + (self.to[0] - self.from[0]) * t,
            self.from[1] + (self.to[1] - self.from[1]) * t,
            self.from[2] + (self.to[2] - self.from[2]) * t,
        ];
        self.elapsed < self.duration
    }
}

#[cfg(test)]
mod batch5_motion_tests {
    use super::{SpringSpec, SpringVal};

    #[test]
    fn spring_step_recovers_from_nan_dt_or_value() {
        let mut s = SpringVal::new(0.0);
        s.set_target(100.0, SpringSpec { visual_duration: 0.3, bounce: 0.0 });
        let moving = s.step(f32::NAN);
        assert!(!moving && s.value == 100.0 && s.velocity == 0.0);
    }
}
