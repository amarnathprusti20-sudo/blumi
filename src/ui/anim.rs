//! Motion, as `app.css` had it: CSS easing curves and short tweens, none at
//! all when Windows' animation effects are off (read each time, so switching
//! them on or off applies at once).

use std::time::{Duration, Instant};

/// A CSS `cubic-bezier(x1, y1, x2, y2)` curve.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ease(pub f32, pub f32, pub f32, pub f32);

impl Ease {
    pub const LINEAR: Ease = Ease(0.0, 0.0, 1.0, 1.0);
    /// CSS's `ease`, transitions' default.
    pub const EASE: Ease = Ease(0.25, 0.1, 0.25, 1.0);
    pub const EASE_OUT: Ease = Ease(0.0, 0.0, 0.58, 1.0);
    pub const EASE_IN: Ease = Ease(0.42, 0.0, 1.0, 1.0);
    /// Sliding out and the closing tab's rows: `cubic-bezier(.2, .9, .25, 1)`.
    pub const SLIDE: Ease = Ease(0.2, 0.9, 0.25, 1.0);
    /// Ctrl+S's fold: `cubic-bezier(.25, .8, .25, 1)`.
    pub const FOLD: Ease = Ease(0.25, 0.8, 0.25, 1.0);

    /// Progress `t` (0..1 of the time) to how far along (0..1) the curve is.
    pub fn at(&self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        if t == 0.0 || t == 1.0 {
            return t;
        }
        let Ease(x1, y1, x2, y2) = *self;
        let bez = |a: f32, b: f32, s: f32| {
            let u = 1.0 - s;
            3.0 * u * u * s * a + 3.0 * u * s * s * b + s * s * s
        };
        // Find s where x(s) = t: Newton's method, then halving if it strays.
        let mut s = t;
        for _ in 0..8 {
            let x = bez(x1, x2, s) - t;
            if x.abs() < 1e-5 {
                return bez(y1, y2, s);
            }
            let u = 1.0 - s;
            let dx = 3.0 * u * u * x1 + 6.0 * u * s * (x2 - x1) + 3.0 * s * s * (1.0 - x2);
            if dx.abs() < 1e-6 {
                break;
            }
            s -= x / dx;
        }
        let (mut lo, mut hi) = (0.0f32, 1.0f32);
        s = t;
        for _ in 0..30 {
            let x = bez(x1, x2, s);
            if (x - t).abs() < 1e-5 {
                break;
            }
            if x < t {
                lo = s;
            } else {
                hi = s;
            }
            s = (lo + hi) / 2.0;
        }
        bez(y1, y2, s)
    }
}

/// Whether Windows' animation effects are on (Settings › Accessibility ›
/// Visual effects).
pub fn motion_on() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW};
    let mut on = windows::core::BOOL(1);
    unsafe {
        let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some((&mut on as *mut windows::core::BOOL).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
    }
    on.as_bool()
}

/// One motion: from 0 to 1 over `ms` along `ease`, started when made.
/// With animation effects off it is over before it starts.
#[derive(Clone, Copy, Debug)]
pub struct Tween {
    start: Instant,
    len: Duration,
    ease: Ease,
}

impl Tween {
    pub fn new(ms: u64, ease: Ease) -> Self {
        let ms = if motion_on() { ms } else { 0 };
        Tween { start: Instant::now(), len: Duration::from_millis(ms), ease }
    }
    /// A tween with a set start (for tests).
    pub fn at(start: Instant, ms: u64, ease: Ease) -> Self {
        Tween { start, len: Duration::from_millis(ms), ease }
    }
    /// How far along it is now (0..1, eased).
    pub fn value(&self) -> f32 {
        self.value_at(Instant::now())
    }
    pub fn value_at(&self, now: Instant) -> f32 {
        if self.len.is_zero() {
            return 1.0;
        }
        let t = now.saturating_duration_since(self.start).as_secs_f32() / self.len.as_secs_f32();
        self.ease.at(t)
    }
    pub fn done(&self) -> bool {
        self.start.elapsed() >= self.len
    }
}

/// `a` to `b` by `t`.
pub fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Values that ease to where they're told to be, by name: a door's hover
/// fill, a folder's chevron, the grip's pill (CSS transitions).
#[derive(Default)]
pub struct Fx {
    vals: std::collections::HashMap<String, (f32, f32, Tween)>,
    /// Something is still moving: draw again next frame.
    pub busy: std::cell::Cell<bool>,
}

impl Fx {
    /// The value of `key` now, heading for `to` over `ms` (the first time,
    /// it starts there).
    pub fn get(&mut self, key: &str, to: f32, ms: u64, ease: Ease) -> f32 {
        let now = Instant::now();
        let v = match self.vals.get_mut(key) {
            None => {
                self.vals.insert(key.to_string(), (to, to, Tween::at(now, 0, ease)));
                return to;
            }
            Some(v) => v,
        };
        if v.1 != to {
            let cur = mix(v.0, v.1, v.2.value_at(now));
            *v = (cur, to, Tween::new(ms, ease));
        }
        let t = v.2.value_at(now);
        if t < 1.0 {
            self.busy.set(true);
        }
        mix(v.0, v.1, t)
    }

    /// Forget values not asked for since `keep` was last called with true
    /// (parts that went away).
    pub fn retain(&mut self, keep: impl Fn(&str) -> bool) {
        self.vals.retain(|k, _| keep(k));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curves() {
        for e in [Ease::LINEAR, Ease::EASE_OUT, Ease::EASE_IN, Ease::SLIDE, Ease::FOLD] {
            assert_eq!(e.at(0.0), 0.0);
            assert_eq!(e.at(1.0), 1.0);
            // Always moving forward.
            let mut last = 0.0;
            for i in 1..=100 {
                let v = e.at(i as f32 / 100.0);
                assert!(v >= last - 1e-4, "{e:?} at {i}");
                last = v;
            }
        }
        assert!((Ease::LINEAR.at(0.3) - 0.3).abs() < 1e-3);
        // The slide is quick at first: most of the way by a third of the time.
        assert!(Ease::SLIDE.at(0.33) > 0.75);
        assert!(Ease::EASE_IN.at(0.3) < 0.2);
    }

    #[test]
    fn tweens() {
        let start = Instant::now();
        let t = Tween::at(start, 200, Ease::LINEAR);
        assert!((t.value_at(start + Duration::from_millis(100)) - 0.5).abs() < 0.01);
        assert_eq!(t.value_at(start + Duration::from_millis(400)), 1.0);
        assert_eq!(Tween::at(start, 0, Ease::LINEAR).value_at(start), 1.0);
        assert_eq!(mix(10.0, 20.0, 0.25), 12.5);
    }
}
