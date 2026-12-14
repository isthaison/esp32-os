//! Wall-clock fixed-point UI animation engine for ESP32-OS (Liquid Glass motion).
//!
//! Uses `0..=256` fixed-point progress and wall-clock `time::millis()` so every
//! transition, spring, and kinetic scroll feels identical across ESP32-P4 (1024x600)
//! and ESP32-S3 (480x480) regardless of frame time.

/// Fixed-point unity (`1.0 == 256`).
pub const ONE: i32 = 256;

/// Smooth cubic ease-out (`1 - (1 - t)^3`) in `0..=256` fixed-point.
/// Standard iOS navigation & sheet deceleration curve: fast start, velvety settle.
#[inline]
pub fn ease_out_cubic(t: i32) -> i32 {
    let t = t.clamp(0, ONE);
    let inv = ONE - t;
    let inv3 = (((inv * inv) >> 8) * inv) >> 8;
    (ONE - inv3).clamp(0, ONE)
}

/// Subtle spring ease-out with ~4% overshoot (`back` curve) for floating Liquid Glass
/// sheets and toast pills. Returns values in `0..=267`.
#[inline]
pub fn ease_out_back(t: i32) -> i32 {
    let t = t.clamp(0, ONE);
    let u = t - ONE; // -256..=0
    let u2 = (u * u) >> 8; // 0..=256
    let u3 = (u2 * u) >> 8; // -256..=0
    // c1 = 0.85 (~218/256) gives a refined ~4% iOS-style spring settle without bounce clutter
    const C1: i32 = 218;
    const C3: i32 = C1 + ONE;
    ONE + ((C3 * u3 + C1 * u2) >> 8)
}

/// Linear interpolation using `0..=256` (or slight overshoot) factor `k`.
#[inline]
pub fn lerp_i32(from: i32, to: i32, k: i32) -> i32 {
    from + (((to - from) * k) >> 8)
}

/// Time-stepped exponential approach for continuous values (sliders, brightness, volume).
/// Converges smoothly without overshoot regardless of frame rate (`dt_ms`).
#[inline]
pub fn approach_u8(cur: u8, target: u8, dt_ms: u32, half_life_ms: u32) -> u8 {
    if cur == target {
        return target;
    }
    let diff = target as i32 - cur as i32;
    if diff.abs() <= 1 {
        return target;
    }
    // Fraction of remaining distance to close this frame: clamp to [64/256 .. 224/256]
    let hl = half_life_ms.max(8);
    let frac = ((dt_ms.saturating_mul(160)) / hl).clamp(64, 224) as i32;
    let mut step = (diff * frac) >> 8;
    if step == 0 {
        step = if diff > 0 { 1 } else { -1 };
    }
    (cur as i32 + step).clamp(0, 255) as u8
}

/// Active screen / navigation transition style.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TransitionKind {
    None,
    /// Opening or switching to a React Native app (gentle iOS rise from bottom).
    AppOpen,
    /// Pushing a sub-screen (`navigation.navigate`) — slides in from the right.
    NavPush,
    /// Popping a sub-screen (`navigation.goBack`) — slides in from the left.
    NavPop,
}

/// Central wall-clock animation state owned by the GUI compositor.
pub struct AnimState {
    pub last_tick_ms: u64,
    // Control Center sheet slide (0 = fully closed, 256 = fully open)
    pub shade_start_ms: u64,
    pub shade_from: i32,
    pub shade_to: i32,
    pub shade_dur_ms: u32,
    pub shade_val: i32,
    // Notification Center sheet slide (0 = fully closed, 256 = fully open)
    pub notif_start_ms: u64,
    pub notif_from: i32,
    pub notif_to: i32,
    pub notif_dur_ms: u32,
    pub notif_val: i32,
    // Lock Screen curtain (256 = locked/covering screen, 0 = unlocked/slid up)
    pub lock_start_ms: u64,
    pub lock_from: i32,
    pub lock_to: i32,
    pub lock_dur_ms: u32,
    pub lock_val: i32,
    // Wrong-PIN horizontal shake animation
    pub pin_shake_start_ms: u64,
    // Interactive left-edge back-swipe horizontal drag offset (pixels)
    pub edge_drag_dx: i32,
    // Screen / navigation transition
    pub trans_kind: TransitionKind,
    pub trans_start_ms: u64,
    pub trans_dur_ms: u32,
    pub trans_val: i32,
    // Toast pill animation timestamps
    pub toast_start_ms: u64,
    // Kinetic vertical scroll momentum (fixed-point 1/16 px per 16ms frame)
    pub scroll_vel_fp: i32,
    pub scroll_anchor_x: i32,
    pub scroll_anchor_y: i32,
}

impl AnimState {
    pub const fn new() -> Self {
        Self {
            last_tick_ms: 0,
            shade_start_ms: 0,
            shade_from: 0,
            shade_to: 0,
            shade_dur_ms: 210,
            shade_val: 0,
            notif_start_ms: 0,
            notif_from: 0,
            notif_to: 0,
            notif_dur_ms: 210,
            notif_val: 0,
            lock_start_ms: 0,
            lock_from: 0,
            lock_to: 0,
            lock_dur_ms: 240,
            lock_val: 0,
            pin_shake_start_ms: 0,
            edge_drag_dx: 0,
            trans_kind: TransitionKind::None,
            trans_start_ms: 0,
            trans_dur_ms: 200,
            trans_val: ONE,
            toast_start_ms: 0,
            scroll_vel_fp: 0,
            scroll_anchor_x: 0,
            scroll_anchor_y: 0,
        }
    }

    /// Directly scrub Control Center sheet progress (`0..=264`) during 1:1 finger drag.
    pub fn scrub_shade(&mut self, val: i32) {
        let v = val.clamp(0, 264);
        self.shade_val = v;
        self.shade_from = v;
        self.shade_to = v;
    }

    /// Directly scrub Notification Center sheet progress (`0..=264`) during 1:1 finger drag.
    pub fn scrub_notif(&mut self, val: i32) {
        let v = val.clamp(0, 264);
        self.notif_val = v;
        self.notif_from = v;
        self.notif_to = v;
    }

    /// Start opening or closing the Control Center sheet smoothly from its current position.
    pub fn set_shade_open(&mut self, open: bool, now_ms: u64) {
        let target = if open { ONE } else { 0 };
        if self.shade_to == target && self.shade_val == target {
            return;
        }
        self.shade_from = self.shade_val;
        self.shade_to = target;
        self.shade_start_ms = now_ms;
        self.shade_dur_ms = if open { 230 } else { 170 };
    }

    /// Start opening or closing the Notification Center sheet smoothly.
    pub fn set_notif_open(&mut self, open: bool, now_ms: u64) {
        let target = if open { ONE } else { 0 };
        if self.notif_to == target && self.notif_val == target {
            return;
        }
        self.notif_from = self.notif_val;
        self.notif_to = target;
        self.notif_start_ms = now_ms;
        self.notif_dur_ms = if open { 230 } else { 170 };
    }

    /// Animate the Lock Screen curtain in (`locked = true`) or sliding up (`locked = false`).
    pub fn set_lock_visible(&mut self, locked: bool, now_ms: u64, instant: bool) {
        let target = if locked { ONE } else { 0 };
        if instant {
            self.lock_from = target;
            self.lock_to = target;
            self.lock_val = target;
            self.lock_start_ms = now_ms;
            return;
        }
        if self.lock_to == target && self.lock_val == target {
            return;
        }
        self.lock_from = self.lock_val;
        self.lock_to = target;
        self.lock_start_ms = now_ms;
        self.lock_dur_ms = if locked { 210 } else { 240 };
    }

    /// Trigger an iOS-style damped horizontal shake for wrong PIN entry (360ms).
    pub fn start_pin_shake(&mut self, now_ms: u64) {
        self.pin_shake_start_ms = now_ms.max(1);
    }

    /// Current horizontal pixel offset (`-14..=+14`) for the wrong-PIN shake animation.
    pub fn pin_shake_dx(&self, now_ms: u64) -> i32 {
        if self.pin_shake_start_ms == 0 {
            return 0;
        }
        let elapsed = now_ms.saturating_sub(self.pin_shake_start_ms);
        if elapsed >= 360 {
            return 0;
        }
        // 6 alternating half-cycles (60ms each) with smooth linear damping
        let phase = (elapsed / 60) as i32;
        let sub = (elapsed % 60) as i32;
        let tri = if sub < 30 { sub } else { 60 - sub }; // 0..30..0
        let amp = (15 - phase * 2).max(2);
        let dir = if phase % 2 == 0 { 1 } else { -1 };
        dir * ((amp * tri) / 30)
    }

    /// Trigger a screen or sub-screen navigation transition.
    pub fn start_transition(&mut self, kind: TransitionKind, now_ms: u64) {
        self.trans_kind = kind;
        self.trans_start_ms = now_ms;
        self.trans_dur_ms = match kind {
            TransitionKind::None => 0,
            TransitionKind::AppOpen => 210,
            TransitionKind::NavPush => 195,
            TransitionKind::NavPop => 185,
        };
        self.trans_val = if kind == TransitionKind::None { ONE } else { 0 };
    }

    /// Kick off kinetic scroll inertia upon finger release.
    pub fn set_scroll_momentum(&mut self, vel_px_per_sample: i32, anchor_x: i32, anchor_y: i32) {
        // Clamp peak velocity to keep scrolling controlled and readable
        let clamped = vel_px_per_sample.clamp(-42, 42);
        if clamped.abs() >= 2 {
            self.scroll_vel_fp = clamped * 16;
            self.scroll_anchor_x = anchor_x;
            self.scroll_anchor_y = anchor_y;
        } else {
            self.scroll_vel_fp = 0;
        }
    }

    /// Immediately stop kinetic scroll (e.g. when the user touches the screen).
    pub fn stop_scroll_momentum(&mut self) {
        self.scroll_vel_fp = 0;
    }

    /// Advance all wall-clock animations. Returns `(is_animating, dt_ms, scroll_delta_px)`.
    pub fn step(&mut self, now_ms: u64, toast_until_ms: u64) -> (bool, u32, i32) {
        let dt_ms = if self.last_tick_ms == 0 {
            16
        } else {
            now_ms.saturating_sub(self.last_tick_ms).clamp(1, 80) as u32
        };
        self.last_tick_ms = now_ms;

        let mut active = false;

        // 1. Control Center sheet slide
        if self.shade_val != self.shade_to {
            let elapsed = now_ms.saturating_sub(self.shade_start_ms) as u32;
            if elapsed >= self.shade_dur_ms || self.shade_dur_ms == 0 {
                self.shade_val = self.shade_to;
            } else {
                let raw_t = ((elapsed * ONE as u32) / self.shade_dur_ms) as i32;
                let eased = if self.shade_to > self.shade_from {
                    ease_out_back(raw_t)
                } else {
                    ease_out_cubic(raw_t)
                };
                self.shade_val = lerp_i32(self.shade_from, self.shade_to, eased).clamp(0, 270);
                active = true;
            }
        }

        // 1b. Notification Center sheet slide
        if self.notif_val != self.notif_to {
            let elapsed = now_ms.saturating_sub(self.notif_start_ms) as u32;
            if elapsed >= self.notif_dur_ms || self.notif_dur_ms == 0 {
                self.notif_val = self.notif_to;
            } else {
                let raw_t = ((elapsed * ONE as u32) / self.notif_dur_ms) as i32;
                let eased = if self.notif_to > self.notif_from {
                    ease_out_back(raw_t)
                } else {
                    ease_out_cubic(raw_t)
                };
                self.notif_val = lerp_i32(self.notif_from, self.notif_to, eased).clamp(0, 270);
                active = true;
            }
        }

        // 1c. Lock Screen curtain slide
        if self.lock_val != self.lock_to {
            let elapsed = now_ms.saturating_sub(self.lock_start_ms) as u32;
            if elapsed >= self.lock_dur_ms || self.lock_dur_ms == 0 {
                self.lock_val = self.lock_to;
            } else {
                let raw_t = ((elapsed * ONE as u32) / self.lock_dur_ms) as i32;
                let eased = ease_out_cubic(raw_t);
                self.lock_val = lerp_i32(self.lock_from, self.lock_to, eased).clamp(0, ONE);
                active = true;
            }
        }

        // 1d. Wrong-PIN horizontal shake
        if self.pin_shake_start_ms != 0 {
            if now_ms.saturating_sub(self.pin_shake_start_ms) < 360 {
                active = true;
            } else {
                self.pin_shake_start_ms = 0;
            }
        }

        // 2. Screen / navigation transition
        if self.trans_kind != TransitionKind::None {
            let elapsed = now_ms.saturating_sub(self.trans_start_ms) as u32;
            if elapsed >= self.trans_dur_ms || self.trans_dur_ms == 0 {
                self.trans_val = ONE;
                self.trans_kind = TransitionKind::None;
            } else {
                let raw_t = ((elapsed * ONE as u32) / self.trans_dur_ms) as i32;
                self.trans_val = ease_out_cubic(raw_t);
                active = true;
            }
        }

        // 3. Toast drop-in (first 220ms) and slide-out (last 200ms)
        if toast_until_ms > now_ms {
            let age = now_ms.saturating_sub(self.toast_start_ms);
            let rem = toast_until_ms.saturating_sub(now_ms);
            if age <= 220 || rem <= 200 {
                active = true;
            }
        }

        // 4. Kinetic scroll momentum (smooth exponential friction)
        let mut scroll_delta = 0i32;
        if self.scroll_vel_fp != 0 {
            // Scale delta by wall-clock dt_ms (baseline 16ms)
            scroll_delta = (self.scroll_vel_fp * dt_ms as i32) / (16 * 16);
            if scroll_delta == 0 {
                scroll_delta = if self.scroll_vel_fp > 0 { 1 } else { -1 };
            }
            // Exponential friction: ~84% per 16ms frame
            let steps = (dt_ms / 16).max(1);
            for _ in 0..steps {
                self.scroll_vel_fp = (self.scroll_vel_fp * 84) / 100;
            }
            if self.scroll_vel_fp.abs() < 12 {
                self.scroll_vel_fp = 0;
            } else {
                active = true;
            }
        }

        (active, dt_ms, scroll_delta)
    }

    /// Current `(offset_x, offset_y)` in pixels for the active screen transition or interactive edge-back drag.
    pub fn transition_offset(&self, width: i32, height: i32) -> (i32, i32) {
        if self.edge_drag_dx > 0 {
            return (self.edge_drag_dx, 0);
        }
        if self.trans_kind == TransitionKind::None || self.trans_val >= ONE {
            return (0, 0);
        }
        let rem = ONE - self.trans_val; // 256 -> 0
        match self.trans_kind {
            TransitionKind::None => (0, 0),
            TransitionKind::AppOpen => {
                let dy = ((height / 14).clamp(24, 44) * rem) >> 8;
                (0, dy)
            }
            TransitionKind::NavPush => {
                let dx = ((width / 3).clamp(110, 280) * rem) >> 8;
                (dx, 0)
            }
            TransitionKind::NavPop => {
                let dx = -(((width / 3).clamp(110, 280) * rem) >> 8);
                (dx, 0)
            }
        }
    }

    /// Current toast progress (`0..=267`): `0` = hidden above screen, `256` = resting position.
    pub fn toast_progress(&self, now_ms: u64, toast_until_ms: u64) -> i32 {
        if toast_until_ms <= now_ms {
            return 0;
        }
        let age = now_ms.saturating_sub(self.toast_start_ms) as i32;
        let rem = toast_until_ms.saturating_sub(now_ms) as i32;
        if age < 210 {
            let t = (age * ONE) / 210;
            ease_out_back(t)
        } else if rem < 180 {
            let t = (rem * ONE) / 180;
            ease_out_cubic(t)
        } else {
            ONE
        }
    }
}
