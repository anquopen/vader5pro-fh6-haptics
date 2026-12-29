//! Telemetry -> four independent motor levels: [left grip, right grip, LT, RT].
//!
//! Design rules:
//! * LT is zero unless enabled, the car is moving (> 2.0 m/s), Brake is pressed AND
//!   front/all wheels show braking slip (lockup or ABS combined slip). LT has its
//!   own ceiling, gamma, min-active floor, attack/release smoothing, slew limiter
//!   and optional ABS pulse.
//! * RT mixes wheelspin (if enabled), redline RPM warning (if enabled), gear-shift
//!   pulse and top-speed wall via `max`, then goes through its own ceiling, gamma,
//!   min-active floor, attack/release smoothing and slew limiter.
//! * Grip motors (L/R) mix per side:
//!     - SurfaceRumble / WheelOnRumbleStrip (if `rumble_enabled`, speed-gated),
//!     - suspension impacts |delta metres| / `impact_full_m` (if `impact_enabled`),
//!     - drift/slip of that side's wheels (if `drift_enabled`), blended between
//!       own side and both sides by `drift_side_balance`.
//!   The mix is shaped by `grip_gamma`/`grip_max` and smoothed by
//!   `grip_attack`/`grip_release`; the top-speed wall may be mixed in by `max`;
//!   the crash envelope is overlaid via `max` without feeding grip smoothing.
//! * IsRaceOn == 0, watchdog expiry and program exit reset every channel immediately.

use crate::config::Config;
use crate::telemetry::{Telemetry, WHEEL_FL, WHEEL_FR, WHEEL_RL, WHEEL_RR};
use std::collections::VecDeque;

pub const CH_LEFT_GRIP: usize = 0;
pub const CH_RIGHT_GRIP: usize = 1;
pub const CH_LEFT_TRIGGER: usize = 2;
pub const CH_RIGHT_TRIGGER: usize = 3;
pub const CHANNELS: usize = 4;

/// Pedal travel above the deadzone that brings its gate to 1.0.
const PEDAL_GATE_SPAN: f32 = 0.25;
/// Upper bound for sanitized slip values (keeps absurd telemetry finite).
const MAX_SLIP_VALUE: f32 = 50.0;
/// Slip-driven effects (triggers and grip drift) are ignored at or below this speed.
pub const MIN_SLIP_SPEED_MPS: f32 = 2.0;
/// SurfaceRumble fades from 0 at `rumble_min_speed` to full strength 6 m/s (21.6 km/h)
/// later. With the default 7.2 km/h (2.0 m/s) start this preserves the calibrated
/// 2.0..8.0 m/s ramp that kills the stuck 0.120 rumble hum at standstill.
const GRIP_RUMBLE_SPEED_SPAN_MPS: f32 = 6.0;
/// Concave response of raw SurfaceRumble before gain/gamma. FH6 calibration:
/// 0.20 -> soft hum, 0.60 -> confident off-road without clipping.
const GRIP_RUMBLE_CURVE: f32 = 0.8;
/// Minimum crash envelope peak at the trigger threshold (50% of crash_grip_max);
/// severity 1.0 (crash_accel >= crash_accel_full) reaches 100%.
const CRASH_MIN_PEAK_FRACTION: f32 = 0.5;
/// Top-speed limiter detection window: speed must stay flat for this long.
const TOP_SPEED_WINDOW_S: f32 = 0.4;
/// Net speed growth over the window that still counts as "speed stopped rising", km/h.
const TOP_SPEED_PLATEAU_KMH: f32 = 1.5;
/// Limiter detection needs the throttle pressed past this normalized threshold.
const LIMITER_MIN_THROTTLE: f32 = 0.80;
/// Limiter detection needs RPM close to the ceiling (fraction of EngineMaxRpm).
const LIMITER_MIN_RPM_RATIO: f32 = 0.80;
/// Multiplier applied to the top-speed signal when pinned at the limiter.
pub const TOP_SPEED_LIMITER_BOOST_FACTOR: f32 = 1.6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TopSpeedTarget {
    Rt,
    Grips,
    Both,
}

impl TopSpeedTarget {
    pub fn from_config(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "grips" => Self::Grips,
            "both" => Self::Both,
            _ => Self::Rt,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Rt => "rt",
            Self::Grips => "grips",
            Self::Both => "both",
        }
    }

    pub fn includes_rt(self) -> bool {
        matches!(self, Self::Rt | Self::Both)
    }

    pub fn includes_grips(self) -> bool {
        matches!(self, Self::Grips | Self::Both)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PulseShape {
    Sine,
    Square,
}

impl PulseShape {
    pub fn from_config(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "square" => Self::Square,
            _ => Self::Sine,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Sine => "sine",
            Self::Square => "square",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct HapticParams {
    pub brake_deadzone: f32,
    pub throttle_deadzone: f32,
    pub slip_deadzone: f32,
    pub lt_slip_full: f32,
    pub rt_slip_full: f32,

    pub lt_enabled: bool,
    pub rt_slip_enabled: bool,
    pub rpm_enabled: bool,

    pub rpm_start_ratio: f32,
    pub rpm_full_ratio: f32,
    pub rpm_rt_max: f32,
    pub rpm_pulse_hz: f32,
    pub rpm_pulse_depth: f32,
    pub rpm_pulse_shape: PulseShape,
    pub rpm_pulse_duty: f32,

    pub shift_pulse_enabled: bool,
    pub shift_pulse_strength: f32,
    pub shift_pulse_ticks: u32,

    pub top_speed_enabled: bool,
    pub top_speed_start_kmh: f32,
    pub top_speed_full_kmh: f32,
    pub top_speed_gain: f32,
    pub top_speed_target: TopSpeedTarget,
    pub top_speed_limiter_boost: bool,

    pub crash_enabled: bool,
    pub crash_accel_threshold: f32,
    pub crash_accel_full: f32,
    pub crash_grip_max: f32,
    pub crash_hold_ticks: u32,
    pub crash_decay_ticks: u32,
    pub crash_impact_threshold: f32,
    pub crash_side_balance: f32,

    pub lt_max: f32,
    pub lt_min_active: f32,
    pub lt_gamma: f32,
    pub lt_attack: f32,
    pub lt_release: f32,
    pub lt_slew_up: f32,
    pub lt_abs_pulse_hz: f32,
    pub lt_abs_pulse_depth: f32,
    pub lt_abs_pulse_shape: PulseShape,
    pub lt_abs_pulse_duty: f32,

    pub rt_max: f32,
    pub rt_min_active: f32,
    pub rt_gamma: f32,
    pub rt_attack: f32,
    pub rt_release: f32,
    pub rt_slew_up: f32,

    pub rumble_enabled: bool,
    pub impact_enabled: bool,
    pub drift_enabled: bool,
    pub rumble_min_speed_mps: f32,
    pub drift_side_balance: f32,

    pub grip_max: f32,
    pub grip_min_active: f32,
    pub grip_gamma: f32,
    pub grip_deadzone: f32,
    pub grip_gain: f32,
    pub grip_rumble_gain: f32,
    pub grip_impact_gain: f32,
    pub impact_full_m: f32,
    pub grip_attack: f32,
    pub grip_release: f32,
    pub grip_slip_deadzone: f32,
    pub grip_slip_full: f32,
    pub grip_slip_gain: f32,

    /// Number of engine ticks corresponding to `spawn_ignore_ms` at `send_rate_hz`.
    pub spawn_ignore_ticks: u32,
    /// Tick rate used for pulse phases, shift pulse and limiter window lengths.
    pub send_rate_hz: f32,
}

impl From<&Config> for HapticParams {
    fn from(c: &Config) -> Self {
        let rate = f64::from(c.send_rate_hz.max(1));
        let shift_ticks = ((c.shift_pulse_ms as f64 * rate / 1000.0).ceil() as u32).min(10_000);
        Self {
            brake_deadzone: c.brake_deadzone,
            throttle_deadzone: c.throttle_deadzone,
            slip_deadzone: c.slip_deadzone,
            lt_slip_full: c.lt_slip_full,
            rt_slip_full: c.rt_slip_full,

            lt_enabled: c.lt_enabled,
            rt_slip_enabled: c.rt_slip_enabled,
            rpm_enabled: c.rpm_enabled,

            rpm_start_ratio: c.rpm_start_ratio,
            rpm_full_ratio: c.rpm_full_ratio,
            rpm_rt_max: f32::from(c.rpm_rt_max),
            rpm_pulse_hz: c.rpm_pulse_hz,
            rpm_pulse_depth: c.rpm_pulse_depth,
            rpm_pulse_shape: PulseShape::from_config(&c.rpm_pulse_shape),
            rpm_pulse_duty: c.rpm_pulse_duty,

            shift_pulse_enabled: c.shift_pulse_enabled,
            shift_pulse_strength: f32::from(c.shift_pulse_strength),
            shift_pulse_ticks: shift_ticks,

            top_speed_enabled: c.top_speed_enabled,
            top_speed_start_kmh: c.top_speed_start_kmh,
            top_speed_full_kmh: c.top_speed_full_kmh,
            top_speed_gain: f32::from(c.top_speed_gain),
            top_speed_target: TopSpeedTarget::from_config(&c.top_speed_target),
            top_speed_limiter_boost: c.top_speed_limiter_boost,

            crash_enabled: c.crash_enabled,
            crash_accel_threshold: c.crash_accel_threshold,
            crash_accel_full: c.crash_accel_full,
            crash_grip_max: f32::from(c.crash_grip_max),
            crash_hold_ticks: crash_envelope_ticks(c).0,
            crash_decay_ticks: crash_envelope_ticks(c).1,
            crash_impact_threshold: c.crash_impact_threshold,
            crash_side_balance: c.crash_side_balance,

            lt_max: f32::from(c.lt_max),
            lt_min_active: f32::from(c.lt_min_active),
            lt_gamma: c.lt_gamma,
            lt_attack: c.lt_attack,
            lt_release: c.lt_release,
            lt_slew_up: c.lt_slew_up,
            lt_abs_pulse_hz: c.lt_abs_pulse_hz,
            lt_abs_pulse_depth: c.lt_abs_pulse_depth,
            lt_abs_pulse_shape: PulseShape::from_config(&c.lt_abs_pulse_shape),
            lt_abs_pulse_duty: c.lt_abs_pulse_duty,

            rt_max: f32::from(c.rt_max),
            rt_min_active: f32::from(c.rt_min_active),
            rt_gamma: c.rt_gamma,
            rt_attack: c.rt_attack,
            rt_release: c.rt_release,
            rt_slew_up: c.rt_slew_up,

            rumble_enabled: c.rumble_enabled,
            impact_enabled: c.impact_enabled,
            drift_enabled: c.drift_enabled,
            rumble_min_speed_mps: c.rumble_min_speed_kmh / 3.6,
            drift_side_balance: c.drift_side_balance,

            grip_max: f32::from(c.grip_max),
            grip_min_active: f32::from(c.grip_min_active),
            grip_gamma: c.grip_gamma,
            grip_deadzone: c.grip_deadzone,
            grip_gain: c.grip_gain,
            grip_rumble_gain: c.grip_rumble_gain,
            grip_impact_gain: c.grip_impact_gain,
            impact_full_m: c.impact_full_m,
            grip_attack: c.grip_attack,
            grip_release: c.grip_release,
            grip_slip_deadzone: c.grip_slip_deadzone,
            grip_slip_full: c.grip_slip_full,
            grip_slip_gain: c.grip_slip_gain,

            spawn_ignore_ticks: (c.spawn_ignore_ms as f64 * rate / 1000.0).ceil() as u32,
            send_rate_hz: c.send_rate_hz.max(1) as f32,
        }
    }
}

/// Crash envelope timing in engine ticks (same formula as `HapticParams`):
/// `hold_ticks` is at least 1 (the trigger tick itself holds the peak),
/// `decay_ticks` may be 0 for instant release after hold.
pub fn crash_envelope_ticks(config: &Config) -> (u32, u32) {
    let rate = f64::from(config.send_rate_hz.max(1));
    let hold = ((config.crash_hold_ms as f64 * rate / 1000.0).ceil() as u32).max(1);
    let decay = (config.crash_decay_ms as f64 * rate / 1000.0).ceil() as u32;
    (hold, decay)
}

/// Stateful estimator for the crash diagnostic value:
/// `max(hypot(Ax, Az), |Ay - Ay_prev|, (speed_prev - speed_now) / dt)`.
/// Speed drop is only used for valid `TimestampMS` deltas (1..=250 ms) and only
/// when speed decreases. Shared by the haptics detector, `[status]` and `--dump-udp`.
#[derive(Debug, Default, Clone, Copy)]
pub struct CrashAccelEstimator {
    prev_ay: Option<f32>,
    prev_speed_ms: Option<f32>,
    prev_timestamp_ms: Option<u32>,
}

impl CrashAccelEstimator {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Feeds one packet and returns its `crash_accel` (m/s²). Not race-on resets history.
    pub fn update(&mut self, t: &Telemetry) -> f32 {
        if !t.is_race_on {
            self.reset();
            return 0.0;
        }

        let ax = finite(t.acceleration[0]);
        let ay = finite(t.acceleration[1]);
        let az = finite(t.acceleration[2]);
        let speed = finite(t.speed_ms).max(0.0);
        let horizontal = ax.hypot(az);
        let vertical = self.prev_ay.map(|prev| (ay - prev).abs()).unwrap_or(0.0);
        let mut crash_accel = horizontal.max(vertical);

        if let (Some(prev_speed), Some(prev_ts)) = (self.prev_speed_ms, self.prev_timestamp_ms) {
            let dt_ms = t.timestamp_ms.wrapping_sub(prev_ts);
            if (1..=250).contains(&dt_ms) {
                let speed_drop = (prev_speed - speed).max(0.0) / (dt_ms as f32 / 1000.0);
                crash_accel = crash_accel.max(speed_drop);
            }
        }

        self.prev_ay = Some(ay);
        self.prev_speed_ms = Some(speed);
        self.prev_timestamp_ms = Some(t.timestamp_ms);
        crash_accel
    }
}

#[derive(Debug, Clone, Copy)]
struct CrashObservation {
    crash_accel: f32,
    impact_m: f32,
    ax: f32,
    horizontal: f32,
}

#[derive(Debug, Default)]
struct CrashDetector {
    accel: CrashAccelEstimator,
    prev_susp_m: Option<[f32; 4]>,
}

impl CrashDetector {
    fn reset(&mut self) {
        *self = Self::default();
    }

    fn observe(&mut self, t: &Telemetry) -> Option<CrashObservation> {
        if !t.is_race_on {
            self.reset();
            return None;
        }

        let crash_accel = self.accel.update(t);
        let susp = sanitize_susp_m(t.suspension_travel_m);
        let mut impact_m = 0.0f32;
        if let (Some(prev), Some(now)) = (self.prev_susp_m, susp) {
            for wheel in 0..4 {
                impact_m = impact_m.max((now[wheel] - prev[wheel]).abs());
            }
        }
        self.prev_susp_m = susp;

        let ax = finite(t.acceleration[0]);
        let az = finite(t.acceleration[2]);
        Some(CrashObservation {
            crash_accel,
            impact_m,
            ax,
            horizontal: ax.hypot(az),
        })
    }
}

#[derive(Debug, Default, Clone, Copy)]
struct CrashEnvelope {
    hold_left: u32,
    decay_left: u32,
    decay_total: u32,
    decay_step: u32,
    left_peak: f32,
    right_peak: f32,
    left_now: f32,
    right_now: f32,
}

impl CrashEnvelope {
    fn reset(&mut self) {
        *self = Self::default();
    }

    /// Starts/restarts the envelope. The trigger tick itself is the first hold tick
    /// at the peak, so hold_ms is fully honoured without an extra tick delay.
    fn trigger(&mut self, left: f32, right: f32, p: &HapticParams) {
        let left = left.max(self.left_now).clamp(0.0, p.crash_grip_max);
        let right = right.max(self.right_now).clamp(0.0, p.crash_grip_max);
        self.left_peak = left;
        self.right_peak = right;
        self.hold_left = p.crash_hold_ticks.saturating_sub(1);
        self.decay_total = p.crash_decay_ticks.max(1);
        self.decay_left = p.crash_decay_ticks;
        self.decay_step = 0;
        self.left_now = left;
        self.right_now = right;
    }

    /// Advances the envelope on a tick without a new trigger.
    fn advance(&mut self) {
        if self.hold_left > 0 {
            self.hold_left -= 1;
            self.left_now = self.left_peak;
            self.right_now = self.right_peak;
        } else if self.decay_left > 0 {
            self.decay_step += 1;
            self.decay_left -= 1;
            let factor = (1.0 - self.decay_step as f32 / self.decay_total as f32).clamp(0.0, 1.0);
            self.left_now = self.left_peak * factor;
            self.right_now = self.right_peak * factor;
        } else {
            self.left_now = 0.0;
            self.right_now = 0.0;
        }
    }
}

/// Per-packet raw inputs accumulated between two output ticks, so short
/// suspension impacts, slip/rumble spikes and trigger peaks arriving at the
/// game's frame rate (60/144 Hz) are not lost at the 30 Hz output rate.
#[derive(Debug, Default, Clone, Copy)]
struct PendingPeaks {
    has_samples: bool,
    /// Gated SurfaceRumble signal per side (deadzone, curve and speed gate applied).
    rumble: [f32; 2],
    /// Suspension delta in metres per side, normalized to the 60 Hz reference frame.
    impact: [f32; 2],
    /// Own-side drift slip response 0..1 per side.
    grip_slip_own: [f32; 2],
    /// Brake gate * slip response (0..1) for LT.
    lt_raw: f32,
    /// Throttle gate * slip response (0..1) for RT.
    rt_raw: f32,
}

impl PendingPeaks {
    fn reset(&mut self) {
        *self = Self::default();
    }
}

pub struct HapticsEngine {
    params: HapticParams,
    /// Smoothed output in output units for all four channels.
    smoothed: [f32; CHANNELS],
    prev_susp_m: Option<[f32; 4]>,
    output: [u8; CHANNELS],
    /// Whether the previous processed frame was IsRaceOn=1.
    race_was_on: bool,
    /// Remaining ticks in which suspension impacts are ignored after 0 -> 1.
    impact_ignore_ticks_left: u32,
    /// Ticks since reset, used for pulse phases and limiter windows.
    tick_index: u64,
    /// Crash detector fed by `observe_packet` on every valid UDP frame.
    crash_detector: CrashDetector,
    /// Strongest pending crash candidate since the last tick.
    pending_crash: Option<[f32; 2]>,
    /// Peaks latched from UDP packets received since the last output tick.
    pending_peaks: PendingPeaks,
    /// Previous suspension sample/timestamp seen by `observe_packet` (per-packet impact delta).
    prev_packet_susp_m: Option<[f32; 4]>,
    prev_packet_ts_ms: Option<u32>,
    /// Hold/decay envelope for the crash grip overlay (L, R).
    crash_envelope: CrashEnvelope,
    /// Number of applied crash triggers since engine creation (diagnostics/tests).
    crash_trigger_count: u64,
    /// Previous tick's gear for the upshift pulse (None after reset).
    prev_gear: Option<u8>,
    /// Remaining ticks of the one-shot gear shift pulse.
    shift_pulse_left: u32,
    /// Level of the shift pulse applied on the current tick.
    shift_pulse_now: f32,
    /// Recent (tick, speed km/h) samples for top-speed limiter plateau detection.
    top_speed_hist: VecDeque<(u64, f32)>,
}

impl HapticsEngine {
    pub fn from_config(config: &Config) -> Self {
        Self::new(HapticParams::from(config))
    }

    pub fn new(params: HapticParams) -> Self {
        Self {
            params,
            smoothed: [0.0; CHANNELS],
            prev_susp_m: None,
            output: [0; CHANNELS],
            race_was_on: false,
            impact_ignore_ticks_left: 0,
            tick_index: 0,
            crash_detector: CrashDetector::default(),
            pending_crash: None,
            pending_peaks: PendingPeaks::default(),
            prev_packet_susp_m: None,
            prev_packet_ts_ms: None,
            crash_envelope: CrashEnvelope::default(),
            crash_trigger_count: 0,
            prev_gear: None,
            shift_pulse_left: 0,
            shift_pulse_now: 0.0,
            top_speed_hist: VecDeque::new(),
        }
    }

    /// Replaces tuning parameters and clears all smoothing/history state.
    pub fn set_config(&mut self, config: &Config) {
        self.params = HapticParams::from(config);
        self.reset();
    }

    /// Clears smoothing and suspension/crash history, returning to 0,0,0,0.
    /// The next IsRaceOn=1 frame is treated as a fresh 0 -> 1 spawn.
    pub fn reset(&mut self) {
        self.smoothed = [0.0; CHANNELS];
        self.prev_susp_m = None;
        self.output = [0; CHANNELS];
        self.race_was_on = false;
        self.impact_ignore_ticks_left = 0;
        self.tick_index = 0;
        self.crash_detector.reset();
        self.pending_crash = None;
        self.pending_peaks.reset();
        self.prev_packet_susp_m = None;
        self.prev_packet_ts_ms = None;
        self.crash_envelope.reset();
        self.prev_gear = None;
        self.shift_pulse_left = 0;
        self.shift_pulse_now = 0.0;
        self.top_speed_hist.clear();
    }

    #[cfg(test)]
    pub fn output(&self) -> [u8; CHANNELS] {
        self.output
    }

    /// Number of crash envelopes triggered since the engine was created.
    pub fn crash_trigger_count(&self) -> u64 {
        self.crash_trigger_count
    }

    /// Single-tick test helper: observes the frame and advances one output tick.
    /// Production code calls `observe_packet` for every UDP frame and `tick` at
    /// `send_rate_hz`, so short crash spikes arriving between ticks are latched
    /// and never lost.
    #[cfg(test)]
    pub fn update(&mut self, telemetry: &Telemetry) -> [u8; CHANNELS] {
        self.observe_packet(telemetry);
        self.tick(telemetry)
    }

    /// Feeds one telemetry packet into the crash detector and latches short
    /// slip/rumble/impact/trigger peaks for the next output tick. Call for every
    /// valid UDP frame (FH6 sends at ~60 Hz while output ticks are 30 Hz by default).
    /// Crash triggers and suspension impacts during the spawn blackout after
    /// IsRaceOn 0 -> 1 are ignored, while detector/suspension history is still
    /// updated so no stale delta accumulates.
    pub fn observe_packet(&mut self, telemetry: &Telemetry) {
        if !telemetry.is_race_on {
            self.crash_detector.reset();
            self.pending_crash = None;
            self.pending_peaks.reset();
            self.prev_packet_susp_m = None;
            self.prev_packet_ts_ms = None;
            return;
        }

        // `race_was_on == false` means the first race tick has not run yet:
        // that is the start of the same spawn blackout window.
        let blackout = !self.race_was_on || self.impact_ignore_ticks_left > 0;

        let Some(observation) = self.crash_detector.observe(telemetry) else {
            return;
        };

        // Latch per-packet peaks for the next output tick.
        let mut packet = packet_peaks(&self.params, telemetry);
        packet.has_samples = true;
        let susp = sanitize_susp_m(telemetry.suspension_travel_m);
        if let (Some(prev), Some(now), Some(prev_ts)) =
            (self.prev_packet_susp_m, susp, self.prev_packet_ts_ms)
        {
            let dt_ms = telemetry.timestamp_ms.wrapping_sub(prev_ts);
            let scale = if telemetry.timestamp_ms == 0 && prev_ts == 0 {
                // Tests/offline frames without timestamps: raw per-frame delta.
                Some(1.0)
            } else if (1..=200).contains(&dt_ms) {
                // Normalize the suspension speed (delta / dt) to the 60 Hz reference.
                Some((1000.0 / 60.0) / dt_ms as f32)
            } else {
                // Same timestamp or a pause/teleport gap: ignore the delta.
                None
            };
            if let Some(scale) = scale {
                for wheel in 0..4 {
                    let delta = (now[wheel] - prev[wheel]).abs() * scale;
                    let side = if wheel == WHEEL_FL || wheel == WHEEL_RL {
                        0
                    } else {
                        1
                    };
                    packet.impact[side] = packet.impact[side].max(delta);
                }
            }
        }
        self.prev_packet_susp_m = susp;
        self.prev_packet_ts_ms = Some(telemetry.timestamp_ms);
        if blackout {
            packet.impact = [0.0; 2];
        }
        let target = &mut self.pending_peaks;
        target.has_samples = true;
        for side in 0..2 {
            target.rumble[side] = target.rumble[side].max(packet.rumble[side]);
            target.impact[side] = target.impact[side].max(packet.impact[side]);
            target.grip_slip_own[side] = target.grip_slip_own[side].max(packet.grip_slip_own[side]);
        }
        target.lt_raw = target.lt_raw.max(packet.lt_raw);
        target.rt_raw = target.rt_raw.max(packet.rt_raw);

        if blackout {
            return;
        }

        if let Some([left, right]) = self.crash_candidate(&observation) {
            match self.pending_crash.as_mut() {
                Some(pending) => {
                    pending[0] = pending[0].max(left);
                    pending[1] = pending[1].max(right);
                }
                None => self.pending_crash = Some([left, right]),
            }
        }
    }

    /// Advances one output tick at `send_rate_hz`: normal grip smoothing, crash
    /// envelope hold/decay, RT sources (wheelspin/redline/shift/top speed) and
    /// independent LT/RT smoothing.
    /// The crash overlay is mixed into L/R via `max` only; normal smoothing state
    /// is never fed by crash values.
    pub fn tick(&mut self, telemetry: &Telemetry) -> [u8; CHANNELS] {
        if !telemetry.is_race_on {
            self.reset();
            return self.output;
        }

        // IsRaceOn 0 -> 1: spawn or track restart. Start the spawn blackout and
        // forget the previous suspension sample so the first delta cannot jolt.
        if !self.race_was_on {
            self.race_was_on = true;
            self.prev_susp_m = None;
            self.impact_ignore_ticks_left = self.params.spawn_ignore_ticks;
            self.pending_crash = None;
            self.crash_envelope.reset();
            self.prev_gear = None;
            self.shift_pulse_left = 0;
            self.shift_pulse_now = 0.0;
            self.top_speed_hist.clear();
        }
        let ignore_impact = self.impact_ignore_ticks_left > 0;
        if ignore_impact {
            self.impact_ignore_ticks_left -= 1;
        }

        let pending = std::mem::take(&mut self.pending_peaks);
        let from_pending = pending.has_samples;
        let raw = self.raw_intensity(telemetry, ignore_impact, &pending, from_pending);
        self.tick_index = self.tick_index.wrapping_add(1);
        self.update_shift_pulse(telemetry);
        let top_speed_level = self.top_speed_level(telemetry);
        let shift_level = self.take_shift_pulse_level();
        let p = &self.params;

        // Tuning coefficients are defined per 30 Hz reference tick; scale them
        // to the actual output rate so 30 Hz and 60 Hz behave the same.
        let dt_s = (1.0 / p.send_rate_hz.max(1.0)).clamp(0.0, 0.2);
        let factor = (dt_s * 30.0).max(0.0);
        let grip_attack = effective_alpha(p.grip_attack, factor);
        let grip_release = effective_alpha(p.grip_release, factor);
        let lt_attack = effective_alpha(p.lt_attack, factor);
        let lt_release = effective_alpha(p.lt_release, factor);
        let rt_attack = effective_alpha(p.rt_attack, factor);
        let rt_release = effective_alpha(p.rt_release, factor);
        let lt_slew = effective_slew(p.lt_slew_up, factor);
        let rt_slew = effective_slew(p.rt_slew_up, factor);

        // --- Crash envelope: trigger tick holds the peak, then hold ticks, then decay.
        if let Some([left, right]) = self.pending_crash.take() {
            if !ignore_impact && p.crash_enabled {
                self.crash_envelope.trigger(left, right, p);
                self.crash_trigger_count = self.crash_trigger_count.wrapping_add(1);
            }
        } else {
            self.crash_envelope.advance();
        }
        let crash_left = if p.crash_enabled {
            self.crash_envelope
                .left_now
                .round()
                .clamp(0.0, p.crash_grip_max)
                .min(255.0) as u8
        } else {
            0
        };
        let crash_right = if p.crash_enabled {
            self.crash_envelope
                .right_now
                .round()
                .clamp(0.0, p.crash_grip_max)
                .min(255.0) as u8
        } else {
            0
        };

        // --- Grips: asymmetric attack/release smoothing for the normal mix, then
        // continuous top-speed wall and crash overlays via max. Neither overlay feeds
        // grip smoothing, and top-speed level is already smooth in speed (smoothstep),
        // so it never snaps at grip_min_active.
        let grip_min_active = p.grip_min_active.min(p.grip_max);
        let top_grip = if p.top_speed_target.includes_grips() {
            top_speed_level.round().clamp(0.0, p.grip_max).min(255.0) as u8
        } else {
            0
        };
        for side in 0..2 {
            let ch = CH_LEFT_GRIP + side;
            let normal_target = shape(raw[ch], p.grip_gamma, p.grip_max, grip_min_active);
            let value = smooth_channel(
                self.smoothed[ch],
                normal_target,
                grip_attack,
                grip_release,
                grip_min_active,
                None,
            );
            self.smoothed[ch] = value;
            let normal = value.round().clamp(0.0, p.grip_max).min(255.0) as u8;
            self.output[ch] =
                normal
                    .max(top_grip)
                    .max(if side == 0 { crash_left } else { crash_right });
        }

        // --- LT: own ceiling/curve/floor and own smoothing + optional ABS pulse.
        let lt_min = p.lt_min_active.min(p.lt_max);
        let raw_lt = if p.lt_enabled {
            raw[CH_LEFT_TRIGGER]
        } else {
            0.0
        };
        let mut lt_target = shape(raw_lt, p.lt_gamma, p.lt_max, lt_min);
        if lt_target > 0.0 {
            lt_target *= pulse_factor(
                self.tick_index,
                p.send_rate_hz,
                p.lt_abs_pulse_hz,
                p.lt_abs_pulse_depth,
                p.lt_abs_pulse_shape,
                p.lt_abs_pulse_duty,
            );
        }
        let value = smooth_channel(
            self.smoothed[CH_LEFT_TRIGGER],
            lt_target,
            lt_attack,
            lt_release,
            lt_min,
            lt_slew,
        );
        self.smoothed[CH_LEFT_TRIGGER] = value;
        self.output[CH_LEFT_TRIGGER] = value.round().clamp(0.0, p.lt_max).min(255.0) as u8;

        // --- RT: wheelspin (switchable), redline (switchable), shift pulse and
        // top-speed wall mixed with max (never sum), then RT's own smoothing.
        let rt_min = p.rt_min_active.min(p.rt_max);
        let raw_rt = if p.rt_slip_enabled {
            raw[CH_RIGHT_TRIGGER]
        } else {
            0.0
        };
        let wheelspin_rt = shape(raw_rt, p.rt_gamma, p.rt_max, rt_min);
        let redline_rt = if p.rpm_enabled {
            self.redline_rt_target(telemetry)
        } else {
            0.0
        };
        let top_rt = if p.top_speed_target.includes_rt() {
            top_speed_level
        } else {
            0.0
        };
        let rt_target = wheelspin_rt
            .max(redline_rt)
            .max(top_rt)
            .clamp(0.0, p.rt_max);
        let value = smooth_channel(
            self.smoothed[CH_RIGHT_TRIGGER],
            rt_target,
            rt_attack,
            rt_release,
            rt_min,
            rt_slew,
        );
        self.smoothed[CH_RIGHT_TRIGGER] = value;
        let normal_rt = value.round().clamp(0.0, p.rt_max).min(255.0) as u8;
        // The shift kick is an overlay after smoothing/rt_max, like crash on L/R:
        // it never pollutes `smoothed[RT]` and may exceed `rt_max` (up to 255).
        let shift_rt = if p.shift_pulse_enabled {
            shift_level.round().clamp(0.0, 255.0) as u8
        } else {
            0
        };
        self.output[CH_RIGHT_TRIGGER] = normal_rt.max(shift_rt);

        self.output
    }

    /// Detects an upshift under throttle and arms the one-shot RT pulse.
    /// Only forward gears 1..=10 participate: gear 0 (reverse) clears history,
    /// while 11+ (neutral / shift in progress) is ignored without touching it.
    /// The first forward gear after reset/spawn only records the gear.
    fn update_shift_pulse(&mut self, t: &Telemetry) {
        let p = &self.params;
        let throttle = sanitize01(t.throttle);
        let speed_ok = finite(t.speed_ms) > MIN_SLIP_SPEED_MPS;
        let mut now = 0.0;
        match forward_gear(t.gear) {
            Some(g) => {
                if let Some(prev) = self.prev_gear.replace(g) {
                    if p.shift_pulse_enabled
                        && p.shift_pulse_ticks > 0
                        && p.shift_pulse_strength > 0.0
                        && g > prev
                        && throttle > p.throttle_deadzone
                        && speed_ok
                    {
                        self.shift_pulse_left = p.shift_pulse_ticks;
                        now = p.shift_pulse_strength.clamp(0.0, 255.0);
                        self.shift_pulse_left = self.shift_pulse_left.saturating_sub(1);
                    }
                }
            }
            None => {
                if t.gear == 0 {
                    self.prev_gear = None;
                }
            }
        }
        self.shift_pulse_now = now;
    }

    fn take_shift_pulse_level(&mut self) -> f32 {
        if self.shift_pulse_now > 0.0 {
            let now = self.shift_pulse_now;
            self.shift_pulse_now = 0.0;
            return now;
        }
        if self.shift_pulse_left == 0 {
            return 0.0;
        }
        self.shift_pulse_left -= 1;
        self.params.shift_pulse_strength.clamp(0.0, 255.0)
    }

    /// Top-speed wall: smoothstep from `top_speed_start_kmh` to `top_speed_full_kmh`
    /// times `top_speed_gain`, optionally boosted when the car is pinned at the
    /// limiter (top gear approximated by high RPM, full throttle, flat speed).
    fn top_speed_level(&mut self, t: &Telemetry) -> f32 {
        let p = &self.params;
        let tick = self.tick_index;
        let kmh = t.speed_kmh();
        let window_ticks = ((p.send_rate_hz * TOP_SPEED_WINDOW_S).ceil() as u64).max(2);

        self.top_speed_hist.push_back((tick, kmh));
        while self.top_speed_hist.len() > 1 {
            let Some(&(old_tick, _)) = self.top_speed_hist.front() else {
                break;
            };
            if tick.saturating_sub(old_tick) > window_ticks {
                self.top_speed_hist.pop_front();
            } else {
                break;
            }
        }

        if !p.top_speed_enabled || p.top_speed_gain <= 0.0 {
            return 0.0;
        }
        let full = p.top_speed_full_kmh.max(p.top_speed_start_kmh + 0.001);
        let signal = smoothstep(p.top_speed_start_kmh, full, kmh);
        if signal <= 0.0 {
            return 0.0;
        }
        let mut level = signal * p.top_speed_gain;

        if p.top_speed_limiter_boost && forward_gear(t.gear).is_some() {
            let throttle = sanitize01(t.throttle);
            let ratio = t.rpm_ratio();
            if throttle > LIMITER_MIN_THROTTLE
                && ratio >= LIMITER_MIN_RPM_RATIO
                && kmh >= p.top_speed_start_kmh
            {
                if let Some(&(old_tick, old_kmh)) = self.top_speed_hist.front() {
                    let span = tick.saturating_sub(old_tick);
                    let flat = span >= window_ticks.saturating_sub(1)
                        && (kmh - old_kmh) <= TOP_SPEED_PLATEAU_KMH;
                    if flat {
                        level *= TOP_SPEED_LIMITER_BOOST_FACTOR;
                    }
                }
            }
        }
        level
    }

    /// Converts a crash observation into side-specific peak levels (0..crash_grip_max).
    /// A threshold crossing starts at 50% of the ceiling; crash_accel >= crash_accel_full
    /// (or a suspension jump >= 2x crash_impact_threshold) reaches 100%.
    fn crash_candidate(&self, obs: &CrashObservation) -> Option<[f32; 2]> {
        let p = &self.params;
        if !p.crash_enabled || p.crash_grip_max <= 0.0 {
            return None;
        }

        let accel_trigger = obs.crash_accel > p.crash_accel_threshold;
        let impact_trigger =
            p.crash_impact_threshold > 0.0 && obs.impact_m > p.crash_impact_threshold;
        if !accel_trigger && !impact_trigger {
            return None;
        }

        let accel_span = (p.crash_accel_full - p.crash_accel_threshold).max(0.001);
        let accel_severity = if accel_trigger {
            ((obs.crash_accel - p.crash_accel_threshold) / accel_span).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let impact_severity = if impact_trigger {
            ((obs.impact_m - p.crash_impact_threshold) / p.crash_impact_threshold.max(0.001))
                .clamp(0.0, 1.0)
        } else {
            0.0
        };
        let severity = accel_severity.max(impact_severity);
        let peak = p.crash_grip_max
            * (CRASH_MIN_PEAK_FRACTION + (1.0 - CRASH_MIN_PEAK_FRACTION) * severity);

        // Positive AccelerationX is treated as an impact on the left side -> L stronger.
        // A frontal hit (Ax ~ 0 or Az-dominant) leaves L and R equal.
        let lateral = if obs.horizontal > 1.0 {
            (obs.ax / obs.horizontal).clamp(-1.0, 1.0)
        } else {
            0.0
        };
        let balance = p.crash_side_balance.clamp(0.0, 1.0);
        let left = (peak * (1.0 + balance * lateral)).clamp(0.0, p.crash_grip_max);
        let right = (peak * (1.0 - balance * lateral)).clamp(0.0, p.crash_grip_max);
        Some([left, right])
    }

    /// Redline / shift-light warning for RT: smooth rise from `rpm_start_ratio`
    /// to `rpm_full_ratio` with ceiling `rpm_rt_max`. Active only on a moving
    /// forward gear with throttle held; reverse/neutral/coasting/standstill and
    /// invalid EngineMaxRpm (<= 500) yield strict zero. Never touches L/R/LT.
    fn redline_rt_target(&self, t: &Telemetry) -> f32 {
        let p = &self.params;
        if !p.rpm_enabled || p.rpm_rt_max <= 0.0 || forward_gear(t.gear).is_none() {
            return 0.0;
        }
        if finite(t.speed_ms) <= MIN_SLIP_SPEED_MPS {
            return 0.0;
        }
        let throttle = sanitize01(t.throttle);
        if throttle <= p.throttle_deadzone {
            return 0.0;
        }

        let ratio = t.rpm_ratio();
        if ratio <= p.rpm_start_ratio {
            return 0.0;
        }
        let ramp = smoothstep(p.rpm_start_ratio, p.rpm_full_ratio, ratio);
        if ramp <= 0.0 {
            return 0.0;
        }

        let mut out = ramp * p.rpm_rt_max;
        out *= pulse_factor(
            self.tick_index,
            p.send_rate_hz,
            p.rpm_pulse_hz,
            p.rpm_pulse_depth,
            p.rpm_pulse_shape,
            p.rpm_pulse_duty,
        );
        out.clamp(0.0, p.rpm_rt_max)
    }

    fn raw_intensity(
        &mut self,
        t: &Telemetry,
        ignore_impact: bool,
        pending: &PendingPeaks,
        from_pending: bool,
    ) -> [f32; CHANNELS] {
        let mut raw = [0.0f32; CHANNELS];
        let p = &self.params;
        // Direct `tick()` calls without `observe_packet` compute fresh per-frame
        // values; production ticks use the peaks latched since the previous tick.
        let fresh;
        let peaks = if from_pending {
            pending
        } else {
            fresh = packet_peaks(p, t);
            &fresh
        };

        // --- Grips: SurfaceRumble + suspension impacts + drift slip, independently per side.
        let current_susp = sanitize_susp_m(t.suspension_travel_m);
        let mut impact = [0.0f32; 2];

        if !ignore_impact && p.impact_enabled {
            if from_pending {
                for side in 0..2 {
                    // Normalized so 1.0 == impact_full_m.
                    impact[side] = (peaks.impact[side] / p.impact_full_m.max(1e-6)).max(0.0);
                }
            } else if let (Some(prev), Some(now)) = (self.prev_susp_m, current_susp) {
                for wheel in 0..4 {
                    let delta = (now[wheel] - prev[wheel]).abs();
                    let side = if wheel == WHEEL_FL || wheel == WHEEL_RL {
                        0
                    } else {
                        1
                    };
                    // Normalized so 1.0 == impact_full_m.
                    impact[side] = impact[side].max(delta / p.impact_full_m.max(1e-6));
                }
            }
        }
        // Keep the current sample during the blackout too, so the first allowed frame
        // after the spawn window compares against the previous frame rather than an old spawn pose.
        // A corrupt frame clears history, so the next good frame cannot create a fake jolt.
        self.prev_susp_m = current_susp;

        let slip_own = peaks.grip_slip_own;
        let slip_common = slip_own[0].max(slip_own[1]);
        let drift_balance = p.drift_side_balance.clamp(0.0, 1.0);

        for side in 0..2 {
            // Raw FH6 SurfaceRumble gated at grip_deadzone, then a gentle concave curve
            // and the speed gate (sticky 0.120 at standstill must be silent).
            let rumble_signal = if p.rumble_enabled {
                peaks.rumble[side]
            } else {
                0.0
            };

            // Impact signal: normalized delta is gated at grip_deadzone and soft-kneed to 1.0.
            let impact_signal = if p.impact_enabled {
                smoothstep(p.grip_deadzone, 1.0, impact[side])
            } else {
                0.0
            };

            // Drift/slip signal blended between this side and the common (both sides)
            // signal: balance 0 = symmetric, balance 1 = strictly per side.
            let slip_signal = if p.drift_enabled {
                drift_balance * slip_own[side] + (1.0 - drift_balance) * slip_common
            } else {
                0.0
            };

            raw[CH_LEFT_GRIP + side] = (p.grip_gain
                * (p.grip_rumble_gain * rumble_signal
                    + p.grip_impact_gain * impact_signal
                    + p.grip_slip_gain * slip_signal))
                .clamp(0.0, 1.0);
        }

        // Triggers use braking/traction slip only while the car is actually moving
        // (speed gate already applied per packet in `packet_peaks`).
        raw[CH_LEFT_TRIGGER] = peaks.lt_raw;
        raw[CH_RIGHT_TRIGGER] = peaks.rt_raw;

        raw
    }
}

/// Forward gears 1..=10 are the only gears used by redline/shift logic.
/// Gear 0 is reverse, while 11+ is neutral / a shift in progress in FH6.
fn forward_gear(gear: u8) -> Option<u8> {
    (1..=10).contains(&gear).then_some(gear)
}

/// Scales a 30 Hz-reference attack/release coefficient to the actual tick duration.
fn effective_alpha(a: f32, factor: f32) -> f32 {
    if a <= 0.0 {
        0.0
    } else if a >= 1.0 {
        1.0
    } else if factor == 1.0 {
        a
    } else {
        (1.0 - (1.0 - a).powf(factor)).clamp(0.0, 1.0)
    }
}

/// Scales a 30 Hz-reference per-tick slew limit; >= 254.99 means unlimited.
fn effective_slew(limit: f32, factor: f32) -> Option<f32> {
    if limit >= 254.99 {
        None
    } else {
        Some(limit * factor)
    }
}

/// Pulse ("jackhammer") modulation factor for ABS on LT and redline on RT.
/// `depth`: 0.0 = steady, 0.35 = legacy 65..100%, 1.0 = full 0..100% swing.
/// `shape`: Sine uses the power wave `0.5 + 0.5*sin(...)`; Square turns the
/// motor fully on for `duty` of each period and fully off for the rest.
/// The first tick (tick_index == 1) always starts at the peak.
fn pulse_factor(
    tick_index: u64,
    send_rate_hz: f32,
    hz: f32,
    depth: f32,
    shape: PulseShape,
    duty: f32,
) -> f32 {
    if hz <= 1e-6 || depth <= 1e-6 {
        return 1.0;
    }
    let depth = depth.clamp(0.0, 1.0);
    let wave = match shape {
        PulseShape::Sine => {
            let time_s = tick_index as f32 / send_rate_hz.max(1.0);
            0.5 + 0.5 * (time_s * std::f32::consts::TAU * hz).sin()
        }
        PulseShape::Square => {
            let phase =
                (tick_index.saturating_sub(1) as f32 / send_rate_hz.max(1.0) * hz).rem_euclid(1.0);
            if phase < duty.clamp(0.10, 0.90) - 1e-5 {
                1.0
            } else {
                0.0
            }
        }
    };
    ((1.0 - depth) + depth * wave).clamp(0.0, 1.0)
}

/// Extracts the raw per-packet inputs of one telemetry frame (suspension impact
/// is added separately because it needs the previous packet sample/timestamp).
fn packet_peaks(p: &HapticParams, t: &Telemetry) -> PendingPeaks {
    let mut peaks = PendingPeaks::default();
    let speed = finite(t.speed_ms).max(0.0);
    // Slip-based effects need real forward motion; at standstill / 1 km/h they are muted.
    let speed_ok = speed > MIN_SLIP_SPEED_MPS;
    // Sticky FH6 SurfaceRumble at 0.120 is muted at standstill and fades in
    // rumble_min_speed .. +6 m/s (default 2.0 .. 8.0 m/s = 7.2 .. 28.8 km/h).
    let rumble_speed_gate = smoothstep(
        p.rumble_min_speed_mps,
        p.rumble_min_speed_mps + GRIP_RUMBLE_SPEED_SPAN_MPS,
        speed,
    );

    let sides = [(WHEEL_FL, WHEEL_RL), (WHEEL_FR, WHEEL_RR)];
    let slip_span = (p.grip_slip_full - p.grip_slip_deadzone).max(0.05);
    for (side, (a, b)) in sides.into_iter().enumerate() {
        let rumble = sanitize01(t.surface_rumble[a])
            .max(sanitize01(t.surface_rumble[b]))
            .max(sanitize01(t.wheel_on_rumble_strip[a]))
            .max(sanitize01(t.wheel_on_rumble_strip[b]));
        peaks.rumble[side] = if p.rumble_enabled && rumble > p.grip_deadzone {
            rumble.powf(GRIP_RUMBLE_CURVE) * rumble_speed_gate
        } else {
            0.0
        };

        if speed_ok && p.drift_enabled {
            let slip = sanitize_abs(t.tire_slip_ratio[a])
                .max(sanitize_abs(t.tire_slip_ratio[b]))
                .max(sanitize_abs(t.tire_combined_slip[a]))
                .max(sanitize_abs(t.tire_combined_slip[b]));
            peaks.grip_slip_own[side] = ((slip - p.grip_slip_deadzone) / slip_span).clamp(0.0, 1.0);
        }
    }

    if !speed_ok {
        return peaks;
    }

    // LT: brake gate AND braking slip. Positive rear wheelspin is ignored.
    let brake = sanitize01(t.brake);
    let brake_gate = pedal_gate(brake, p.brake_deadzone);
    if brake_gate > 0.0 {
        let mut lockup = 0.0f32;
        for &slip in &t.tire_slip_ratio {
            // TireSlipRatio is negative when the wheel is slower than the car.
            lockup = lockup.max((-sanitize_slip(slip)).max(0.0));
        }
        // ABS / cornering load shows up as combined slip on the front axle.
        let front_combined = sanitize_abs(t.tire_combined_slip[WHEEL_FL])
            .max(sanitize_abs(t.tire_combined_slip[WHEEL_FR]));
        let brake_slip = lockup.max(front_combined);
        let slip_response = smoothstep(p.slip_deadzone, p.lt_slip_full, brake_slip);
        peaks.lt_raw = brake_gate * slip_response;
    }

    // RT: throttle gate AND traction slip on driven wheels (all wheels if unknown).
    let throttle = sanitize01(t.throttle);
    let throttle_gate = pedal_gate(throttle, p.throttle_deadzone);
    if throttle_gate > 0.0 {
        let driven: &[usize] = match t.drivetrain {
            0 => &[WHEEL_FL, WHEEL_FR],                     // FWD
            1 => &[WHEEL_RL, WHEEL_RR],                     // RWD
            _ => &[WHEEL_FL, WHEEL_FR, WHEEL_RL, WHEEL_RR], // AWD / unknown
        };
        let mut traction_slip = 0.0f32;
        for &wheel in driven {
            // Only positive slip ratio is wheelspin; negative values are lockup.
            let wheelspin = sanitize_slip(t.tire_slip_ratio[wheel]).max(0.0);
            let combined = sanitize_abs(t.tire_combined_slip[wheel]);
            traction_slip = traction_slip.max(wheelspin).max(combined);
        }
        let slip_response = smoothstep(p.slip_deadzone, p.rt_slip_full, traction_slip);
        peaks.rt_raw = throttle_gate * slip_response;
    }

    peaks
}

/// Asymmetric EMA smoother with a minimum-active floor.
///
/// * Rising toward a higher target: move `attack` of the remaining gap. When
///   `slew_up` is `Some(limit)`, the rise per tick is capped at `limit` units.
///   If the first step would stay below `min_active`, start at the active floor
///   (still capped by the slew limit) so the motor can actually start.
/// * Falling toward a lower target/zero: move `release` of the gap. Once the
///   value drops below `min_active`, snap to zero.
fn smooth_channel(
    prev: f32,
    target: f32,
    attack: f32,
    release: f32,
    min_active: f32,
    slew_up: Option<f32>,
) -> f32 {
    if target > prev {
        let mut step = (target - prev) * attack;
        let max_step = match slew_up {
            Some(limit) => {
                step = step.min(limit);
                limit
            }
            None => f32::INFINITY,
        };
        let mut value = prev + step;

        // A positive target must produce a real starting level, not hang forever
        // below min_active because of a small EMA step. Never exceed target, floor or slew.
        let start_floor = min_active.min(target).min(prev + max_step);
        if value < start_floor {
            value = start_floor;
        }
        value.min(target)
    } else if target < prev {
        let value = prev + (target - prev) * release;
        if value < min_active {
            0.0
        } else {
            value
        }
    } else {
        prev
    }
}

/// raw (0..1) -> gamma curve -> 0..max, with the min_active floor.
fn shape(raw: f32, gamma: f32, max: f32, min_active: f32) -> f32 {
    if raw <= 0.0 || max <= 0.0 {
        return 0.0;
    }
    let shaped = raw.clamp(0.0, 1.0).powf(gamma) * max;
    if shaped < min_active {
        0.0
    } else {
        shaped
    }
}

fn pedal_gate(value: f32, deadzone: f32) -> f32 {
    smoothstep(deadzone, (deadzone + PEDAL_GATE_SPAN).min(1.0), value)
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    if x <= edge0 {
        return 0.0;
    }
    if x >= edge1 {
        return 1.0;
    }
    if edge1 <= edge0 {
        return 1.0;
    }
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn finite(v: f32) -> f32 {
    if v.is_finite() {
        v
    } else {
        0.0
    }
}

fn sanitize01(v: f32) -> f32 {
    finite(v).clamp(0.0, 1.0)
}

fn sanitize_abs(v: f32) -> f32 {
    finite(v).abs().min(MAX_SLIP_VALUE)
}

fn sanitize_slip(v: f32) -> f32 {
    finite(v).clamp(-MAX_SLIP_VALUE, MAX_SLIP_VALUE)
}

fn sanitize_susp_m(v: [f32; 4]) -> Option<[f32; 4]> {
    let mut out = [0.0f32; 4];
    for (i, &x) in v.iter().enumerate() {
        if !x.is_finite() {
            return None;
        }
        out[i] = x.clamp(-5.0, 5.0);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Explicit fast-response baseline used by the older math/calibration tests so
    /// they test formulas rather than the current Default preset tuning.
    fn baseline_config() -> Config {
        let mut c = Config::default();
        // Pin the pre-review formula baseline explicitly so engine math tests do
        // not depend on the current Default preset values.
        c.lt_slip_full = 6.0;
        c.rt_slip_full = 12.0;
        c.lt_gamma = 1.3;
        c.rt_gamma = 1.3;
        c.rt_max = 80;
        c.rt_min_active = 8;
        c.rpm_start_ratio = 0.86;
        c.rpm_full_ratio = 0.95;
        c.rpm_rt_max = 55;
        c.rpm_pulse_hz = 0.0;
        c.rpm_pulse_depth = 0.35;
        c.rpm_pulse_shape = "sine".to_string();
        c.rpm_pulse_duty = 0.50;
        c.shift_pulse_enabled = false;
        c.shift_pulse_strength = 45;
        c.shift_pulse_ms = 65;
        c.lt_attack = 1.0;
        c.lt_release = 1.0;
        c.lt_slew_up = 255.0;
        c.lt_abs_pulse_hz = 0.0;
        c.lt_abs_pulse_depth = 0.35;
        c.lt_abs_pulse_shape = "sine".to_string();
        c.lt_abs_pulse_duty = 0.50;
        c.rt_attack = 1.0;
        c.rt_release = 1.0;
        c.rt_slew_up = 255.0;
        c.grip_gain = 1.2;
        c.grip_rumble_gain = 1.0;
        c.grip_impact_gain = 1.0;
        c.grip_attack = 0.30;
        c.grip_release = 0.12;
        c.crash_side_balance = 0.5;
        c.sanitized()
    }

    fn engine() -> HapticsEngine {
        HapticsEngine::from_config(&baseline_config())
    }

    fn engine_with(edit: impl FnOnce(&mut Config)) -> HapticsEngine {
        let mut c = baseline_config();
        edit(&mut c);
        HapticsEngine::from_config(&c.sanitized())
    }

    /// Smooth cruising: light throttle, no brake, small slips, speed above the gate.
    fn steady_driving() -> Telemetry {
        Telemetry {
            is_race_on: true,
            drivetrain: 1,
            throttle: 0.45,
            brake: 0.0,
            speed_ms: 30.0,
            suspension_travel: [0.4; 4],
            suspension_travel_m: [0.055; 4],
            tire_slip_ratio: [0.01, -0.01, 0.012, -0.012],
            tire_combined_slip: [0.025, 0.025, 0.03, 0.03],
            tire_slip_angle: [0.01, -0.01, 0.01, -0.01],
            ..Telemetry::default()
        }
    }

    /// Hard braking with ABS-like front slip between the deadzone and lt_slip_full.
    fn braking_abs() -> Telemetry {
        let mut t = steady_driving();
        t.throttle = 0.0;
        t.brake = 0.95;
        t.tire_slip_ratio = [-3.0, -2.8, -0.10, -0.10];
        t.tire_combined_slip = [4.5, 4.3, 0.12, 0.12];
        t.surface_rumble = [0.0; 4];
        t
    }

    /// Braking slip at/past lt_slip_full: raw LT request = 1.0, target = lt_max.
    fn braking_full_slip() -> Telemetry {
        let mut t = braking_abs();
        t.tire_slip_ratio = [-8.0, -8.0, -0.10, -0.10];
        t.tire_combined_slip = [8.0, 8.0, 0.10, 0.10];
        t
    }

    /// RWD wheelspin well above rt_slip_full: raw RT request = 1.0, target = rt_max.
    fn wheelspin() -> Telemetry {
        let mut t = steady_driving();
        t.drivetrain = 1; // RWD
        t.throttle = 0.95;
        t.brake = 0.0;
        t.tire_slip_ratio = [0.02, 0.02, 13.0, 12.5];
        t.tire_combined_slip = [0.04, 0.04, 14.0, 13.5];
        t
    }

    /// Wheelspin with throttle lifted and all slip gone (raw RT target = 0).
    fn coast_no_slip() -> Telemetry {
        let mut t = steady_driving();
        t.throttle = 0.0;
        t.brake = 0.0;
        t
    }

    #[test]
    fn steady_driving_keeps_every_channel_strictly_zero() {
        let mut e = engine();
        let mut t = steady_driving();
        for i in 0..300 {
            // Real calm-asphalt values stay far below trigger/grip slip deadzones.
            t.tire_slip_ratio = [0.25, -0.20, 0.30, -0.18];
            t.tire_combined_slip = [0.30, 0.23, 0.40, 0.28];
            t.steer = 0.3;
            let out = e.update(&t);
            assert_eq!(out, [0, 0, 0, 0], "frame {i}");
        }
    }

    #[test]
    fn menu_or_pause_zeroes_all_channels_immediately() {
        let mut e = engine();
        for _ in 0..100 {
            assert!(e.update(&braking_abs())[CH_LEFT_TRIGGER] > 0);
        }
        for _ in 0..100 {
            assert!(e.update(&wheelspin())[CH_RIGHT_TRIGGER] > 0);
        }

        // IsRaceOn == 0: even a hostile packet with huge slip/rumble must be ignored.
        let mut menu = braking_full_slip();
        menu.is_race_on = false;
        menu.throttle = 1.0;
        menu.surface_rumble = [1.0; 4];
        menu.suspension_travel_m = [0.5, 0.0, 0.5, 0.0];
        menu.tire_slip_ratio = [30.0; 4];
        menu.tire_combined_slip = [30.0; 4];
        assert_eq!(e.update(&menu), [0, 0, 0, 0]);
        assert_eq!(e.output(), [0, 0, 0, 0]);
    }

    #[test]
    fn braking_abs_drives_lt_only_at_lt_ceiling() {
        let mut e = engine();
        let mut max_out = [0u8; CHANNELS];
        for _ in 0..80 {
            let out = e.update(&braking_abs());
            for ch in 0..CHANNELS {
                max_out[ch] = max_out[ch].max(out[ch]);
            }
            assert_eq!(
                out[CH_RIGHT_TRIGGER], 0,
                "RT must stay silent under braking"
            );
        }
        assert!(
            max_out[CH_LEFT_TRIGGER] >= 60 && max_out[CH_LEFT_TRIGGER] <= 95,
            "LT was {:?}",
            max_out
        );
        // Front braking slip above grip_slip_deadzone may now add a modest grip scrub too;
        // it must never approach the grip ceiling for a 4.5 combined-slip stop.
        assert!(max_out[CH_LEFT_GRIP] < 80, "L grip {:?}", max_out);
        assert!(max_out[CH_RIGHT_GRIP] < 80, "R grip {:?}", max_out);
    }

    #[test]
    fn brake_without_slip_does_not_move_lt() {
        let mut e = engine();
        let mut t = coast_no_slip();
        t.brake = 0.8;
        // Calm-asphalt-like slip: below the 0.85 deadzone.
        t.tire_slip_ratio = [-0.4, -0.4, -0.2, -0.2];
        t.tire_combined_slip = [0.5, 0.5, 0.4, 0.4];
        for _ in 0..60 {
            assert_eq!(e.update(&t)[CH_LEFT_TRIGGER], 0);
        }
    }

    #[test]
    fn trigger_attack_and_release_are_asymmetric_and_release_reaches_zero() {
        // No slew limit: isolates the explicit LT 0.35 attack / 0.12 release coefficients.
        let mut e = engine_with(|c| {
            c.lt_attack = 0.35;
            c.lt_release = 0.12;
            c.lt_slew_up = 255.0;
        });
        let hard = braking_full_slip(); // raw = 1.0 -> target = lt_max = 95

        // 95 * 0.35 = 33.25 -> 33 after rounding.
        let first = e.update(&hard)[CH_LEFT_TRIGGER];
        assert_eq!(first, 33, "attack coefficient is not 0.35 of the gap");

        for _ in 0..100 {
            e.update(&hard);
        }
        assert_eq!(e.update(&hard)[CH_LEFT_TRIGGER], 95);

        // target drops to 0, release = 0.12 -> 95 * 0.88 = 83.6 -> 84 after one tick.
        let release_1 = e.update(&coast_no_slip())[CH_LEFT_TRIGGER];
        assert_eq!(release_1, 84, "release coefficient is not 0.12 of the gap");
        assert!(95 - release_1 < first, "release must be slower than attack");

        let mut ticks = 1;
        let mut value = release_1;
        while value > 0 && ticks < 100 {
            value = e.update(&coast_no_slip())[CH_LEFT_TRIGGER];
            ticks += 1;
        }
        assert_eq!(value, 0, "released trigger must reach strict zero");
        assert!((10..=40).contains(&ticks), "release took {ticks} ticks");
    }

    #[test]
    fn trigger_slew_limiter_caps_rise_per_tick() {
        // attack=1.0 would jump 0 -> 95, but slew_up=14 must spread it over 7 ticks.
        let mut e = engine_with(|c| {
            c.lt_attack = 1.0;
            c.lt_release = 1.0;
            c.lt_slew_up = 14.0;
        });
        let hard = braking_full_slip();
        let mut seen = Vec::new();
        let mut prev = 0i32;
        for _ in 0..8 {
            let out = e.update(&hard)[CH_LEFT_TRIGGER];
            assert!(out as i32 - prev <= 14, "slew exceeded: {prev} -> {out}");
            assert!(out as i32 >= prev);
            seen.push(out);
            prev = out as i32;
        }
        assert_eq!(seen, vec![14, 28, 42, 56, 70, 84, 95, 95]);

        // release=1.0 returns to zero after the brake is released.
        assert_eq!(e.update(&coast_no_slip())[CH_LEFT_TRIGGER], 0);
    }

    #[test]
    fn abs_oscillation_does_not_machine_gun_the_trigger() {
        // High slip / no slip alternating every single tick, like aggressive ABS or TCR cut.
        // Smoothing is opt-in per channel now, so enable it on LT explicitly.
        let mut e = engine_with(|c| {
            c.lt_attack = 0.35;
            c.lt_release = 0.12;
            c.lt_slew_up = 14.0;
        });
        let high = braking_full_slip(); // target 95
        let mut low = coast_no_slip();
        low.brake = 0.95;
        low.tire_slip_ratio = [-0.2, -0.2, 0.0, 0.0];
        low.tire_combined_slip = [0.3, 0.3, 0.0, 0.0]; // brake pressed, slip below deadzone -> target 0

        let mut prev = 0i32;
        let mut max_out = 0i32;
        let mut min_after_start = 255i32;
        for tick in 0..30 {
            let out = if tick % 2 == 0 { &high } else { &low };
            let value = e.update(out)[CH_LEFT_TRIGGER] as i32;
            assert!(
                (value - prev).abs() <= 14,
                "tick {tick}: jump {prev} -> {value}"
            );
            assert!(
                value >= 8,
                "tick {tick}: trigger fell below min_active: {value}"
            );
            if tick > 0 {
                min_after_start = min_after_start.min(value);
            }
            max_out = max_out.max(value);
            prev = value;
        }
        assert!(min_after_start >= 8, "min after start = {min_after_start}");
        assert!(
            max_out < 95,
            "oscillation must not pin the trigger at max: {max_out}"
        );
    }

    #[test]
    fn wheelspin_drives_rt_at_rt_ceiling_and_grips_from_slip() {
        let mut e = engine();
        let mut max_out = [0u8; CHANNELS];
        for _ in 0..80 {
            let out = e.update(&wheelspin());
            for ch in 0..CHANNELS {
                max_out[ch] = max_out[ch].max(out[ch]);
            }
            assert_eq!(out[CH_LEFT_TRIGGER], 0);
        }
        assert!(
            max_out[CH_RIGHT_TRIGGER] >= 70 && max_out[CH_RIGHT_TRIGGER] <= 80,
            "RT was {:?}",
            max_out
        );
        // New drift-slip feedback: spinning rear tyres also feed both grips through the slip mix.
        assert!(
            max_out[CH_LEFT_GRIP] > 40 && max_out[CH_RIGHT_GRIP] > 40,
            "grips should feel wheelspin slip: {:?}",
            max_out
        );
    }

    #[test]
    fn wheelspin_release_decays_smoothly_to_zero() {
        let mut e = engine_with(|c| c.rt_release = 0.12);
        for _ in 0..100 {
            e.update(&wheelspin());
        }
        assert_eq!(e.update(&wheelspin())[CH_RIGHT_TRIGGER], 80);

        let first = e.update(&coast_no_slip())[CH_RIGHT_TRIGGER];
        assert!(first > 0 && first < 80, "RT must not snap to zero: {first}");

        let mut ticks = 1;
        let mut value = first;
        while value > 0 && ticks < 100 {
            value = e.update(&coast_no_slip())[CH_RIGHT_TRIGGER];
            ticks += 1;
        }
        assert_eq!(value, 0);
        assert!(ticks > 10, "release was too abrupt: {ticks} ticks");
        assert_eq!(e.update(&coast_no_slip())[CH_RIGHT_TRIGGER], 0);
    }

    #[test]
    fn throttle_without_slip_does_not_move_rt() {
        let mut e = engine();
        let mut t = steady_driving();
        t.throttle = 1.0;
        t.tire_slip_ratio = [0.02, 0.02, 0.4, 0.4];
        t.tire_combined_slip = [0.04, 0.04, 0.6, 0.6]; // below 0.85 deadzone
        for _ in 0..60 {
            assert_eq!(e.update(&t)[CH_RIGHT_TRIGGER], 0);
        }
    }

    #[test]
    fn drivetrain_selects_driven_wheels_for_rt() {
        // RWD: front wheelspin-like slip must not move RT.
        let mut rwd = engine();
        let mut t = wheelspin();
        t.drivetrain = 1;
        t.tire_slip_ratio = [10.0, 10.0, 0.01, 0.01];
        t.tire_combined_slip = [10.0, 10.0, 0.02, 0.02];
        for _ in 0..60 {
            assert_eq!(rwd.update(&t)[CH_RIGHT_TRIGGER], 0);
        }

        // FWD: the same front slip (8..10) now drives RT, but not past rt_max=80.
        let mut fwd = engine();
        t.drivetrain = 0;
        let mut max_rt = 0;
        for _ in 0..60 {
            max_rt = max_rt.max(fwd.update(&t)[CH_RIGHT_TRIGGER]);
        }
        assert!(max_rt > 50 && max_rt <= 80, "FWD RT={max_rt}");

        // AWD: rear wheelspin past rt_slip_full is enough.
        let mut awd = engine();
        t.drivetrain = 2;
        t.tire_slip_ratio = [0.01, 0.01, 13.0, 13.0];
        t.tire_combined_slip = [0.02, 0.02, 14.0, 14.0];
        let mut max_rt = 0;
        for _ in 0..60 {
            max_rt = max_rt.max(awd.update(&t)[CH_RIGHT_TRIGGER]);
        }
        assert!(max_rt >= 70 && max_rt <= 80, "AWD RT={max_rt}");
    }

    #[test]
    fn rwd_rear_lockup_does_not_count_as_wheelspin() {
        let mut e = engine();
        let mut t = steady_driving();
        t.throttle = 0.8;
        t.brake = 0.0;
        t.tire_slip_ratio = [0.0, 0.0, -4.0, -4.0]; // lockup, not spin
        t.tire_combined_slip = [0.0, 0.0, 0.04, 0.04]; // below slip_deadzone
        for _ in 0..30 {
            assert_eq!(e.update(&t)[CH_RIGHT_TRIGGER], 0);
        }
    }

    #[test]
    fn speed_gate_blocks_trigger_slip_and_grip_drift_below_2_mps() {
        // Full braking + big drift slip, but speed == 2.0 (gate is strictly > 2.0).
        let mut at_gate = braking_full_slip();
        at_gate.speed_ms = 2.0;
        at_gate.tire_combined_slip[WHEEL_RL] = 30.0;
        at_gate.tire_combined_slip[WHEEL_RR] = 30.0;
        at_gate.tire_slip_ratio[WHEEL_RL] = 30.0;
        at_gate.tire_slip_ratio[WHEEL_RR] = 30.0;

        let mut e = engine();
        for _ in 0..80 {
            assert_eq!(e.update(&at_gate), [0, 0, 0, 0]);
        }

        // Wheelspin just at the gate is muted too.
        let mut spin_at_gate = wheelspin();
        spin_at_gate.speed_ms = 2.0;
        let mut e_spin = engine();
        for _ in 0..80 {
            assert_eq!(e_spin.update(&spin_at_gate)[CH_RIGHT_TRIGGER], 0);
        }

        // Just above 2.0 m/s everything starts working.
        let mut moving = at_gate.clone();
        moving.speed_ms = 2.01;
        let mut e_move = engine();
        let mut max_out = [0u8; CHANNELS];
        for _ in 0..80 {
            let out = e_move.update(&moving);
            for ch in 0..CHANNELS {
                max_out[ch] = max_out[ch].max(out[ch]);
            }
        }
        assert!(max_out[CH_LEFT_TRIGGER] > 60, "LT={:?}", max_out);
        assert!(max_out[CH_LEFT_GRIP] > 25, "L={:?}", max_out);
        assert!(max_out[CH_RIGHT_GRIP] > 25, "R={:?}", max_out);

        let mut spin_moving = spin_at_gate.clone();
        spin_moving.speed_ms = 2.01;
        let mut e_spin_move = engine();
        let mut max_rt = 0;
        for _ in 0..80 {
            max_rt = max_rt.max(e_spin_move.update(&spin_moving)[CH_RIGHT_TRIGGER]);
        }
        assert!(max_rt > 50, "RT={max_rt}");
    }

    #[test]
    fn drift_slip_drives_grips_by_side_and_scales_with_real_fh6_values() {
        // Left wheels sliding (combined slip 12), throttle released, SurfaceRumble = 0.
        let mut t = coast_no_slip();
        t.speed_ms = 25.0;
        t.tire_slip_ratio = [12.0, 0.02, 12.0, 0.02];
        t.tire_combined_slip = [12.0, 0.03, 12.0, 0.03];

        // Default balance 0.65 still clearly favors the sliding side while letting
        // a soft echo through to the opposite grip (the old strict split is balance 1.0).
        let mut e = engine();
        for _ in 0..12 {
            e.update(&t);
        }
        let out = e.update(&t);
        assert!(
            (125..=160).contains(&out[CH_LEFT_GRIP]),
            "left drift grip {}",
            out[CH_LEFT_GRIP]
        );
        assert!(
            (25..=55).contains(&out[CH_RIGHT_GRIP]),
            "right drift bleed {}",
            out[CH_RIGHT_GRIP]
        );
        assert_eq!(out[CH_LEFT_TRIGGER], 0);
        assert_eq!(out[CH_RIGHT_TRIGGER], 0);

        // Mirror: right wheels sliding.
        t.tire_slip_ratio = [0.01, 0.02, 0.01, 12.0];
        t.tire_combined_slip = [0.03, 0.03, 0.03, 12.0];
        let mut e = engine();
        for _ in 0..12 {
            e.update(&t);
        }
        let out = e.update(&t);
        assert!(
            (25..=55).contains(&out[CH_LEFT_GRIP]),
            "left drift bleed {}",
            out[CH_LEFT_GRIP]
        );
        assert!(
            (125..=160).contains(&out[CH_RIGHT_GRIP]),
            "right drift grip {}",
            out[CH_RIGHT_GRIP]
        );

        // Balance 1.0 restores the strict side split; balance 0.0 is symmetric.
        let level_with_balance = |balance: f32, right_slip: bool| -> (u8, u8) {
            let mut e = engine_with(|c| c.drift_side_balance = balance);
            let mut t = coast_no_slip();
            t.speed_ms = 25.0;
            if right_slip {
                t.tire_slip_ratio = [0.01, 0.02, 0.01, 12.0];
                t.tire_combined_slip = [0.03, 0.03, 0.03, 12.0];
            } else {
                t.tire_slip_ratio = [12.0, 0.02, 12.0, 0.02];
                t.tire_combined_slip = [12.0, 0.03, 12.0, 0.03];
            }
            for _ in 0..30 {
                e.update(&t);
            }
            let out = e.update(&t);
            (out[CH_LEFT_GRIP], out[CH_RIGHT_GRIP])
        };
        let (l, r) = level_with_balance(1.0, false);
        assert!(l >= 140 && r == 0, "balance 1.0 left only: L={l} R={r}");
        let (l, r) = level_with_balance(1.0, true);
        assert!(r >= 140 && l == 0, "balance 1.0 right only: L={l} R={r}");
        let (l0, r0) = level_with_balance(0.0, false);
        assert_eq!(l0, r0, "balance 0.0 must be symmetric");
        assert!(l0 >= 140);
        let (l_mid, r_mid) = level_with_balance(0.65, false);
        assert!(
            l_mid > r_mid && r_mid > 0,
            "balance 0.65: L={l_mid} R={r_mid}"
        );

        // New light-drift defaults: straight-line 0.34..0.78 stays zero; 4 is felt,
        // 8 is lively, 16+ reaches grip_max.
        let level_for = |slip: f32| -> u8 {
            let mut e = engine();
            let mut t = coast_no_slip();
            t.speed_ms = 25.0;
            t.tire_combined_slip = [slip; 4];
            t.tire_slip_ratio = [slip; 4];
            for _ in 0..100 {
                e.update(&t);
            }
            e.update(&t)[CH_LEFT_GRIP]
        };
        assert_eq!(level_for(0.34), 0);
        assert_eq!(level_for(0.78), 0);
        let slip_2 = level_for(2.0);
        let slip_4 = level_for(4.0);
        let slip_8 = level_for(8.0);
        let slip_16 = level_for(16.0);
        assert_eq!(slip_2, 0, "slip 2.0 alone is still below min_active=22");
        assert!((26..=36).contains(&slip_4), "slip 4 -> {slip_4}");
        assert!((78..=92).contains(&slip_8), "slip 8 -> {slip_8}");
        assert!((195..=210).contains(&slip_16), "slip 16 -> {slip_16}");
        assert!(slip_4 < slip_8 && slip_8 < slip_16);
        // Below grip_slip_deadzone=1.1 there is no drift feedback.
        assert_eq!(level_for(1.0), 0);
    }

    #[test]
    fn rumble_drives_grips_independently_at_grip_ceiling() {
        let mut e = engine();
        let mut t = coast_no_slip();
        t.surface_rumble = [0.8, 0.8, 0.8, 0.8];
        t.wheel_on_rumble_strip = [1.0, 1.0, 1.0, 1.0];
        let mut max_out = [0u8; CHANNELS];
        for _ in 0..80 {
            let out = e.update(&t);
            for ch in 0..CHANNELS {
                max_out[ch] = max_out[ch].max(out[ch]);
            }
            assert_eq!(out[CH_LEFT_TRIGGER], 0);
            assert_eq!(out[CH_RIGHT_TRIGGER], 0);
        }
        assert!(max_out[CH_LEFT_GRIP] > 150, "grips {:?}", max_out);
        assert!(max_out[CH_RIGHT_GRIP] > 150, "grips {:?}", max_out);
        assert!(max_out[CH_LEFT_GRIP] <= 210, "grips {:?}", max_out);
        assert!(max_out[CH_RIGHT_GRIP] <= 210, "grips {:?}", max_out);

        // Only left wheels on a rumble strip -> right grip stays zero.
        let mut left = engine();
        let mut t = coast_no_slip();
        t.surface_rumble = [0.9, 0.0, 0.9, 0.0];
        t.wheel_on_rumble_strip = [1.0, 0.0, 1.0, 0.0];
        for _ in 0..80 {
            assert_eq!(left.update(&t)[CH_RIGHT_GRIP], 0);
        }
        let out = left.update(&t);
        assert!(out[CH_LEFT_GRIP] > 150, "left grip {}", out[CH_LEFT_GRIP]);
        assert_eq!(out[CH_RIGHT_GRIP], 0);
    }

    #[test]
    fn grip_defaults_match_real_fh6_calibration() {
        // 1) Calm asphalt ripple 0.0014..0.0043 m stays strictly 0.
        let mut e = engine();
        let mut t = coast_no_slip();
        for i in 0..120 {
            // 0.0014 m and 0.0043 m alternating around 0.055 m.
            t.suspension_travel_m = if i % 2 == 0 { [0.055; 4] } else { [0.0593; 4] };
            let out = e.update(&t);
            assert_eq!(out[CH_LEFT_GRIP], 0, "ripple frame {i}");
            assert_eq!(out[CH_RIGHT_GRIP], 0, "ripple frame {i}");
            assert_eq!(out[CH_LEFT_TRIGGER], 0);
            assert_eq!(out[CH_RIGHT_TRIGGER], 0);
        }

        // 2) Rumble strip 0.200 -> soft hum (~56).
        let mut e = engine();
        let mut t = coast_no_slip();
        t.surface_rumble = [0.20; 4];
        for _ in 0..80 {
            e.update(&t);
        }
        let out = e.update(&t);
        assert!(
            (52..=60).contains(&out[CH_LEFT_GRIP]),
            "rumble 0.20 -> {:?}",
            out
        );
        assert_eq!(out[CH_LEFT_GRIP], out[CH_RIGHT_GRIP]);

        // 3) Rumble 0.600 alone -> confident ~160, below grip_max=210 (no clipping).
        let mut e = engine();
        let mut t = coast_no_slip();
        t.surface_rumble = [0.60; 4];
        for _ in 0..80 {
            e.update(&t);
        }
        let out = e.update(&t);
        assert!(
            (154..=166).contains(&out[CH_LEFT_GRIP]),
            "rumble 0.60 -> {:?}",
            out
        );
        assert!(out[CH_LEFT_GRIP] < 210);

        // 4) Off-road rumble 0.600 + 1.5 cm bumps -> dense, above rumble-only, never clipping.
        let mut e = engine();
        let mut t = coast_no_slip();
        t.surface_rumble = [0.60; 4];
        let mut max_level = 0u8;
        let mut at_ceiling = 0u32;
        for i in 0..120 {
            t.suspension_travel_m = if i % 2 == 0 { [0.055; 4] } else { [0.070; 4] };
            let out = e.update(&t);
            max_level = max_level.max(out[CH_LEFT_GRIP]);
            if out[CH_LEFT_GRIP] == 210 {
                at_ceiling += 1;
            }
        }
        assert!(
            (165..210).contains(&max_level),
            "offroad 0.60 + 1.5 cm -> {max_level}"
        );
        assert_eq!(at_ceiling, 0, "offroad must not sit at the 210 ceiling");
    }

    #[test]
    fn sticky_surface_rumble_is_gated_at_standstill_and_ramps_2_to_8_mps() {
        // Real FH6 bug: Speed=0, SurfaceRumble stuck at 0.120 -> grips must stay 0.
        let mut e = engine();
        let mut t = coast_no_slip();
        t.speed_ms = 0.0;
        for i in 0..80 {
            // 0.120 reported by FH6; also prove even 0.600 cannot hum at a standstill.
            t.surface_rumble = if i < 40 { [0.120; 4] } else { [0.600; 4] };
            let out = e.update(&t);
            assert_eq!(out[CH_LEFT_GRIP], 0, "standstill frame {i}");
            assert_eq!(out[CH_RIGHT_GRIP], 0, "standstill frame {i}");
        }

        let level_at_speed = |speed: f32, rumble: f32| -> u8 {
            let mut e = engine();
            let mut t = coast_no_slip();
            t.speed_ms = speed;
            t.surface_rumble = [rumble; 4];
            for _ in 0..100 {
                e.update(&t);
            }
            e.update(&t)[CH_LEFT_GRIP]
        };

        // Speed gate: <= 2.0 m/s -> 0, smooth ramp 2..8 m/s, full strength from 8 m/s.
        assert_eq!(level_at_speed(0.0, 0.120), 0);
        assert_eq!(level_at_speed(2.0, 0.600), 0);
        let at_5 = level_at_speed(5.0, 0.600);
        let at_8 = level_at_speed(8.0, 0.600);
        let at_15 = level_at_speed(15.0, 0.600);
        assert!((62..=78).contains(&at_5), "5 m/s -> {at_5}");
        assert!((154..=166).contains(&at_8), "8 m/s -> {at_8}");
        assert_eq!(at_8, at_15);
        // Rumble strip 0.120 at real speed gives a soft hum, not zero and not 210.
        let strip_120 = level_at_speed(15.0, 0.120);
        assert!(
            (28..=40).contains(&strip_120),
            "0.12 at speed -> {strip_120}"
        );
    }

    #[test]
    fn spawn_ignores_impacts_for_first_half_second_after_race_on() {
        let mut e = engine();
        // 0.5 s at the default 30 Hz = 15 engine ticks.
        assert_eq!(e.params.spawn_ignore_ticks, 15);
        let mut cfg60 = Config::default();
        cfg60.send_rate_hz = 60;
        assert_eq!(
            HapticsEngine::from_config(&cfg60).params.spawn_ignore_ticks,
            30
        );

        // Start from menu so the next race-on frame is a real IsRaceOn 0 -> 1 transition.
        let mut menu = coast_no_slip();
        menu.is_race_on = false;
        assert_eq!(e.update(&menu), [0, 0, 0, 0]);

        let mut t = coast_no_slip();
        // Fake 0.06 m spawn/restart jolt every frame during the first 0.5 s.
        for tick in 0..e.params.spawn_ignore_ticks {
            t.suspension_travel_m = if tick % 2 == 0 {
                [0.055; 4]
            } else {
                [0.115; 4]
            };
            let out = e.update(&t);
            assert_eq!(
                out,
                [0, 0, 0, 0],
                "spawn impact must be ignored at tick {tick}"
            );
        }

        // Tick 16 (after 0.5 s): the previous ignored frame was 0.055, so +0.06 m is a real impact.
        t.suspension_travel_m = [0.115; 4];
        let out = e.update(&t);
        assert!(out[CH_LEFT_GRIP] > 0, "impact after blackout: {out:?}");
        assert!(out[CH_RIGHT_GRIP] > 0, "impact after blackout: {out:?}");

        // A new 0 -> 1 transition (track restart) starts a fresh 0.5 s blackout.
        assert_eq!(e.update(&menu), [0, 0, 0, 0]);
        for tick in 0..e.params.spawn_ignore_ticks {
            t.suspension_travel_m = if tick % 2 == 0 {
                [0.055; 4]
            } else {
                [0.115; 4]
            };
            assert_eq!(e.update(&t), [0, 0, 0, 0], "restart blackout tick {tick}");
        }
        t.suspension_travel_m = [0.115; 4];
        let out = e.update(&t);
        assert!(
            out[CH_RIGHT_GRIP] > 0,
            "impact after restart blackout: {out:?}"
        );
    }

    #[test]
    fn grip_channel_respects_its_own_max_min_active_and_deadzone() {
        let mut e = engine_with(|c| {
            c.grip_gamma = 1.0;
            c.grip_gain = 1.0;
            c.grip_rumble_gain = 1.0;
            c.grip_impact_gain = 0.0;
            c.grip_slip_gain = 0.0;
            c.grip_max = 100;
            c.grip_min_active = 40;
            c.grip_attack = 1.0;
            c.grip_release = 1.0;
        });
        let mut t = coast_no_slip();
        // 0.5^0.8 * 100 = 57.4 -> 57 (below grip_max=100, above min_active=40).
        t.surface_rumble = [0.5; 4];
        let out = e.update(&t);
        assert_eq!(out[CH_LEFT_GRIP], 57);
        assert_eq!(out[CH_RIGHT_GRIP], 57);

        // 0.3^0.8 * 100 = 38.2 < grip_min_active=40 -> 0.
        t.surface_rumble = [0.3; 4];
        assert_eq!(e.update(&t)[CH_LEFT_GRIP], 0);
        assert_eq!(e.update(&t)[CH_RIGHT_GRIP], 0);
    }

    #[test]
    fn grip_attack_release_are_smooth_and_do_not_click_zero_max() {
        // Attack 0.30: full rumble target=210 -> 63, 107, ... then 210.
        let mut e = engine();
        let mut on = coast_no_slip();
        on.surface_rumble = [1.0; 4];
        on.wheel_on_rumble_strip = [1.0; 4];
        assert_eq!(e.update(&on)[CH_LEFT_GRIP], 63);
        assert_eq!(e.update(&on)[CH_LEFT_GRIP], 107);
        for _ in 0..100 {
            e.update(&on);
        }
        assert_eq!(e.update(&on)[CH_LEFT_GRIP], 210);

        // Release 0.12: 210 * 0.88 = 184.8 -> 185, then a smooth decay to strict zero.
        let mut off = coast_no_slip();
        off.suspension_travel_m = [0.055; 4];
        let release_1 = e.update(&off)[CH_LEFT_GRIP];
        assert_eq!(release_1, 185);
        let mut ticks = 1;
        let mut value = release_1;
        while value > 0 && ticks < 100 {
            value = e.update(&off)[CH_LEFT_GRIP];
            ticks += 1;
        }
        assert_eq!(value, 0, "grip must reach strict zero after release");
        assert!(
            (10..=40).contains(&ticks),
            "grip release took {ticks} ticks"
        );

        // Alternating full bump / no bump every tick must not click 0 <-> 210.
        let mut e = engine();
        let mut high = coast_no_slip();
        high.surface_rumble = [1.0; 4];
        let low = coast_no_slip();
        let mut min_after_start = 255i32;
        let mut max_level = 0i32;
        let mut prev = 0i32;
        for tick in 0..30 {
            let frame = if tick % 2 == 0 { &high } else { &low };
            let level = e.update(frame)[CH_LEFT_GRIP] as i32;
            // Rise is at most 30% of the gap (<=63 from zero) and fall is 12%.
            assert!(
                level - prev <= 63,
                "tick {tick}: grip jumped {prev} -> {level}"
            );
            assert!(level >= 25, "tick {tick}: grip fell to {level}");
            if tick > 0 {
                min_after_start = min_after_start.min(level);
            }
            max_level = max_level.max(level);
            prev = level;
        }
        assert!(min_after_start >= 25, "min after start = {min_after_start}");
        assert!(
            max_level < 210,
            "alternating bumps clipped at max: {max_level}"
        );
    }

    #[test]
    fn grip_master_zero_disables_grips_but_not_triggers() {
        let mut e = engine_with(|c| c.grip_gain = 0.0);
        let mut t = coast_no_slip();
        t.surface_rumble = [1.0; 4];
        t.wheel_on_rumble_strip = [1.0; 4];
        t.tire_slip_ratio = [30.0; 4];
        t.tire_combined_slip = [30.0; 4];
        for i in 0..40 {
            // Add suspension jolts too.
            t.suspension_travel_m = [0.055 + if i % 2 == 0 { 0.05 } else { 0.0 }; 4];
            let out = e.update(&t);
            assert_eq!(out[CH_LEFT_GRIP], 0);
            assert_eq!(out[CH_RIGHT_GRIP], 0);
        }
        // Triggers still work.
        let mut max_lt = 0;
        for _ in 0..60 {
            max_lt = max_lt.max(e.update(&braking_abs())[CH_LEFT_TRIGGER]);
        }
        assert!((60..=95).contains(&max_lt), "LT={max_lt}");
    }

    #[test]
    fn suspension_impact_drives_grips_by_its_own_side() {
        let mut e = engine();
        let mut t = coast_no_slip();
        // First 0.5 s after race-on is the spawn impact blackout; keep suspension constant.
        for _ in 0..e.params.spawn_ignore_ticks {
            assert_eq!(e.update(&t), [0, 0, 0, 0]);
        }

        // +5.5 cm compression on the right side only: 0.055 / impact_full_m(0.055) = 1.0.
        t.suspension_travel_m = [0.055, 0.110, 0.055, 0.110];
        let first = e.update(&t);
        assert_eq!(first[CH_LEFT_GRIP], 0);
        // Target for the right grip is 210; attack 0.30 => first step 63.
        assert_eq!(first[CH_RIGHT_GRIP], 63);
        assert_eq!(first[CH_LEFT_TRIGGER], 0);
        assert_eq!(first[CH_RIGHT_TRIGGER], 0);

        // Holding the new constant height removes the impact; the grip fades smoothly to 0.
        let mut ticks = 1;
        let mut value = first[CH_RIGHT_GRIP];
        while value > 0 && ticks < 40 {
            value = e.update(&t)[CH_RIGHT_GRIP];
            ticks += 1;
        }
        assert_eq!(value, 0);
        assert!(ticks > 5, "grip release was too abrupt: {ticks} ticks");
    }

    #[test]
    fn nan_or_inf_telemetry_cannot_produce_full_motor() {
        let mut e = engine();
        let mut t = wheelspin();
        t.tire_slip_ratio = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, f32::NAN];
        t.tire_combined_slip = [f32::NAN; 4];
        t.surface_rumble = [f32::INFINITY; 4];
        t.suspension_travel_m = [f32::NAN; 4];
        for _ in 0..10 {
            assert_eq!(e.update(&t), [0, 0, 0, 0]);
        }
    }

    #[test]
    fn lt_and_rt_ceilings_and_min_active_are_independent() {
        let mut e = engine_with(|c| {
            c.lt_max = 50;
            c.rt_max = 40;
            c.lt_min_active = 30;
            c.rt_min_active = 30;
            c.lt_gamma = 1.0;
            c.rt_gamma = 1.0;
            c.lt_attack = 1.0;
            c.lt_release = 1.0;
            c.lt_slew_up = 255.0;
            c.rt_attack = 1.0;
            c.rt_release = 1.0;
            c.rt_slew_up = 255.0;
        });
        // Slip=1.2 -> smoothstep(0.85, 6.0, 1.2)=0.0133 -> target 0.67 < 30 -> zero.
        let mut light = braking_abs();
        light.brake = 0.8;
        light.tire_slip_ratio = [-1.0, -1.0, 0.0, 0.0];
        light.tire_combined_slip = [1.2, 1.2, 0.0, 0.0];
        for _ in 0..10 {
            assert_eq!(e.update(&light)[CH_LEFT_TRIGGER], 0);
        }

        // Full braking reaches lt_max=50, not rt_max and not the old shared ceiling.
        let out = e.update(&braking_full_slip());
        assert_eq!(out[CH_LEFT_TRIGGER], 50);
        assert_eq!(out[CH_RIGHT_TRIGGER], 0);

        // Full wheelspin reaches rt_max=40 while LT is released immediately (release=1.0).
        let out = e.update(&wheelspin());
        assert_eq!(out[CH_LEFT_TRIGGER], 0);
        assert_eq!(out[CH_RIGHT_TRIGGER], 40);
    }

    /// Straight-line redline: 2nd gear, throttle held, no wheelspin, ~92% of max RPM.
    fn redline_straight() -> Telemetry {
        let mut t = steady_driving();
        t.gear = 2;
        t.speed_ms = 50.0;
        t.throttle = 0.95;
        t.brake = 0.0;
        t.engine_max_rpm = 10_000.0;
        t.engine_idle_rpm = 800.0;
        t.current_engine_rpm = 9_200.0;
        t.tire_slip_ratio = [0.01, -0.01, 0.012, -0.012];
        t.tire_combined_slip = [0.025, 0.025, 0.03, 0.03];
        t.surface_rumble = [0.0; 4];
        t.wheel_on_rumble_strip = [0.0; 4];
        t
    }

    #[test]
    fn redline_on_straight_no_slip_drives_rt_only() {
        let mut e = engine();
        let mut max_out = [0u8; CHANNELS];
        for _ in 0..120 {
            let out = e.update(&redline_straight());
            for ch in 0..CHANNELS {
                max_out[ch] = max_out[ch].max(out[ch]);
            }
        }
        assert!(
            max_out[CH_RIGHT_TRIGGER] > 20 && max_out[CH_RIGHT_TRIGGER] <= 55,
            "redline RT was {:?}",
            max_out
        );
        assert_eq!(max_out[CH_LEFT_GRIP], 0);
        assert_eq!(max_out[CH_RIGHT_GRIP], 0);
        assert_eq!(max_out[CH_LEFT_TRIGGER], 0);
    }

    #[test]
    fn redline_ramps_from_start_ratio_to_rpm_rt_max() {
        let make = || {
            engine_with(|c| {
                c.rt_attack = 1.0;
                c.rt_release = 1.0;
                c.rt_slew_up = 255.0;
                c.rt_min_active = 0;
                c.rpm_start_ratio = 0.86;
                c.rpm_full_ratio = 0.95;
                c.rpm_rt_max = 55;
            })
        };

        let mut below = redline_straight();
        below.current_engine_rpm = 8_600.0; // exactly at start ratio -> 0
        assert_eq!(make().update(&below)[CH_RIGHT_TRIGGER], 0);

        let mut mid = redline_straight();
        mid.current_engine_rpm = 9_050.0; // 0.905 -> ~50% of 55
        let mid_out = make().update(&mid)[CH_RIGHT_TRIGGER];
        assert!(mid_out > 15 && mid_out < 45, "mid RT={mid_out}");

        let mut full = redline_straight();
        full.current_engine_rpm = 9_500.0; // 0.95 -> full 55
        assert_eq!(make().update(&full)[CH_RIGHT_TRIGGER], 55);
    }

    #[test]
    fn redline_gates_zero_on_neutral_reverse_coast_standstill_and_bad_max_rpm() {
        let cases: Vec<(&str, Telemetry)> = vec![
            ("neutral/gear 0", {
                let mut t = redline_straight();
                t.gear = 0;
                t
            }),
            ("neutral/shift gear 11", {
                let mut t = redline_straight();
                t.gear = 11;
                t
            }),
            ("throttle released", {
                let mut t = redline_straight();
                t.throttle = 0.0;
                t
            }),
            ("throttle below deadzone", {
                let mut t = redline_straight();
                t.throttle = 0.05;
                t
            }),
            ("standstill", {
                let mut t = redline_straight();
                t.speed_ms = 0.0;
                t
            }),
            ("max_rpm == 0", {
                let mut t = redline_straight();
                t.engine_max_rpm = 0.0;
                t
            }),
            ("max_rpm <= 500", {
                let mut t = redline_straight();
                t.engine_max_rpm = 500.0;
                t
            }),
            ("current_rpm NaN", {
                let mut t = redline_straight();
                t.current_engine_rpm = f32::NAN;
                t
            }),
        ];

        for (name, t) in cases {
            let mut e = engine();
            for _ in 0..30 {
                assert_eq!(e.update(&t), [0, 0, 0, 0], "case: {name}");
            }
        }
    }

    #[test]
    fn redline_and_wheelspin_mix_by_max_never_sum() {
        let mut e = engine_with(|c| {
            c.rt_max = 80;
            c.rpm_rt_max = 55;
            c.rt_gamma = 1.0;
            c.rt_attack = 1.0;
            c.rt_release = 1.0;
            c.rt_slew_up = 255.0;
            c.rt_min_active = 0;
        });
        let mut t = wheelspin();
        t.gear = 2;
        t.speed_ms = 30.0;
        t.engine_max_rpm = 10_000.0;
        t.current_engine_rpm = 9_600.0;
        let out = e.update(&t);
        assert_eq!(out[CH_RIGHT_TRIGGER], 80, "max(80, 55) must be 80");
        assert_eq!(out[CH_LEFT_TRIGGER], 0);

        // Redline alone must stay at its own ceiling, below full wheelspin.
        let mut red = redline_straight();
        red.gear = 2;
        red.current_engine_rpm = 9_600.0;
        let mut e2 = engine_with(|c| {
            c.rt_attack = 1.0;
            c.rt_slew_up = 255.0;
        });
        assert_eq!(e2.update(&red)[CH_RIGHT_TRIGGER], 55);
    }

    #[test]
    fn redline_pulse_modulates_without_muting() {
        let mut e = engine_with(|c| {
            c.rt_attack = 1.0;
            c.rt_release = 1.0;
            c.rt_slew_up = 255.0;
            c.rt_min_active = 0;
            c.rpm_pulse_hz = 8.0;
        });
        let mut t = redline_straight();
        t.current_engine_rpm = 9_600.0;
        let mut min_out = 255u8;
        let mut max_out = 0u8;
        for _ in 0..60 {
            let out = e.update(&t)[CH_RIGHT_TRIGGER];
            min_out = min_out.min(out);
            max_out = max_out.max(out);
        }
        assert!(min_out >= 35, "pulse must never mute: {min_out}");
        assert!(max_out <= 55);
        assert!(
            min_out < max_out,
            "pulse must modulate: {min_out}..{max_out}"
        );
    }

    fn crash_plain_frame(ts: u32, speed: f32) -> Telemetry {
        let mut t = coast_no_slip();
        t.timestamp_ms = ts;
        t.speed_ms = speed;
        t.acceleration = [0.0; 3];
        t.suspension_travel_m = [0.055; 4];
        t
    }

    /// Runs 20 normal ticks (well past the 0.5 s spawn blackout) at 33 ms spacing.
    fn crash_warmup(engine: &mut HapticsEngine) {
        for i in 0..20u32 {
            let t = crash_plain_frame(1_000 + i * 33, 30.0);
            assert_eq!(engine.update(&t), [0, 0, 0, 0], "warmup tick {i}");
        }
        assert_eq!(engine.crash_trigger_count(), 0);
    }

    #[test]
    fn crash_frontal_hit_holds_peak_then_decays_without_retrigger() {
        let mut e = engine(); // 30 Hz: hold=ceil(65ms*30)=2 ticks, decay=ceil(160ms*30)=5 ticks
        assert_eq!(crash_envelope_ticks(&Config::default()), (2, 5));
        crash_warmup(&mut e);

        // One-frame 74.7 -> 9.5 km/h style hit: 30 -> 12 m/s in 33 ms plus AccelZ=160.
        let mut hit = crash_plain_frame(1_000 + 20 * 33, 12.0);
        hit.acceleration = [0.0, 0.0, 160.0];

        let mut grips_l = Vec::new();
        let mut grips_r = Vec::new();
        let out = e.update(&hit);
        assert_eq!(out[CH_LEFT_TRIGGER], 0);
        assert_eq!(out[CH_RIGHT_TRIGGER], 0);
        grips_l.push(out[CH_LEFT_GRIP]);
        grips_r.push(out[CH_RIGHT_GRIP]);

        // Next ticks are normal straight frames (constant 12 m/s, zero acceleration).
        for i in 21..27u32 {
            let t = crash_plain_frame(1_000 + i * 33, 12.0);
            let out = e.update(&t);
            assert_eq!(out[CH_LEFT_TRIGGER], 0);
            assert_eq!(out[CH_RIGHT_TRIGGER], 0);
            grips_l.push(out[CH_LEFT_GRIP]);
            grips_r.push(out[CH_RIGHT_GRIP]);
        }

        // Trigger tick + second hold tick at 255; then 204, 153, 102, 51, 0.
        // 6 active ticks at 30 Hz = 200 ms, exactly hold(65) + decay(160) window.
        assert_eq!(grips_l, vec![255, 255, 204, 153, 102, 51, 0]);
        assert_eq!(grips_r, vec![255, 255, 204, 153, 102, 51, 0]);
        assert_eq!(e.crash_trigger_count(), 1);
        // Normal grip smoothing state was not fed by the crash: next frame is strict 0.
        assert_eq!(
            e.update(&crash_plain_frame(1_000 + 27 * 33, 12.0)),
            [0, 0, 0, 0]
        );
    }

    #[test]
    fn crash_single_frame_spike_between_ticks_is_latched() {
        let mut e = engine();
        crash_warmup(&mut e);

        // One UDP frame spike, followed by another frame before the next 30 Hz tick.
        let mut hit = crash_plain_frame(1_000 + 20 * 33, 12.0);
        hit.acceleration = [0.0, 0.0, 160.0];
        let after = crash_plain_frame(1_000 + 21 * 33, 12.0);
        e.observe_packet(&hit);
        e.observe_packet(&after);
        // Tick uses the latest frame (no spike on it), yet the pending hit is applied.
        let out = e.tick(&after);
        assert_eq!(out[CH_LEFT_GRIP], 255);
        assert_eq!(out[CH_RIGHT_GRIP], 255);
        assert_eq!(out[CH_LEFT_TRIGGER], 0);
        assert_eq!(out[CH_RIGHT_TRIGGER], 0);
        assert_eq!(e.crash_trigger_count(), 1);
    }

    #[test]
    fn ordinary_braking_and_cornering_below_threshold_do_not_trigger_crash() {
        let mut e = engine();
        crash_warmup(&mut e);

        // 30 m/s² lateral + -25 m/s² braking = 39.05 m/s² horizontal (< 42 threshold).
        // Speed drops 0.8 m/s per 33 ms = 24.2 m/s² deceleration; suspension is constant.
        for i in 20..80u32 {
            let mut t = crash_plain_frame(1_000 + i * 33, 30.0 - (i - 20) as f32 * 0.8);
            t.acceleration = [30.0, 9.81, -25.0];
            assert_eq!(e.update(&t), [0, 0, 0, 0], "ordinary frame {i}");
        }
        assert_eq!(e.crash_trigger_count(), 0);

        // Peak horizontal acceleration just under the 42 m/s² threshold is still silent.
        let mut e2 = engine();
        crash_warmup(&mut e2);
        for i in 20..50u32 {
            let mut t = crash_plain_frame(1_000 + i * 33, 30.0);
            t.acceleration = [41.5, 9.81, 0.0];
            assert_eq!(e2.update(&t), [0, 0, 0, 0]);
        }
        assert_eq!(e2.crash_trigger_count(), 0);
    }

    #[test]
    fn crash_side_balance_and_suspension_fallback() {
        // Positive AccelerationX = left-side impact -> L stronger than R.
        let mut e = engine();
        crash_warmup(&mut e);
        let mut hit = crash_plain_frame(1_000 + 20 * 33, 30.0);
        hit.acceleration = [100.0, 0.0, 0.0];
        let out = e.update(&hit);
        assert_eq!(out[CH_LEFT_GRIP], 255, "left side should saturate first");
        // Default crash_side_balance = 0.5: right side gets half of the ~212 peak (~106).
        assert!(
            (100..=114).contains(&out[CH_RIGHT_GRIP]),
            "right side {}",
            out[CH_RIGHT_GRIP]
        );
        assert_eq!(out[CH_LEFT_TRIGGER], 0);
        assert_eq!(out[CH_RIGHT_TRIGGER], 0);

        // Negative AccelerationX -> right-side impact -> R stronger than L.
        let mut e = engine();
        crash_warmup(&mut e);
        let mut hit = crash_plain_frame(1_000 + 20 * 33, 30.0);
        hit.acceleration = [-100.0, 0.0, 0.0];
        let out = e.update(&hit);
        assert_eq!(out[CH_RIGHT_GRIP], 255);
        assert!(
            (100..=114).contains(&out[CH_LEFT_GRIP]),
            "left side {}",
            out[CH_LEFT_GRIP]
        );
        assert_eq!(out[CH_LEFT_TRIGGER], 0);

        // Frontal/far fallback: zero acceleration but a 7.5 cm suspension jump
        // (> crash_impact_threshold 0.065 m) triggers a symmetric crash.
        let mut e = engine();
        crash_warmup(&mut e);
        let mut bump = crash_plain_frame(1_000 + 20 * 33, 30.0);
        bump.suspension_travel_m = [0.130; 4]; // delta 0.075 m
        let out = e.update(&bump);
        assert_eq!(out[CH_LEFT_GRIP], out[CH_RIGHT_GRIP]);
        assert!(
            (135..=160).contains(&out[CH_LEFT_GRIP]),
            "impact fallback crash level {}",
            out[CH_LEFT_GRIP]
        );
        assert_eq!(e.crash_trigger_count(), 1);
    }

    #[test]
    fn crash_is_ignored_during_first_half_second_after_race_on() {
        let mut e = engine();
        let ticks = e.params.spawn_ignore_ticks;
        assert_eq!(ticks, 15);

        // First 15 ticks after race-on: alternate normal frames with huge fake spikes.
        for i in 0..ticks {
            let mut t = if i % 2 == 0 {
                crash_plain_frame(1_000 + i * 33, 30.0)
            } else {
                let mut t = crash_plain_frame(1_000 + i * 33, 5.0);
                t.acceleration = [0.0, 200.0, 200.0];
                t
            };
            t.is_race_on = true;
            assert_eq!(e.update(&t), [0, 0, 0, 0], "blackout tick {i}");
        }
        assert_eq!(e.crash_trigger_count(), 0);

        // Tick 16 (after 0.5 s): a real spike is accepted.
        let mut hit = crash_plain_frame(1_000 + ticks * 33, 5.0);
        hit.acceleration = [0.0, 0.0, 200.0];
        let out = e.update(&hit);
        assert_eq!(out[CH_LEFT_GRIP], 255);
        assert_eq!(out[CH_RIGHT_GRIP], 255);
        assert_eq!(e.crash_trigger_count(), 1);
    }

    #[test]
    fn crash_accel_estimator_uses_horizontal_vertical_and_valid_speed_drop() {
        let mut est = CrashAccelEstimator::default();
        let mut t = crash_plain_frame(2_000, 20.0);
        t.acceleration = [30.0, 9.8, 20.0]; // hypot(30,20) = 36.06
        assert!((est.update(&t) - 36.0555).abs() < 0.01);

        // Vertical jump |Ay - Ay_prev| = 12.3 > small horizontal (hypot(5,5)=7.07).
        t.timestamp_ms = 2_033;
        t.acceleration = [5.0, 22.1, 5.0];
        assert!((est.update(&t) - 12.3).abs() < 0.01);

        // Speed drop 10 m/s over 33 ms = 303 m/s² dominates.
        t.timestamp_ms = 2_066;
        t.speed_ms = 10.0;
        t.acceleration = [0.0, 22.1, 0.0];
        assert!((est.update(&t) - 303.03).abs() < 0.5);

        // Invalid dt (same timestamp / > 250 ms) disables only the speed-drop term.
        t.timestamp_ms = 2_066;
        t.speed_ms = 0.0;
        assert!((est.update(&t) - 0.0).abs() < 1e-6);
        t.timestamp_ms = 2_500;
        t.speed_ms = 0.0;
        assert!((est.update(&t) - 0.0).abs() < 1e-6);

        // Speed increase never creates a crash acceleration.
        t.timestamp_ms = 2_533;
        t.speed_ms = 50.0;
        assert_eq!(est.update(&t), 0.0);
    }

    #[test]
    fn crash_grip_max_zero_disables_overlay() {
        let mut e = engine_with(|c| c.crash_grip_max = 0);
        crash_warmup(&mut e);
        let mut hit = crash_plain_frame(1_000 + 20 * 33, 5.0);
        hit.acceleration = [0.0, 0.0, 250.0];
        assert_eq!(e.update(&hit), [0, 0, 0, 0]);
        assert_eq!(e.crash_trigger_count(), 0);
    }

    #[test]
    fn zero_maxima_produce_silence() {
        let mut e = engine_with(|c| {
            c.lt_max = 0;
            c.rt_max = 0;
            c.grip_max = 0;
        });
        let mut rumble = coast_no_slip();
        rumble.surface_rumble = [1.0; 4];
        rumble.wheel_on_rumble_strip = [1.0; 4];
        rumble.tire_slip_ratio = [30.0; 4];
        rumble.tire_combined_slip = [30.0; 4];
        for i in 0..40 {
            rumble.suspension_travel_m = [0.055 + if i % 2 == 0 { 0.05 } else { 0.0 }; 4];
            assert_eq!(e.update(&braking_full_slip()), [0, 0, 0, 0]);
            assert_eq!(e.update(&wheelspin()), [0, 0, 0, 0]);
            assert_eq!(e.update(&rumble), [0, 0, 0, 0]);
        }
    }

    #[test]
    fn lt_and_rt_smoothing_are_independent_and_grips_keep_their_own() {
        // Soften only LT; RT stays instant, L/R keep grip_attack = 0.30.
        let mut e = engine_with(|c| {
            c.lt_attack = 0.35;
            c.lt_release = 0.12;
            c.lt_slew_up = 255.0;
            c.rt_attack = 1.0;
            c.rt_release = 1.0;
            c.rt_slew_up = 255.0;
        });
        let hard = braking_full_slip();
        assert_eq!(e.update(&hard)[CH_LEFT_TRIGGER], 33);
        for _ in 0..100 {
            e.update(&hard);
        }
        assert_eq!(e.update(&hard)[CH_LEFT_TRIGGER], 95);

        // Switch to RWD wheelspin: RT jumps straight to 80, while LT decays slowly
        // with its own release = 0.12 (95 * 0.88 = 83.6 -> 84), not snapping.
        let spin = wheelspin();
        let out = e.update(&spin);
        assert_eq!(out[CH_RIGHT_TRIGGER], 80, "RT must stay unsmoothed");
        assert_eq!(out[CH_LEFT_TRIGGER], 84, "LT must use lt_release = 0.12");
        assert!(out[CH_RIGHT_GRIP] > 0);
        assert!(out[CH_LEFT_GRIP] > 40 && out[CH_RIGHT_GRIP] > 40);

        // Opposite setup: soften RT only, LT still instant.
        let mut e = engine_with(|c| {
            c.lt_attack = 1.0;
            c.lt_release = 1.0;
            c.lt_slew_up = 255.0;
            c.rt_attack = 0.5;
            c.rt_release = 0.25;
            c.rt_slew_up = 255.0;
        });
        assert_eq!(e.update(&hard)[CH_LEFT_TRIGGER], 95);
        assert_eq!(e.update(&spin)[CH_RIGHT_TRIGGER], 40, "0.5 of 80");
        assert_eq!(e.update(&spin)[CH_RIGHT_TRIGGER], 60);

        // Grip smoothing still starts at 30% of the gap despite LT/RT being unsmoothed.
        let mut e = engine();
        let mut on = coast_no_slip();
        on.surface_rumble = [1.0; 4];
        assert_eq!(e.update(&on)[CH_LEFT_GRIP], 63);
    }

    #[test]
    fn lt_abs_pulse_modulates_without_muting() {
        let mut e = engine_with(|c| {
            c.lt_abs_pulse_hz = 8.0;
            c.lt_attack = 1.0;
            c.lt_release = 1.0;
            c.lt_min_active = 0;
        });
        let hard = braking_full_slip();
        let mut min_out = 255u8;
        let mut max_out = 0u8;
        for _ in 0..60 {
            let out = e.update(&hard)[CH_LEFT_TRIGGER];
            min_out = min_out.min(out);
            max_out = max_out.max(out);
        }
        assert!(max_out <= 95, "pulse must respect lt_max: {max_out}");
        assert!(min_out >= 60, "pulse must never mute: {min_out}");
        assert!(
            min_out < max_out,
            "pulse must modulate: {min_out}..{max_out}"
        );

        // Pulse off by default: steady output.
        let mut steady = engine();
        let mut prev = 0;
        for _ in 0..20 {
            let out = steady.update(&hard)[CH_LEFT_TRIGGER];
            if prev != 0 {
                assert_eq!(out, prev);
            }
            prev = out;
        }
        assert_eq!(prev, 95);
    }

    #[test]
    fn lt_rt_slip_and_rpm_toggles_are_independent() {
        // LT disabled: braking is silent, RT wheelspin still works.
        let mut e = engine_with(|c| c.lt_enabled = false);
        for _ in 0..30 {
            assert_eq!(e.update(&braking_full_slip())[CH_LEFT_TRIGGER], 0);
        }
        assert_eq!(e.update(&wheelspin())[CH_RIGHT_TRIGGER], 80);

        // RT wheelspin disabled: wheelspin is silent, redline still works.
        let mut e = engine_with(|c| c.rt_slip_enabled = false);
        for _ in 0..30 {
            assert_eq!(e.update(&wheelspin())[CH_RIGHT_TRIGGER], 0);
        }
        let mut red = redline_straight();
        red.current_engine_rpm = 9_600.0;
        assert_eq!(e.update(&red)[CH_RIGHT_TRIGGER], 55);

        // Redline disabled: straight redline is silent, wheelspin still works.
        let mut e = engine_with(|c| c.rpm_enabled = false);
        for _ in 0..30 {
            assert_eq!(e.update(&red)[CH_RIGHT_TRIGGER], 0);
        }
        assert_eq!(e.update(&wheelspin())[CH_RIGHT_TRIGGER], 80);

        // LT still works when RT channels are off.
        assert!(e.update(&braking_full_slip())[CH_LEFT_TRIGGER] > 60);
    }

    fn shift_frame(gear: u8, throttle: f32) -> Telemetry {
        let mut t = coast_no_slip();
        t.gear = gear;
        t.throttle = throttle;
        t.speed_ms = 30.0;
        t.engine_max_rpm = 0.0;
        t.tire_slip_ratio = [0.01; 4];
        t.tire_combined_slip = [0.02; 4];
        t
    }

    #[test]
    fn shift_pulse_is_a_one_shot_kick_on_upshift_under_throttle() {
        let mut e = engine_with(|c| {
            c.shift_pulse_enabled = true;
            c.shift_pulse_strength = 45;
            c.shift_pulse_ms = 65; // 30 Hz: ceil(1.95) = 2 ticks
            c.rt_attack = 1.0;
            c.rt_release = 1.0;
            c.rt_slew_up = 255.0;
        });
        assert_eq!(e.update(&shift_frame(1, 0.95))[CH_RIGHT_TRIGGER], 0); // launch recorded, no pulse
        assert_eq!(e.update(&shift_frame(2, 0.95))[CH_RIGHT_TRIGGER], 45);
        assert_eq!(e.update(&shift_frame(2, 0.95))[CH_RIGHT_TRIGGER], 45);
        assert_eq!(e.update(&shift_frame(2, 0.95))[CH_RIGHT_TRIGGER], 0);
        assert_eq!(e.update(&shift_frame(3, 0.95))[CH_RIGHT_TRIGGER], 45);
        assert_eq!(e.update(&shift_frame(3, 0.95))[CH_RIGHT_TRIGGER], 45);
        assert_eq!(e.update(&shift_frame(3, 0.95))[CH_RIGHT_TRIGGER], 0);

        // Upshift with throttle released: no pulse.
        assert_eq!(e.update(&shift_frame(4, 0.0))[CH_RIGHT_TRIGGER], 0);
        assert_eq!(e.update(&shift_frame(4, 0.95))[CH_RIGHT_TRIGGER], 0);
        assert_eq!(e.update(&shift_frame(5, 0.0))[CH_RIGHT_TRIGGER], 0);
        // Downshift never pulses.
        assert_eq!(e.update(&shift_frame(4, 0.95))[CH_RIGHT_TRIGGER], 0);

        // Disabled by default: no pulse at all.
        let mut e = engine();
        e.update(&shift_frame(1, 0.95));
        assert_eq!(e.update(&shift_frame(2, 0.95))[CH_RIGHT_TRIGGER], 0);
    }

    #[test]
    fn shift_pulse_strength_is_independent_of_rt_max() {
        let mut e = engine_with(|c| {
            c.rt_max = 60;
            c.rt_min_active = 8;
            c.rt_attack = 1.0;
            c.rt_release = 0.2;
            c.rt_slew_up = 255.0;
            c.shift_pulse_enabled = true;
            c.shift_pulse_strength = 220;
            c.shift_pulse_ms = 65; // 30 Hz: ceil(1.95) = 2 ticks
            c.rpm_enabled = false;
        });
        // Full rear wheelspin: normal RT mix is capped by rt_max = 60.
        let mut frame = wheelspin();
        frame.gear = 1;
        assert_eq!(e.update(&frame)[CH_RIGHT_TRIGGER], 60);
        frame.gear = 2; // upshift under throttle: overlay is 220, above rt_max
        assert_eq!(e.update(&frame)[CH_RIGHT_TRIGGER], 220);
        assert_eq!(e.update(&frame)[CH_RIGHT_TRIGGER], 220);
        // The overlay never entered smoothed[RT], so normal RT resumes at once.
        let after = e.update(&frame)[CH_RIGHT_TRIGGER];
        assert_eq!(after, 60, "RT must return to the normal <= rt_max mix");
        assert!(after <= 60);
    }

    #[test]
    fn pulse_factor_covers_sine_legacy_square_duty_and_zero_depth() {
        // depth=0.35, Sine is exactly the legacy 65%..100% range.
        let mut min_f = f32::INFINITY;
        let mut max_f = 0.0f32;
        for tick in 1..=64u64 {
            let f = pulse_factor(tick, 30.0, 8.0, 0.35, PulseShape::Sine, 0.5);
            let time_s = tick as f32 / 30.0;
            let wave = 0.5 + 0.5 * (time_s * std::f32::consts::TAU * 8.0).sin();
            let legacy = 0.65 + 0.35 * wave;
            assert!((f - legacy).abs() < 1e-5, "tick {tick}: {f} vs {legacy}");
            min_f = min_f.min(f);
            max_f = max_f.max(f);
        }
        assert!((min_f - 0.65).abs() < 1e-3, "sine depth 0.35 min={min_f}");
        assert!((max_f - 1.0).abs() < 1e-3, "sine depth 0.35 max={max_f}");

        // Square, depth=1.0, 7.5 Hz at 30 Hz: duty 0.50 -> [1,1,0,0] per period.
        let seq50: Vec<f32> = (1..=8u64)
            .map(|tick| pulse_factor(tick, 30.0, 7.5, 1.0, PulseShape::Square, 0.50))
            .collect();
        assert_eq!(seq50, vec![1.0, 1.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0]);
        // duty 0.25 -> [1,0,0,0].
        let seq25: Vec<f32> = (1..=8u64)
            .map(|tick| pulse_factor(tick, 30.0, 7.5, 1.0, PulseShape::Square, 0.25))
            .collect();
        assert_eq!(seq25, vec![1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0]);
        // Partial depth on square: 0.5 -> 1.0 on, 0.5 off.
        assert_eq!(
            pulse_factor(3, 30.0, 7.5, 0.5, PulseShape::Square, 0.50),
            0.5
        );

        // depth=0.0 or hz=0.0 gives steady maximum for both shapes.
        for shape in [PulseShape::Sine, PulseShape::Square] {
            for tick in 1..=8u64 {
                assert_eq!(pulse_factor(tick, 30.0, 7.5, 0.0, shape, 0.5), 1.0);
                assert_eq!(pulse_factor(tick, 30.0, 0.0, 1.0, shape, 0.5), 1.0);
            }
        }

        // depth=1.0, Sine reaches 0 at the trough (phase 0.75 of the period).
        let min_sine = (1..=32u64)
            .map(|tick| pulse_factor(tick, 30.0, 7.5, 1.0, PulseShape::Sine, 0.5))
            .fold(1.0f32, f32::min);
        assert!(
            min_sine < 1e-5,
            "full-depth sine must reach 0, got {min_sine}"
        );
        let max_sine = (1..=32u64)
            .map(|tick| pulse_factor(tick, 30.0, 7.5, 1.0, PulseShape::Sine, 0.5))
            .fold(0.0f32, f32::max);
        assert!(
            (max_sine - 1.0).abs() < 1e-4,
            "full-depth sine max={max_sine}"
        );

        // from_config / as_str are normalized like Config::sanitized.
        assert_eq!(PulseShape::from_config(" SQUARE ").as_str(), "square");
        assert_eq!(PulseShape::from_config("sine").as_str(), "sine");
        assert_eq!(PulseShape::from_config("triangle").as_str(), "sine");
    }

    #[test]
    fn pulse_shapes_shape_lt_abs_and_rt_redline_outputs() {
        let hard = braking_full_slip(); // LT target = 95 with baseline config
        let lt_seq = |depth: f32, shape: &str, duty: f32| -> Vec<u8> {
            let mut e = engine_with(|c| {
                c.lt_abs_pulse_hz = 7.5;
                c.lt_abs_pulse_depth = depth;
                c.lt_abs_pulse_shape = shape.to_string();
                c.lt_abs_pulse_duty = duty;
                c.lt_attack = 1.0;
                c.lt_release = 1.0;
                c.lt_slew_up = 255.0;
            });
            (0..4).map(|_| e.update(&hard)[CH_LEFT_TRIGGER]).collect()
        };
        // depth=1.0, Square: full-on/full-off jackhammer, 7.5 Hz = 4 ticks at 30 Hz.
        assert_eq!(lt_seq(1.0, "square", 0.50), vec![95, 95, 0, 0]);
        assert_eq!(lt_seq(1.0, "square", 0.25), vec![95, 0, 0, 0]);
        // depth=0.0: steady maximum, no modulation.
        assert_eq!(lt_seq(0.0, "square", 0.50), vec![95, 95, 95, 95]);
        assert_eq!(lt_seq(0.0, "sine", 0.50), vec![95, 95, 95, 95]);
        // depth=1.0, Sine: 95 -> ~48 -> 0 -> ~48 over one period; reaches 0.
        let sine = lt_seq(1.0, "sine", 0.50);
        assert_eq!(sine[0], 95);
        assert_eq!(sine[2], 0, "full-depth sine must reach 0: {sine:?}");
        assert!((46..=49).contains(&sine[1]), "sine tick 2: {sine:?}");
        assert!((46..=49).contains(&sine[3]), "sine tick 4: {sine:?}");

        // Same jackhammer for the RT redline pulse (7.5 Hz, 30 Hz).
        let mut e = engine_with(|c| {
            c.rpm_pulse_hz = 7.5;
            c.rpm_pulse_depth = 1.0;
            c.rpm_pulse_shape = "square".to_string();
            c.rpm_pulse_duty = 0.50;
            c.rpm_start_ratio = 0.86;
            c.rpm_full_ratio = 0.95;
            c.rpm_rt_max = 55;
            c.rt_attack = 1.0;
            c.rt_release = 1.0;
            c.rt_slew_up = 255.0;
            c.rt_min_active = 0;
        });
        let mut red = redline_straight();
        red.current_engine_rpm = 9_600.0; // ratio 0.96 -> full 55
        let rt: Vec<u8> = (0..4).map(|_| e.update(&red)[CH_RIGHT_TRIGGER]).collect();
        assert_eq!(rt, vec![55, 55, 0, 0]);
    }

    fn top_speed_frame(kmh: f32, throttle: f32, gear: u8, rpm_ratio: f32) -> Telemetry {
        let mut t = coast_no_slip();
        t.speed_ms = kmh / 3.6;
        t.throttle = throttle;
        t.gear = gear;
        t.engine_max_rpm = 10_000.0;
        t.current_engine_rpm = 10_000.0 * rpm_ratio;
        t.tire_slip_ratio = [0.01; 4];
        t.tire_combined_slip = [0.02; 4];
        t
    }

    #[test]
    fn top_speed_wall_fades_in_and_targets_rt_grips_or_both() {
        // Off by default: 360 km/h does nothing.
        let mut off = engine();
        for _ in 0..20 {
            assert_eq!(
                off.update(&top_speed_frame(360.0, 0.0, 0, 0.0)),
                [0, 0, 0, 0]
            );
        }

        let base = |target: &str| {
            engine_with(|c| {
                c.top_speed_enabled = true;
                c.top_speed_start_kmh = 280.0;
                c.top_speed_full_kmh = 360.0;
                c.top_speed_gain = 25;
                c.top_speed_target = target.to_string();
                c.top_speed_limiter_boost = false;
            })
        };

        // Below start speed: silent.
        let mut e = base("rt");
        for _ in 0..10 {
            assert_eq!(
                e.update(&top_speed_frame(250.0, 0.0, 0, 0.0))[CH_RIGHT_TRIGGER],
                0
            );
        }
        // Midpoint 320 km/h: half gain = 12.5 -> ~13 on RT, grips untouched.
        let out = e.update(&top_speed_frame(320.0, 0.0, 0, 0.0));
        assert!(
            (12..=13).contains(&out[CH_RIGHT_TRIGGER]),
            "RT={}",
            out[CH_RIGHT_TRIGGER]
        );
        assert_eq!(out[CH_LEFT_GRIP], 0);
        assert_eq!(out[CH_RIGHT_GRIP], 0);
        // Full 360 km/h: gain 25.
        assert_eq!(
            e.update(&top_speed_frame(360.0, 0.0, 0, 0.0))[CH_RIGHT_TRIGGER],
            25
        );

        // Target "grips": both grips rise to 25, RT stays 0.
        let mut e = base("grips");
        for _ in 0..100 {
            e.update(&top_speed_frame(360.0, 0.0, 0, 0.0));
        }
        let out = e.update(&top_speed_frame(360.0, 0.0, 0, 0.0));
        assert_eq!(out[CH_LEFT_GRIP], 25);
        assert_eq!(out[CH_RIGHT_GRIP], 25);
        assert_eq!(out[CH_RIGHT_TRIGGER], 0);
        assert_eq!(out[CH_LEFT_TRIGGER], 0);

        // Target "both": RT and both grips.
        let mut e = base("both");
        for _ in 0..100 {
            e.update(&top_speed_frame(360.0, 0.0, 0, 0.0));
        }
        let out = e.update(&top_speed_frame(360.0, 0.0, 0, 0.0));
        assert_eq!(out[CH_RIGHT_TRIGGER], 25);
        assert_eq!(out[CH_LEFT_GRIP], 25);
        assert_eq!(out[CH_RIGHT_GRIP], 25);
    }

    #[test]
    fn top_speed_limiter_boost_requires_flat_speed_full_throttle_and_high_rpm() {
        let make = |limiter_boost: bool| {
            engine_with(|c| {
                c.top_speed_enabled = true;
                c.top_speed_start_kmh = 280.0;
                c.top_speed_full_kmh = 360.0;
                c.top_speed_gain = 25;
                c.top_speed_target = "rt".to_string();
                c.top_speed_limiter_boost = limiter_boost;
                // Isolate the top-speed effect from the redline warning.
                c.rpm_enabled = false;
            })
        };
        let settle = |e: &mut HapticsEngine, frame: Telemetry| -> u8 {
            let mut out = 0;
            for _ in 0..30 {
                out = e.update(&frame)[CH_RIGHT_TRIGGER];
            }
            out
        };
        // 340 km/h: smoothstep(280,360,340)=0.84375*25=21.09 -> 21 without boost.
        let mut no_boost = make(false);
        let base_level = settle(&mut no_boost, top_speed_frame(340.0, 0.95, 5, 0.90));
        assert!((20..=22).contains(&base_level), "base={base_level}");

        // Same speed held flat on full throttle at high RPM in top gear -> x1.6 = 33.75 -> 34.
        let mut boosted = make(true);
        let boosted_level = settle(&mut boosted, top_speed_frame(340.0, 0.95, 5, 0.90));
        assert!(
            (32..=36).contains(&boosted_level),
            "boosted={boosted_level}"
        );
        assert!(boosted_level > base_level);

        // Throttle released: plateau alone does not boost.
        let mut coast = make(true);
        let level = settle(&mut coast, top_speed_frame(340.0, 0.20, 5, 0.90));
        assert!((20..=22).contains(&level), "coast={level}");

        // RPM far below ceiling (not top gear): no boost.
        let mut low_rpm = make(true);
        let level = settle(&mut low_rpm, top_speed_frame(340.0, 0.95, 3, 0.55));
        assert!((20..=22).contains(&level), "low rpm={level}");

        // Gear 11 (neutral / shift in progress) is not a forward gear: no boost.
        let mut neutral = make(true);
        let level = settle(&mut neutral, top_speed_frame(340.0, 0.95, 11, 0.90));
        assert!(
            (20..=22).contains(&level),
            "gear 11 must not boost: {level}"
        );

        // Speed still climbing (+0.5 km/h per tick = +6 km/h over the 0.4 s window):
        // no boost; at 345 km/h plain top-speed gain is ~22.5, boosted would be ~36.
        let mut climbing = make(true);
        let mut speed = 330.0f32;
        let mut level = 0;
        for _ in 0..30 {
            let frame = top_speed_frame(speed, 0.95, 5, 0.90);
            level = climbing.update(&frame)[CH_RIGHT_TRIGGER];
            speed += 0.5;
        }
        assert!(level > 0 && level <= 27, "climbing must not boost: {level}");
    }

    #[test]
    fn effect_toggles_disable_rumble_impact_drift_and_crash_independently() {
        // Rumble disabled: strong SurfaceRumble is silent, drift still works.
        let mut e = engine_with(|c| c.rumble_enabled = false);
        let mut t = coast_no_slip();
        t.surface_rumble = [1.0; 4];
        t.wheel_on_rumble_strip = [1.0; 4];
        for _ in 0..60 {
            assert_eq!(e.update(&t)[CH_LEFT_GRIP], 0);
            assert_eq!(e.update(&t)[CH_RIGHT_GRIP], 0);
        }
        t.tire_slip_ratio = [16.0; 4];
        t.tire_combined_slip = [16.0; 4];
        for _ in 0..40 {
            e.update(&t);
        }
        assert!(e.update(&t)[CH_LEFT_GRIP] > 150);

        // Impact disabled: suspension jump is silent, rumble still works.
        let mut e = engine_with(|c| {
            c.impact_enabled = false;
            c.spawn_ignore_ms = 0;
        });
        let mut t = coast_no_slip();
        e.update(&t);
        t.suspension_travel_m = [0.110; 4];
        for _ in 0..20 {
            assert_eq!(e.update(&t)[CH_LEFT_GRIP], 0);
            assert_eq!(e.update(&t)[CH_RIGHT_GRIP], 0);
        }
        t.surface_rumble = [0.6; 4];
        t.suspension_travel_m = [0.055; 4];
        for _ in 0..60 {
            e.update(&t);
        }
        assert!(e.update(&t)[CH_LEFT_GRIP] > 140);

        // Drift disabled: huge slip feeds neither grip; RPM redline unaffected.
        let mut e = engine_with(|c| c.drift_enabled = false);
        let mut t = coast_no_slip();
        t.speed_ms = 25.0;
        t.tire_slip_ratio = [30.0; 4];
        t.tire_combined_slip = [30.0; 4];
        for _ in 0..50 {
            let out = e.update(&t);
            assert_eq!(out[CH_LEFT_GRIP], 0);
            assert_eq!(out[CH_RIGHT_GRIP], 0);
        }
        let mut red = redline_straight();
        red.current_engine_rpm = 9_600.0;
        assert_eq!(e.update(&red)[CH_RIGHT_TRIGGER], 55);

        // Crash disabled: a massive impact is ignored and never counted.
        let mut e = engine_with(|c| c.crash_enabled = false);
        crash_warmup(&mut e);
        let mut hit = crash_plain_frame(1_000 + 20 * 33, 5.0);
        hit.acceleration = [0.0, 0.0, 250.0];
        assert_eq!(e.update(&hit), [0, 0, 0, 0]);
        assert_eq!(e.crash_trigger_count(), 0);
    }

    #[test]
    fn rumble_min_speed_kmh_controls_the_rumble_gate() {
        let level = |min_kmh: f32, speed_ms: f32| -> u8 {
            let mut e = engine_with(|c| c.rumble_min_speed_kmh = min_kmh);
            let mut t = coast_no_slip();
            t.speed_ms = speed_ms;
            t.surface_rumble = [0.8; 4];
            for _ in 0..80 {
                e.update(&t);
            }
            e.update(&t)[CH_LEFT_GRIP]
        };
        // Default 7.2 km/h (2.0 m/s): 4.5 m/s is mid-ramp and clearly above min_active.
        let default_level = level(7.2, 4.5);
        assert!(default_level > 30, "default={default_level}");
        // Higher threshold (20 km/h = 5.56 m/s) mutes the same speed.
        assert_eq!(level(20.0, 4.5), 0);
        // Lower threshold lets the same speed through stronger.
        let lower = level(0.0, 4.5);
        assert!(
            lower > default_level,
            "lower={lower} default={default_level}"
        );
    }

    #[test]
    fn default_preset_softens_abs_on_lt_keeps_rt_instant_and_quiets_rumble() {
        let cfg = Config::default();
        // Default / «Основной» preset with the new RT tuning and pulse shaping.
        assert_eq!(cfg.lt_attack, 1.0);
        assert_eq!(cfg.lt_release, 0.8);
        assert_eq!(cfg.lt_slew_up, 255.0);
        assert_eq!(cfg.lt_abs_pulse_hz, 7.5);
        assert_eq!(cfg.lt_abs_pulse_depth, 0.35);
        assert_eq!(cfg.lt_abs_pulse_shape, "sine");
        assert_eq!(cfg.lt_abs_pulse_duty, 0.50);
        assert_eq!(cfg.lt_gamma, 1.0);
        assert_eq!(cfg.rt_max, 140);
        assert_eq!(cfg.rt_min_active, 16);
        assert_eq!(cfg.rt_gamma, 1.6);
        assert_eq!(cfg.rt_attack, 1.0);
        assert_eq!(cfg.rt_release, 0.8);
        assert_eq!(cfg.rt_slew_up, 255.0);
        assert_eq!(cfg.lt_slip_full, 4.0);
        assert_eq!(cfg.rt_slip_full, 18.0);
        assert!(cfg.rpm_enabled);
        assert_eq!(cfg.rpm_start_ratio, 0.92);
        assert_eq!(cfg.rpm_full_ratio, 0.97);
        assert_eq!(cfg.rpm_rt_max, 75);
        assert_eq!(cfg.rpm_pulse_hz, 7.5);
        assert_eq!(cfg.rpm_pulse_depth, 0.35);
        assert_eq!(cfg.rpm_pulse_shape, "sine");
        assert_eq!(cfg.rpm_pulse_duty, 0.50);
        assert!(cfg.shift_pulse_enabled);
        assert_eq!(cfg.shift_pulse_strength, 140);
        assert_eq!(cfg.shift_pulse_ms, 65);
        assert_eq!(cfg.grip_rumble_gain, 0.5);
        assert_eq!(cfg.grip_gain, 1.1);
        assert_eq!(cfg.grip_attack, 0.36);
        assert_eq!(cfg.grip_release, 0.18);

        let mut e = HapticsEngine::from_config(&cfg);
        let hard = braking_full_slip();
        // Instant attack: the first tick already hits the pulse peak (95).
        assert_eq!(e.update(&hard)[CH_LEFT_TRIGGER], 95);
        let mut lt_min = 255u8;
        let mut lt_max = 0u8;
        for _ in 0..90 {
            let out = e.update(&hard);
            lt_min = lt_min.min(out[CH_LEFT_TRIGGER]);
            lt_max = lt_max.max(out[CH_LEFT_TRIGGER]);
            assert_eq!(out[CH_RIGHT_TRIGGER], 0);
        }
        assert!((lt_max >= 92 && lt_max <= 95), "default LT max={lt_max}");
        assert!(lt_min < lt_max, "default ABS pulse should modulate LT");
        assert!(lt_min >= 30, "default LT must never mute: {lt_min}");

        // RT: full rear wheelspin (slip 14) at the new Default tuning:
        // smoothstep(0.85,18,14) ~ 0.862 -> ^1.6 * 140 ~ 110, instant attack.
        let mut e = HapticsEngine::from_config(&cfg);
        let rt_spin = e.update(&wheelspin())[CH_RIGHT_TRIGGER];
        assert!(
            (104..=116).contains(&rt_spin),
            "default wheelspin RT was {rt_spin}"
        );

        // Default redline pulse (7.5 Hz, sine, depth 0.35) modulates RT without muting.
        let mut e = HapticsEngine::from_config(&cfg);
        let mut red = redline_straight();
        red.current_engine_rpm = 9_700.0; // 0.97 -> full 75
        let mut rpm_min = 255u8;
        let mut rpm_max = 0u8;
        for _ in 0..40 {
            let out = e.update(&red)[CH_RIGHT_TRIGGER];
            rpm_min = rpm_min.min(out);
            rpm_max = rpm_max.max(out);
        }
        assert!(rpm_max <= 75 && rpm_max >= 60, "default RPM max={rpm_max}");
        assert!(rpm_min < rpm_max, "default RPM pulse should modulate RT");
        assert!(
            rpm_min >= 30,
            "default RPM pulse must never mute: {rpm_min}"
        );

        // Default surface rumble: raw 0.20 is still filtered out by min_active,
        // 0.60 off-road gives a confident hum (~63), 1.0 kerb ~102.
        let level = |rumble: f32| -> u8 {
            let mut e = HapticsEngine::from_config(&cfg);
            let mut t = coast_no_slip();
            t.surface_rumble = [rumble; 4];
            for _ in 0..120 {
                e.update(&t);
            }
            e.update(&t)[CH_LEFT_GRIP]
        };
        assert_eq!(level(0.20), 0, "0.20 rumble stays below min_active");
        let strong = level(0.60);
        assert!(
            (56..=70).contains(&strong),
            "0.60 rumble with gain 0.5 -> {strong}"
        );
        let kerb = level(1.0);
        assert!(
            (96..=108).contains(&kerb),
            "1.0 rumble with gain 0.5 -> {kerb}"
        );

        // Crash side balance default 0.40 is asymmetric but not fully one-sided.
        let mut e = HapticsEngine::from_config(&cfg);
        crash_warmup(&mut e);
        let mut hit = crash_plain_frame(1_000 + 20 * 33, 30.0);
        hit.acceleration = [100.0, 0.0, 0.0];
        let out = e.update(&hit);
        assert_eq!(out[CH_LEFT_GRIP], 255);
        assert!(
            out[CH_RIGHT_GRIP] > 120 && out[CH_RIGHT_GRIP] < 160,
            "default crash side balance 0.40 -> right {}",
            out[CH_RIGHT_GRIP]
        );
    }

    #[test]
    fn default_abs_pulse_modulates_lt_at_7_5_hz_and_30_hz() {
        assert_eq!(Config::default().send_rate_hz, 30);
        let mut e = HapticsEngine::from_config(&Config::default());
        let hard = braking_full_slip();
        let mut min_out = 255u8;
        let mut max_out = 0u8;
        let mut outputs = Vec::new();
        for _ in 0..8 {
            let out = e.update(&hard)[CH_LEFT_TRIGGER];
            outputs.push(out);
            min_out = min_out.min(out);
            max_out = max_out.max(out);
        }
        // 7.5 Hz at 30 Hz = 4 ticks per period: 95 -> 82 -> 66 -> 78 -> 95...
        assert!(
            (64..=69).contains(&min_out),
            "default 7.5 Hz ABS pulse trough was {min_out} ({outputs:?})"
        );
        assert!(
            (93..=95).contains(&max_out),
            "default 7.5 Hz ABS pulse peak was {max_out} ({outputs:?})"
        );
        assert!(min_out < max_out);
        assert_eq!(outputs[0], 95, "first tick starts at pulse peak");
        assert_eq!(outputs[4], 95, "pulse repeats after 4 ticks at 30 Hz");
    }

    #[test]
    fn single_packet_suspension_impact_between_ticks_is_latched() {
        let mut e = engine();
        let base = coast_no_slip();
        // Warm up past the 0.5 s spawn blackout with constant suspension.
        for _ in 0..20 {
            assert_eq!(e.update(&base), [0, 0, 0, 0]);
        }
        // Two packets arrive between two 30 Hz ticks at 60 Hz spacing: the first
        // has a 5.5 cm right-side suspension jump, the second holds the new height.
        let mut spike = base.clone();
        spike.suspension_travel_m = [0.055, 0.110, 0.055, 0.110];
        spike.timestamp_ms = 16;
        let mut after = base.clone();
        after.suspension_travel_m = spike.suspension_travel_m;
        after.timestamp_ms = 33;
        e.observe_packet(&spike);
        e.observe_packet(&after);
        // The tick's own frame (`after`) has no delta; the latched spike must survive.
        let out = e.tick(&after);
        assert!(
            out[CH_RIGHT_GRIP] > 0,
            "right grip missed the 1-frame suspension spike: {out:?}"
        );
        assert_eq!(out[CH_LEFT_GRIP], 0, "left grip must stay silent: {out:?}");
    }

    #[test]
    fn single_packet_rumble_and_slip_spikes_between_ticks_are_latched() {
        // Rumble spike on the left wheels only.
        let mut e = engine();
        let base = coast_no_slip();
        let mut rumble = base.clone();
        rumble.surface_rumble = [1.0, 0.0, 1.0, 0.0];
        rumble.timestamp_ms = 16;
        let mut after = base.clone();
        after.timestamp_ms = 33;
        e.observe_packet(&rumble);
        e.observe_packet(&after);
        let out = e.tick(&after);
        assert!(
            out[CH_LEFT_GRIP] > 0,
            "left grip missed the 1-frame rumble spike: {out:?}"
        );
        assert_eq!(
            out[CH_RIGHT_GRIP], 0,
            "right grip must stay silent: {out:?}"
        );

        // Wheelspin / slip spike followed by a clean coast frame before the tick.
        let mut e = engine();
        let mut spin = wheelspin();
        spin.timestamp_ms = 16;
        let mut after = coast_no_slip();
        after.timestamp_ms = 33;
        e.observe_packet(&spin);
        e.observe_packet(&after);
        let out = e.tick(&after);
        assert_eq!(
            out[CH_RIGHT_TRIGGER], 80,
            "RT missed the 1-frame wheelspin spike: {out:?}"
        );
        assert!(
            out[CH_RIGHT_GRIP] > 0,
            "grips missed the 1-frame slip spike: {out:?}"
        );
    }

    #[test]
    fn packet_impact_handles_timestamp_wrap_and_ignores_gaps() {
        // Timestamp wraps through u32::MAX -> 0 with a valid 33 ms delta.
        let mut e = engine();
        let mut base = coast_no_slip();
        let last_warmup_ts = u32::MAX - 10;
        let mut ts = last_warmup_ts.wrapping_sub(19 * 33);
        for _ in 0..20 {
            base.timestamp_ms = ts;
            let _ = e.update(&base);
            ts = ts.wrapping_add(33);
        }
        let mut spike = base.clone();
        spike.suspension_travel_m = [0.110; 4];
        spike.timestamp_ms = 22; // 22 - (u32::MAX - 10) wraps to 33 ms
        assert_eq!(22u32.wrapping_sub(last_warmup_ts), 33);
        let out = e.update(&spike);
        assert!(
            out[CH_LEFT_GRIP] > 0 && out[CH_RIGHT_GRIP] > 0,
            "impact across TimestampMS wrap was lost: {out:?}"
        );

        // A pause / teleport gap (> 200 ms) and a zero delta must not create an impact.
        for gap in [0u32, 250u32] {
            let mut e = engine();
            let mut base = coast_no_slip();
            for i in 0..20u32 {
                base.timestamp_ms = 1_000 + i * 33;
                let _ = e.update(&base);
            }
            let mut spike = base.clone();
            spike.suspension_travel_m = [0.110; 4]; // 5.5 cm, below crash fallback 6.5 cm
            spike.timestamp_ms = base.timestamp_ms + gap;
            assert_eq!(
                e.update(&spike),
                [0, 0, 0, 0],
                "gap {gap} ms must not trigger a false impact"
            );
        }
    }

    #[test]
    fn crash_accel_estimator_handles_timestamp_wrap() {
        let mut est = CrashAccelEstimator::default();
        let mut a = crash_plain_frame(u32::MAX - 10, 20.0);
        a.acceleration = [0.0; 3];
        assert_eq!(est.update(&a), 0.0);
        let mut b = crash_plain_frame(23, 10.0); // dt = 34 ms across the wrap
        b.acceleration = [0.0; 3];
        let v = est.update(&b);
        assert!((v - 10.0 / 0.034).abs() < 1.0, "wrap speed drop -> {v}");
    }

    #[test]
    fn gear_11_is_ignored_by_shift_pulse_redline_and_limiter() {
        assert_eq!(forward_gear(0), None);
        assert_eq!(forward_gear(1), Some(1));
        assert_eq!(forward_gear(10), Some(10));
        assert_eq!(forward_gear(11), None);
        assert_eq!(forward_gear(255), None);

        let make = || {
            engine_with(|c| {
                c.shift_pulse_enabled = true;
                c.shift_pulse_strength = 45;
                c.shift_pulse_ms = 65; // 30 Hz: 2 ticks
                c.rt_attack = 1.0;
                c.rt_release = 1.0;
                c.rt_slew_up = 255.0;
            })
        };
        let step = |e: &mut HapticsEngine, gear: u8| -> u8 {
            e.update(&shift_frame(gear, 0.95))[CH_RIGHT_TRIGGER]
        };

        // 4 -> 11 -> 3 under throttle: no pulse on 11 and none on the downshift to 3.
        let mut e = make();
        assert_eq!(step(&mut e, 4), 0);
        assert_eq!(step(&mut e, 11), 0);
        assert_eq!(step(&mut e, 3), 0);
        assert_eq!(step(&mut e, 3), 0);

        // 3 -> 11 -> 4 under throttle: the upshift to 4 still pulses.
        let mut e = make();
        assert_eq!(step(&mut e, 3), 0);
        assert_eq!(step(&mut e, 11), 0);
        assert_eq!(step(&mut e, 4), 45);
        assert_eq!(step(&mut e, 4), 45);
        assert_eq!(step(&mut e, 4), 0);

        // No remembered forward gear: 11 -> 1 and 0 -> 1 never pulse.
        let mut e = make();
        assert_eq!(step(&mut e, 11), 0);
        assert_eq!(step(&mut e, 1), 0);
        assert_eq!(step(&mut e, 2), 45);
        let mut e = make();
        assert_eq!(step(&mut e, 0), 0);
        assert_eq!(step(&mut e, 1), 0);
        assert_eq!(step(&mut e, 2), 45);
    }

    #[test]
    fn smoothing_is_normalized_to_tick_duration_across_send_rates() {
        let hard = braking_full_slip(); // full-slip LT target = 95

        // No slew limit: two 60 Hz ticks match one 30 Hz tick for lt_attack = 0.5.
        let mut e30 = engine_with(|c| {
            c.send_rate_hz = 30;
            c.lt_attack = 0.5;
            c.lt_release = 1.0;
            c.lt_slew_up = 255.0;
        });
        let out30 = e30.update(&hard)[CH_LEFT_TRIGGER];
        let mut e60 = engine_with(|c| {
            c.send_rate_hz = 60;
            c.lt_attack = 0.5;
            c.lt_release = 1.0;
            c.lt_slew_up = 255.0;
        });
        let first = e60.update(&hard)[CH_LEFT_TRIGGER];
        let second = e60.update(&hard)[CH_LEFT_TRIGGER];
        assert!(
            (i32::from(second) - i32::from(out30)).abs() <= 1,
            "30 Hz one tick={out30}, 60 Hz two ticks={first}->{second}"
        );
        assert!(first < out30 && first > 0, "first 60 Hz tick={first}");

        // With slew limit 28: 30 Hz rises 28 per tick; 60 Hz rises 14 per tick.
        let mut s30 = engine_with(|c| {
            c.send_rate_hz = 30;
            c.lt_attack = 0.5;
            c.lt_slew_up = 28.0;
        });
        assert_eq!(s30.update(&hard)[CH_LEFT_TRIGGER], 28);
        let mut s60 = engine_with(|c| {
            c.send_rate_hz = 60;
            c.lt_attack = 0.5;
            c.lt_slew_up = 28.0;
        });
        assert_eq!(s60.update(&hard)[CH_LEFT_TRIGGER], 14);
        assert_eq!(s60.update(&hard)[CH_LEFT_TRIGGER], 28);
    }

    #[test]
    fn crash_side_balance_scales_left_right_asymmetry() {
        let hit_levels = |balance: f32| -> (u8, u8) {
            let mut e = engine_with(|c| c.crash_side_balance = balance);
            crash_warmup(&mut e);
            let mut hit = crash_plain_frame(1_000 + 20 * 33, 30.0);
            hit.acceleration = [100.0, 0.0, 0.0];
            let out = e.update(&hit);
            (out[CH_LEFT_GRIP], out[CH_RIGHT_GRIP])
        };
        let (l0, r0) = hit_levels(0.0);
        assert_eq!(l0, r0, "balance 0 must be symmetric");
        assert!(l0 > 150);
        let (l1, r1) = hit_levels(1.0);
        assert_eq!(l1, 255);
        assert_eq!(r1, 0);
        let (lh, rh) = hit_levels(0.5);
        assert_eq!(lh, 255);
        assert!(rh > 80 && rh < 140, "balance 0.5 right={rh}");
        assert!(r0 > rh && rh > r1);
    }
}
