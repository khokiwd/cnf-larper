//! Kiroshi Optics Zoom (the option `kiroshi_zoom`, off by default; the idea
//! is from the Kiroshi optics of Cyberpunk 2077, CD Projekt Red): while the
//! left trigger is held, the D-pad's up zooms in a step and its down zooms
//! out; letting the trigger go returns. The zoom narrows the camera's field
//! of view ([`crate::firstperson::set_zoom`]), eased from step to step. The
//! right stick turns slower up to the second step, and no slower at
//! the steps past it. Nothing is drawn.
//!
//! While the trigger is held the title is given neither of the two buttons
//! (its down switches the camera), nor after, until each is let go.

use std::sync::Mutex;
use std::time::Instant;

/// The magnification of each step.
const STEPS: [f32; 5] = [1.0, 1.5, 2.5, 4.0, 6.0];
/// The trigger is held from this far down.
const TRIGGER: f32 = 0.3;
/// How fast the picture follows the step picked (a part of what is left, a second).
const EASE: f32 = 14.0;
/// The right stick's rest, which is not slowed: under it the title takes no turn.
const REST: f32 = 0.15;

#[derive(Debug)]
struct Zoom {
    enabled: bool,
    /// The option `kiroshi_zoom_detail`.
    lower_detail: bool,
    step: usize,
    /// The magnification the camera has now.
    now: f32,
    at: Option<Instant>,
    up: bool,
    down: bool,
    /// A button hidden from the title until it is let go.
    keep_up: bool,
    keep_down: bool,
}

impl Zoom {
    const NEW: Zoom = Zoom { enabled: false, lower_detail: false, step: 0, now: 1.0, at: None, up: false, down: false, keep_up: false, keep_down: false };

    /// One poll of the pad: whether the title is to be given neither up, nor down.
    fn pad(&mut self, trigger: f32, up: bool, down: bool) -> (bool, bool) {
        let held = self.enabled && trigger >= TRIGGER;
        if held {
            if up && !self.up {
                self.step = (self.step + 1).min(STEPS.len() - 1);
            }
            if down && !self.down {
                self.step = self.step.saturating_sub(1);
            }
        } else {
            self.step = 0;
        }
        self.up = up;
        self.down = down;
        self.keep_up = up && (held || self.keep_up);
        self.keep_down = down && (held || self.keep_down);
        (self.keep_up, self.keep_down)
    }

    /// `seconds` on: the magnification eased toward the step's, in ratios, so
    /// that each part of the way looks as fast.
    fn ease(&mut self, seconds: f32) -> f32 {
        let to = STEPS[self.step];
        let part = 1.0 - (-EASE * seconds.clamp(0.0, 0.1)).exp();
        self.now *= (to / self.now).powf(part);
        if (self.now / to - 1.0).abs() < 0.004 {
            self.now = to;
        }
        self.now
    }

    /// One over the square root of the step's magnification: part of the
    /// detail the narrower view asks for is kept.
    fn detail(&self) -> f32 {
        if self.lower_detail { STEPS[self.step].sqrt().recip() } else { 1.0 }
    }

    /// The right stick as the title is given it.
    fn aim(&self, x: f32, y: f32) -> (f32, f32) {
        let length = x.hypot(y);
        if self.now <= 1.0 || length <= REST {
            return (x, y);
        }
        // The second step's slowing is the most there is.
        let slowed = (REST + (length - REST) / self.now.min(STEPS[2])) / length;
        (x * slowed, y * slowed)
    }
}

static ZOOM: Mutex<Zoom> = Mutex::new(Zoom::NEW);

fn zoom() -> std::sync::MutexGuard<'static, Zoom> {
    ZOOM.lock().unwrap_or_else(|e| e.into_inner())
}

/// The option's value (`crate::settings`).
pub fn set(enabled: bool) {
    let mut z = zoom();
    z.enabled = enabled;
    if !enabled {
        z.step = 0;
    }
}

/// The option `kiroshi_zoom_detail`.
pub fn set_detail(enabled: bool) {
    zoom().lower_detail = enabled;
}

/// What the object detail distance is to be multiplied by now
/// (`crate::settings`): by the step asked for, not the eased picture, so the
/// title is given a new value only at a step.
pub fn detail() -> f32 {
    zoom().detail()
}

/// [`Zoom::pad`] of the pad's poll.
pub fn pad(trigger: f32, up: bool, down: bool) -> (bool, bool) {
    zoom().pad(trigger, up, down)
}

/// [`Zoom::aim`] of the pad's poll.
pub fn aim(x: f32, y: f32) -> (f32, f32) {
    zoom().aim(x, y)
}

/// A tick of the game's thread: the camera's field of view follows.
pub fn tick() {
    let mut z = zoom();
    let now = Instant::now();
    let seconds = z.at.replace(now).map_or(0.0, |at| now.duration_since(at).as_secs_f32());
    let before = z.now;
    let after = z.ease(seconds);
    if after != before {
        crate::firstperson::set_zoom(after);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on() -> Zoom {
        Zoom { enabled: true, ..Zoom::NEW }
    }

    #[test]
    fn the_trigger_and_up_and_down_step_the_zoom_and_letting_go_returns() {
        let mut z = on();
        assert_eq!(z.pad(1.0, true, false), (true, false));
        assert_eq!(z.pad(1.0, true, false), (true, false), "held is one step");
        z.pad(1.0, false, false);
        z.pad(1.0, true, false);
        assert_eq!(z.step, 2);
        z.pad(1.0, false, true);
        assert_eq!(z.step, 1);
        // The trigger let go first: down stays hidden until it is let go too.
        assert_eq!(z.pad(0.0, false, true), (false, true));
        assert_eq!(z.step, 0);
        assert_eq!(z.pad(0.0, false, false), (false, false));
        // Without the trigger the buttons are the title's.
        assert_eq!(z.pad(0.0, true, true), (false, false));
        assert_eq!(z.step, 0);
        // And so while the option is off.
        let mut off = Zoom::NEW;
        assert_eq!(off.pad(1.0, true, false), (false, false));
        assert_eq!(off.step, 0);
    }

    #[test]
    fn the_detail_distance_drops_with_each_step_only_when_asked() {
        let mut z = on();
        z.step = 3;
        assert_eq!(z.detail(), 1.0);
        z.lower_detail = true;
        assert_eq!(z.detail(), 0.5);
        z.step = 0;
        assert_eq!(z.detail(), 1.0);
    }

    #[test]
    fn the_zoom_eases_to_its_step_and_slows_the_stick() {
        let mut z = on();
        z.step = 3;
        let first = z.ease(0.016);
        assert!(first > 1.0 && first < 4.0);
        for _ in 0..120 {
            z.ease(0.016);
        }
        assert_eq!(z.now, 4.0);
        let (x, y) = z.aim(1.0, 0.0);
        assert!((x - (REST + (1.0 - REST) / 2.5)).abs() < 1e-6 && y == 0.0, "slowed as at the second step");
        assert_eq!(z.aim(0.1, 0.0), (0.1, 0.0));
        assert_eq!(on().aim(0.8, 0.5), (0.8, 0.5));
    }
}
