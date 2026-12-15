//! Petites animations temporelles (120–200 ms), désactivables globalement
//! par « Réduire les animations ».

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

static REDUCED: AtomicBool = AtomicBool::new(false);

pub fn set_reduced_motion(reduced: bool) {
    REDUCED.store(reduced, Ordering::Relaxed);
}

pub fn reduced_motion() -> bool {
    REDUCED.load(Ordering::Relaxed)
}

/// Courbe « ease-out cubic » : départ vif, arrivée douce.
pub fn ease_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

/// Valeur animée entre deux états.
#[derive(Debug, Clone, Copy)]
pub struct Animated {
    from: f32,
    to: f32,
    start: Instant,
    duration: Duration,
}

impl Animated {
    pub fn new(value: f32) -> Self {
        Self { from: value, to: value, start: Instant::now(), duration: Duration::ZERO }
    }

    /// Lance une transition vers `to` depuis la valeur courante.
    pub fn go_to(&mut self, to: f32, duration_ms: u64, now: Instant) {
        if (self.to - to).abs() < f32::EPSILON {
            return;
        }
        self.from = self.value(now);
        self.to = to;
        self.start = now;
        self.duration = if reduced_motion() { Duration::ZERO } else { Duration::from_millis(duration_ms) };
    }

    /// Fixe la valeur sans transition.
    pub fn set(&mut self, value: f32) {
        *self = Self::new(value);
    }

    pub fn value(&self, now: Instant) -> f32 {
        if self.duration.is_zero() {
            return self.to;
        }
        let t = now.saturating_duration_since(self.start).as_secs_f32() / self.duration.as_secs_f32();
        self.from + (self.to - self.from) * ease_out(t)
    }

    pub fn target(&self) -> f32 {
        self.to
    }

    pub fn is_running(&self, now: Instant) -> bool {
        !self.duration.is_zero() && now.saturating_duration_since(self.start) < self.duration
    }
}

/// Inertie du panoramique : la vitesse décroît exponentiellement.
#[derive(Debug, Clone, Copy, Default)]
pub struct Inertia {
    pub vx: f32,
    pub vy: f32,
    last: Option<Instant>,
}

impl Inertia {
    pub fn launch(vx: f32, vy: f32, now: Instant) -> Self {
        if reduced_motion() {
            return Self::default();
        }
        Self { vx, vy, last: Some(now) }
    }

    pub fn is_active(&self) -> bool {
        self.last.is_some() && (self.vx.abs() > 5.0 || self.vy.abs() > 5.0)
    }

    pub fn stop(&mut self) {
        *self = Self::default();
    }

    /// Déplacement à appliquer depuis la dernière image (px logiques).
    pub fn step(&mut self, now: Instant) -> (f32, f32) {
        let Some(last) = self.last else { return (0.0, 0.0) };
        let dt = now.saturating_duration_since(last).as_secs_f32().min(0.05);
        self.last = Some(now);
        let d = (self.vx * dt, self.vy * dt);
        // Frottement : ~5 % de la vitesse restante après 0,25 s.
        let decay = (-12.0 * dt).exp();
        self.vx *= decay;
        self.vy *= decay;
        if !self.is_active() {
            self.stop();
        }
        d
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn animated_reaches_target() {
        let t0 = Instant::now();
        let mut a = Animated::new(0.0);
        a.go_to(1.0, 100, t0);
        assert!(a.value(t0) < 0.01);
        assert!((a.value(t0 + Duration::from_millis(100)) - 1.0).abs() < 1e-5);
        assert!(!a.is_running(t0 + Duration::from_millis(150)));
    }

    #[test]
    fn inertia_decays() {
        let t0 = Instant::now();
        let mut i = Inertia::launch(1000.0, 0.0, t0);
        let (dx, _) = i.step(t0 + Duration::from_millis(16));
        assert!(dx > 10.0);
        for k in 2..200 {
            i.step(t0 + Duration::from_millis(16 * k));
        }
        assert!(!i.is_active());
    }
}
