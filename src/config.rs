//! Configuration file, sane clamping and mtime-based hot reload.
//!
//! Every field has a default and older `config.json` files load cleanly:
//! unknown keys are ignored, missing keys get defaults, and the legacy shared
//! `trigger_*` fields are used as a fallback for the new split LT/RT fields.

use serde::{Deserialize, Deserializer, Serialize};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

pub const MIN_SEND_HZ: u32 = 1;
pub const MAX_SEND_HZ: u32 = 240;
pub const MIN_GUI_SEND_HZ: u32 = 15;
pub const MAX_GUI_SEND_HZ: u32 = 60;
pub const MIN_UI_SCALE: u32 = 85;
pub const MAX_UI_SCALE: u32 = 130;
const MAX_TRIGGER_SLIP_DEADZONE: f32 = 15.0;
const MAX_GRIP_SLIP_DEADZONE: f32 = 49.0;
const MAX_SLIP_FULL: f32 = 50.0;

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(default)]
pub struct Config {
    /// UDP listen address for FH6 "Data Out". Never use 5200..=5300 (FH6 binds its own socket there).
    pub bind_addr: String,
    /// Maximum HID reports per second.
    pub send_rate_hz: u32,

    // ------------------------------------------------------------------
    // Pedal gates and slip thresholds
    // ------------------------------------------------------------------
    /// LT gate: brake pedal must be above this value.
    pub brake_deadzone: f32,
    /// RT gate: throttle pedal must be above this value.
    pub throttle_deadzone: f32,
    /// Braking/traction slip below this value is treated as grip (no trigger vibration).
    pub slip_deadzone: f32,
    /// Slip value at which LT reaches full raw strength.
    pub lt_slip_full: f32,
    /// Slip value at which RT reaches full raw strength.
    pub rt_slip_full: f32,

    // ------------------------------------------------------------------
    // Redline warning on RT: CurrentEngineRpm / EngineMaxRpm (straight, no slip)
    // ------------------------------------------------------------------
    /// Enable the redline RPM warning on RT.
    pub rpm_enabled: bool,
    /// RPM ratio where redline RT starts (Forza's visual red zone is ~0.86..0.95).
    pub rpm_start_ratio: f32,
    /// RPM ratio where redline RT reaches its ceiling `rpm_rt_max`.
    pub rpm_full_ratio: f32,
    /// Output ceiling for the redline component on RT, 0..255 (mixed with wheelspin via max).
    pub rpm_rt_max: u8,
    /// Optional redline pulse frequency in Hz; 0.0 = steady rising hum, 8.0 = soft modulation.
    pub rpm_pulse_hz: f32,
    /// Redline pulse depth: 0.0 = steady, 0.35 = soft (65..100%), 1.0 = full 0..100% modulation.
    pub rpm_pulse_depth: f32,
    /// Redline pulse shape: "sine" (smooth) or "square" (punch).
    pub rpm_pulse_shape: String,
    /// Redline pulse duty cycle for "square" (0.10..=0.90 on-time share).
    pub rpm_pulse_duty: f32,

    // ------------------------------------------------------------------
    // Gear shift pulse on RT (one-shot kick on an upshift under throttle)
    // ------------------------------------------------------------------
    /// Enable a short one-shot pulse on RT when the car upshifts under throttle.
    pub shift_pulse_enabled: bool,
    /// Shift pulse overlay output in 0..255 units; independent of `rt_max`.
    pub shift_pulse_strength: u8,
    /// Shift pulse duration in milliseconds.
    pub shift_pulse_ms: u64,

    // ------------------------------------------------------------------
    // Top-speed / limiter wall effect
    // ------------------------------------------------------------------
    /// Enable the top-speed wall effect.
    pub top_speed_enabled: bool,
    /// Speed (km/h) where the top-speed effect starts fading in.
    pub top_speed_start_kmh: f32,
    /// Speed (km/h) where the top-speed effect reaches full gain.
    pub top_speed_full_kmh: f32,
    /// Output gain of the top-speed effect, 0..255 units.
    pub top_speed_gain: u8,
    /// Where the top-speed effect is sent: "rt", "grips" or "both".
    pub top_speed_target: String,
    /// Boost the signal when the car is pinned at the limiter: top gear,
    /// full throttle, speed stops growing and RPM is close to the ceiling.
    pub top_speed_limiter_boost: bool,

    // ------------------------------------------------------------------
    // Crash impact overlay on L/R grips (does not alter normal grip smoothing)
    // ------------------------------------------------------------------
    /// Enable the crash impact envelope.
    pub crash_enabled: bool,
    /// crash_accel above this value (m/s²) starts/restarts the crash grip envelope.
    pub crash_accel_threshold: f32,
    /// crash_accel at which the crash envelope reaches its full ceiling.
    pub crash_accel_full: f32,
    /// Peak output ceiling for the crash overlay on L/R, 0..255 (0 disables the overlay).
    pub crash_grip_max: u8,
    /// How long the crash peak is held after a trigger, milliseconds.
    pub crash_hold_ms: u64,
    /// Linear decay time from the held peak down to zero, milliseconds.
    pub crash_decay_ms: u64,
    /// Raw suspension travel jump in metres that also triggers a crash (0.065 = 6.5 cm).
    pub crash_impact_threshold: f32,
    /// How strongly a side impact differs between left and right grips: 0.0 = symmetric,
    /// 1.0 = maximum difference (default 0.5).
    pub crash_side_balance: f32,

    // ------------------------------------------------------------------
    // Trigger motors (LT / RT): separate ceilings, split response and smoothing
    // ------------------------------------------------------------------
    /// Enable the brake / ABS feedback on LT.
    pub lt_enabled: bool,
    /// Enable the wheelspin feedback on RT.
    pub rt_slip_enabled: bool,

    /// Output ceiling for the left trigger (LT), 0..255.
    pub lt_max: u8,
    /// Output ceiling for the right trigger (RT), 0..255.
    pub rt_max: u8,

    /// LT outputs below this 0..255 value are forced to zero (default 8).
    pub lt_min_active: u8,
    /// LT response curve: output = raw^lt_gamma * lt_max (default 1.0).
    pub lt_gamma: f32,
    /// LT attack EMA coefficient (0.01..1, default 1.0 = no smoothing).
    pub lt_attack: f32,
    /// LT release EMA coefficient (0..1, default 0.8).
    pub lt_release: f32,
    /// Maximum LT increase per tick in 0..255 units (default 255 = no limit).
    pub lt_slew_up: f32,
    /// Optional ABS pulse frequency on LT in Hz; 0.0 = steady, 6..12 = soft pulsing (default 7.5).
    pub lt_abs_pulse_hz: f32,
    /// ABS pulse depth: 0.0 = steady, 0.35 = soft (65..100%), 1.0 = full 0..100% modulation.
    pub lt_abs_pulse_depth: f32,
    /// ABS pulse shape: "sine" (smooth) or "square" (punch).
    pub lt_abs_pulse_shape: String,
    /// ABS pulse duty cycle for "square" (0.10..=0.90 on-time share).
    pub lt_abs_pulse_duty: f32,

    /// RT outputs below this 0..255 value are forced to zero (default 16).
    pub rt_min_active: u8,
    /// RT response curve: output = raw^rt_gamma * rt_max (default 1.6).
    pub rt_gamma: f32,
    /// RT attack EMA coefficient (0.01..1, default 1.0 = no smoothing).
    pub rt_attack: f32,
    /// RT release EMA coefficient (0..1, default 0.8).
    pub rt_release: f32,
    /// Maximum RT increase per tick in 0..255 units (default 255 = no limit).
    pub rt_slew_up: f32,

    // ------------------------------------------------------------------
    // Grip motors (L / R): high ceiling, rumble strips + impacts + drift slip
    // ------------------------------------------------------------------
    /// Enable SurfaceRumble / rumble-strip feedback on L/R.
    pub rumble_enabled: bool,
    /// Enable suspension impact feedback on L/R.
    pub impact_enabled: bool,
    /// Enable drift/slip feedback on L/R.
    pub drift_enabled: bool,
    /// Speed (km/h) below which SurfaceRumble is muted (7.2 km/h = 2.0 m/s).
    pub rumble_min_speed_kmh: f32,
    /// How strongly drift separates left and right grips: 0.0 = symmetric, 1.0 = max by side.
    pub drift_side_balance: f32,
    /// Ignore suspension impacts / crash triggers for this long after IsRaceOn 0 -> 1 (ms).
    pub spawn_ignore_ms: u64,

    /// Output ceiling for the left/right grips, 0..255.
    pub grip_max: u8,
    /// Grip outputs below this 0..255 value are forced to zero / decayed to zero.
    pub grip_min_active: u8,
    /// Response curve for grips: output = raw^grip_gamma * grip_max.
    pub grip_gamma: f32,
    /// Noise floor for raw SurfaceRumble (gated at this value) and normalized impacts (0..1).
    pub grip_deadzone: f32,
    /// Master gain for the L/R grip channel. Set to 0.0 to disable both grips completely.
    pub grip_gain: f32,
    /// Grip contribution from SurfaceRumble / WheelOnRumbleStrip.
    pub grip_rumble_gain: f32,
    /// Grip contribution from fast suspension travel changes (bumps, landings).
    pub grip_impact_gain: f32,
    /// Suspension travel delta (metres per frame) that maps to a full-strength impact signal.
    pub impact_full_m: f32,
    /// Grip attack EMA coefficient (0.01..1, higher = faster rise toward a stronger target).
    pub grip_attack: f32,
    /// Grip release EMA coefficient (0..1, higher = faster fall toward a weaker target / zero).
    pub grip_release: f32,
    /// Drift/slip below this value does not drive the grips.
    pub grip_slip_deadzone: f32,
    /// Drift/slip value at which the grip_slip component reaches full strength.
    pub grip_slip_full: f32,
    /// Weight of the drift/slip component in the grip mix (0 = disable drift feedback).
    pub grip_slip_gain: f32,

    // ------------------------------------------------------------------
    // Safety, transport and HID protocol
    // ------------------------------------------------------------------
    /// Stop sending non-zero values if no valid UDP packet arrived for this long.
    pub watchdog_ms: u64,
    /// Repeat the last report at least this often ONLY while at least one motor is > 0.
    pub keepalive_ms: u64,
    /// Send a new HID packet only if some motor changed by at least this many units
    /// (0..255). Zero <-> non-zero transitions are always sent immediately.
    pub hid_min_delta: u8,
    /// Duplicate every log line to `vader5-fh6.log` next to the exe (rotates at 5 MB).
    pub log_file: bool,
    /// USB/HID vendor ID of the controller (default 0x37D7 = Flydigi).
    pub vid: u16,
    /// USB/HID product ID of the controller (default 0x2401 = Vader 5 Pro).
    pub pid: u16,
    /// First byte of the 33-byte Windows HID write: 0 for unnumbered Vader 5 reports, 3 for experiments.
    pub report_id: u8,
    /// Put sum(buf[3..9]) & 0xFF into buf[9]. Disabled for stock 7.1.5.4 over the 2.4G dongle.
    pub with_checksum: bool,

    // ------------------------------------------------------------------
    // Desktop GUI preferences
    // ------------------------------------------------------------------
    /// GUI palette: "dark" (default, monochrome) or "light" (monochrome).
    pub ui_theme: String,
    /// GUI font preset: "google_sans" (default), "jetbrains_mono" or "system".
    pub ui_font: String,
    /// GUI language: "ru" (default) or "en".
    pub ui_lang: String,
    /// GUI scale in percent, 85..130.
    pub ui_scale_percent: u32,
    /// Smooth GUI animations (switches, tabs, motor bars).
    pub ui_animations: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            bind_addr: "127.0.0.1:20440".to_string(),
            send_rate_hz: 30,

            brake_deadzone: 0.08,
            throttle_deadzone: 0.08,
            slip_deadzone: 0.85,
            lt_slip_full: 4.0,
            rt_slip_full: 18.0,

            rpm_enabled: true,
            rpm_start_ratio: 0.92,
            rpm_full_ratio: 0.97,
            rpm_rt_max: 75,
            rpm_pulse_hz: 7.5,
            rpm_pulse_depth: 0.35,
            rpm_pulse_shape: "sine".to_string(),
            rpm_pulse_duty: 0.50,

            shift_pulse_enabled: true,
            shift_pulse_strength: 140,
            shift_pulse_ms: 65,

            top_speed_enabled: false,
            top_speed_start_kmh: 280.0,
            top_speed_full_kmh: 360.0,
            top_speed_gain: 25,
            top_speed_target: "rt".to_string(),
            top_speed_limiter_boost: true,

            crash_enabled: true,
            crash_accel_threshold: 42.0,
            crash_accel_full: 130.0,
            crash_grip_max: 255,
            crash_hold_ms: 65,
            crash_decay_ms: 160,
            crash_impact_threshold: 0.065,
            crash_side_balance: 0.40,

            lt_enabled: true,
            rt_slip_enabled: true,

            // Default preset: readable 7.5 Hz ABS pulse and a stronger RT channel
            // with shaped/pulsing redline and an upshift kick independent of rt_max.
            lt_max: 95,
            rt_max: 140,
            lt_min_active: 8,
            lt_gamma: 1.0,
            lt_attack: 1.0,
            lt_release: 0.8,
            lt_slew_up: 255.0,
            lt_abs_pulse_hz: 7.5,
            lt_abs_pulse_depth: 0.35,
            lt_abs_pulse_shape: "sine".to_string(),
            lt_abs_pulse_duty: 0.50,
            rt_min_active: 16,
            rt_gamma: 1.6,
            rt_attack: 1.0,
            rt_release: 0.8,
            rt_slew_up: 255.0,

            rumble_enabled: true,
            impact_enabled: true,
            drift_enabled: true,
            rumble_min_speed_kmh: 7.2,
            drift_side_balance: 0.65,
            spawn_ignore_ms: 500,

            grip_max: 210,
            grip_min_active: 22,
            grip_gamma: 1.2,
            grip_deadzone: 0.04,
            grip_gain: 1.1,
            grip_rumble_gain: 0.5,
            grip_impact_gain: 1.1,
            impact_full_m: 0.055,
            grip_attack: 0.36,
            grip_release: 0.18,
            grip_slip_deadzone: 1.1,
            grip_slip_full: 16.0,
            grip_slip_gain: 0.85,

            watchdog_ms: 250,
            keepalive_ms: 1000,
            hid_min_delta: 3,
            log_file: true,
            vid: 0x37D7,
            pid: 0x2401,
            report_id: 0,
            with_checksum: false,

            ui_theme: "dark".to_string(),
            ui_font: "google_sans".to_string(),
            ui_lang: "ru".to_string(),
            ui_scale_percent: 100,
            ui_animations: true,
        }
    }
}

fn finite_or(v: f32, fallback: f32) -> f32 {
    if v.is_finite() {
        v
    } else {
        fallback
    }
}

/// Migration helper: if a split LT/RT field is absent but the old shared
/// `trigger_*` field is present, use the old value as the fallback.
fn migrate_legacy_trigger_fields(value: &mut serde_json::Value) {
    let Some(obj) = value.as_object_mut() else {
        return;
    };
    const FIELDS: [&str; 5] = ["attack", "release", "slew_up", "min_active", "gamma"];
    for field in FIELDS {
        let legacy = format!("trigger_{field}");
        let Some(old) = obj.get(&legacy).cloned() else {
            continue;
        };
        for prefix in ["lt", "rt"] {
            let new_key = format!("{prefix}_{field}");
            if !obj.contains_key(&new_key) {
                obj.insert(new_key, old.clone());
            }
        }
    }
}

impl<'de> Deserialize<'de> for Config {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let mut value = serde_json::Value::deserialize(deserializer)?;
        migrate_legacy_trigger_fields(&mut value);
        let de: ConfigDe = serde_json::from_value(value).map_err(serde::de::Error::custom)?;
        Ok(de.into())
    }
}

/// Deserialization mirror of [`Config`] with `#[serde(default)]`. Kept private so
/// custom migration can run before parsing; any field mismatch is a compile error
/// in the `From` implementation below.
#[derive(Deserialize)]
#[serde(default)]
struct ConfigDe {
    bind_addr: String,
    send_rate_hz: u32,
    brake_deadzone: f32,
    throttle_deadzone: f32,
    slip_deadzone: f32,
    lt_slip_full: f32,
    rt_slip_full: f32,
    rpm_enabled: bool,
    rpm_start_ratio: f32,
    rpm_full_ratio: f32,
    rpm_rt_max: u8,
    rpm_pulse_hz: f32,
    rpm_pulse_depth: f32,
    rpm_pulse_shape: String,
    rpm_pulse_duty: f32,
    shift_pulse_enabled: bool,
    shift_pulse_strength: u8,
    shift_pulse_ms: u64,
    top_speed_enabled: bool,
    top_speed_start_kmh: f32,
    top_speed_full_kmh: f32,
    top_speed_gain: u8,
    top_speed_target: String,
    top_speed_limiter_boost: bool,
    crash_enabled: bool,
    crash_accel_threshold: f32,
    crash_accel_full: f32,
    crash_grip_max: u8,
    crash_hold_ms: u64,
    crash_decay_ms: u64,
    crash_impact_threshold: f32,
    crash_side_balance: f32,
    lt_enabled: bool,
    rt_slip_enabled: bool,
    lt_max: u8,
    rt_max: u8,
    lt_min_active: u8,
    lt_gamma: f32,
    lt_attack: f32,
    lt_release: f32,
    lt_slew_up: f32,
    lt_abs_pulse_hz: f32,
    lt_abs_pulse_depth: f32,
    lt_abs_pulse_shape: String,
    lt_abs_pulse_duty: f32,
    rt_min_active: u8,
    rt_gamma: f32,
    rt_attack: f32,
    rt_release: f32,
    rt_slew_up: f32,
    rumble_enabled: bool,
    impact_enabled: bool,
    drift_enabled: bool,
    rumble_min_speed_kmh: f32,
    drift_side_balance: f32,
    spawn_ignore_ms: u64,
    grip_max: u8,
    grip_min_active: u8,
    grip_gamma: f32,
    grip_deadzone: f32,
    grip_gain: f32,
    grip_rumble_gain: f32,
    grip_impact_gain: f32,
    impact_full_m: f32,
    grip_attack: f32,
    grip_release: f32,
    grip_slip_deadzone: f32,
    grip_slip_full: f32,
    grip_slip_gain: f32,
    watchdog_ms: u64,
    keepalive_ms: u64,
    hid_min_delta: u8,
    log_file: bool,
    vid: u16,
    pid: u16,
    report_id: u8,
    with_checksum: bool,
    ui_theme: String,
    ui_font: String,
    ui_lang: String,
    ui_scale_percent: u32,
    ui_animations: bool,
}

impl Default for ConfigDe {
    fn default() -> Self {
        let c = Config::default();
        Self {
            bind_addr: c.bind_addr,
            send_rate_hz: c.send_rate_hz,
            brake_deadzone: c.brake_deadzone,
            throttle_deadzone: c.throttle_deadzone,
            slip_deadzone: c.slip_deadzone,
            lt_slip_full: c.lt_slip_full,
            rt_slip_full: c.rt_slip_full,
            rpm_enabled: c.rpm_enabled,
            rpm_start_ratio: c.rpm_start_ratio,
            rpm_full_ratio: c.rpm_full_ratio,
            rpm_rt_max: c.rpm_rt_max,
            rpm_pulse_hz: c.rpm_pulse_hz,
            rpm_pulse_depth: c.rpm_pulse_depth,
            rpm_pulse_shape: c.rpm_pulse_shape,
            rpm_pulse_duty: c.rpm_pulse_duty,
            shift_pulse_enabled: c.shift_pulse_enabled,
            shift_pulse_strength: c.shift_pulse_strength,
            shift_pulse_ms: c.shift_pulse_ms,
            top_speed_enabled: c.top_speed_enabled,
            top_speed_start_kmh: c.top_speed_start_kmh,
            top_speed_full_kmh: c.top_speed_full_kmh,
            top_speed_gain: c.top_speed_gain,
            top_speed_target: c.top_speed_target,
            top_speed_limiter_boost: c.top_speed_limiter_boost,
            crash_enabled: c.crash_enabled,
            crash_accel_threshold: c.crash_accel_threshold,
            crash_accel_full: c.crash_accel_full,
            crash_grip_max: c.crash_grip_max,
            crash_hold_ms: c.crash_hold_ms,
            crash_decay_ms: c.crash_decay_ms,
            crash_impact_threshold: c.crash_impact_threshold,
            crash_side_balance: c.crash_side_balance,
            lt_enabled: c.lt_enabled,
            rt_slip_enabled: c.rt_slip_enabled,
            lt_max: c.lt_max,
            rt_max: c.rt_max,
            lt_min_active: c.lt_min_active,
            lt_gamma: c.lt_gamma,
            lt_attack: c.lt_attack,
            lt_release: c.lt_release,
            lt_slew_up: c.lt_slew_up,
            lt_abs_pulse_hz: c.lt_abs_pulse_hz,
            lt_abs_pulse_depth: c.lt_abs_pulse_depth,
            lt_abs_pulse_shape: c.lt_abs_pulse_shape,
            lt_abs_pulse_duty: c.lt_abs_pulse_duty,
            rt_min_active: c.rt_min_active,
            rt_gamma: c.rt_gamma,
            rt_attack: c.rt_attack,
            rt_release: c.rt_release,
            rt_slew_up: c.rt_slew_up,
            rumble_enabled: c.rumble_enabled,
            impact_enabled: c.impact_enabled,
            drift_enabled: c.drift_enabled,
            rumble_min_speed_kmh: c.rumble_min_speed_kmh,
            drift_side_balance: c.drift_side_balance,
            spawn_ignore_ms: c.spawn_ignore_ms,
            grip_max: c.grip_max,
            grip_min_active: c.grip_min_active,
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
            watchdog_ms: c.watchdog_ms,
            keepalive_ms: c.keepalive_ms,
            hid_min_delta: c.hid_min_delta,
            log_file: c.log_file,
            vid: c.vid,
            pid: c.pid,
            report_id: c.report_id,
            with_checksum: c.with_checksum,
            ui_theme: c.ui_theme,
            ui_font: c.ui_font,
            ui_lang: c.ui_lang,
            ui_scale_percent: c.ui_scale_percent,
            ui_animations: c.ui_animations,
        }
    }
}

impl From<ConfigDe> for Config {
    fn from(d: ConfigDe) -> Self {
        Self {
            bind_addr: d.bind_addr,
            send_rate_hz: d.send_rate_hz,
            brake_deadzone: d.brake_deadzone,
            throttle_deadzone: d.throttle_deadzone,
            slip_deadzone: d.slip_deadzone,
            lt_slip_full: d.lt_slip_full,
            rt_slip_full: d.rt_slip_full,
            rpm_enabled: d.rpm_enabled,
            rpm_start_ratio: d.rpm_start_ratio,
            rpm_full_ratio: d.rpm_full_ratio,
            rpm_rt_max: d.rpm_rt_max,
            rpm_pulse_hz: d.rpm_pulse_hz,
            rpm_pulse_depth: d.rpm_pulse_depth,
            rpm_pulse_shape: d.rpm_pulse_shape,
            rpm_pulse_duty: d.rpm_pulse_duty,
            shift_pulse_enabled: d.shift_pulse_enabled,
            shift_pulse_strength: d.shift_pulse_strength,
            shift_pulse_ms: d.shift_pulse_ms,
            top_speed_enabled: d.top_speed_enabled,
            top_speed_start_kmh: d.top_speed_start_kmh,
            top_speed_full_kmh: d.top_speed_full_kmh,
            top_speed_gain: d.top_speed_gain,
            top_speed_target: d.top_speed_target,
            top_speed_limiter_boost: d.top_speed_limiter_boost,
            crash_enabled: d.crash_enabled,
            crash_accel_threshold: d.crash_accel_threshold,
            crash_accel_full: d.crash_accel_full,
            crash_grip_max: d.crash_grip_max,
            crash_hold_ms: d.crash_hold_ms,
            crash_decay_ms: d.crash_decay_ms,
            crash_impact_threshold: d.crash_impact_threshold,
            crash_side_balance: d.crash_side_balance,
            lt_enabled: d.lt_enabled,
            rt_slip_enabled: d.rt_slip_enabled,
            lt_max: d.lt_max,
            rt_max: d.rt_max,
            lt_min_active: d.lt_min_active,
            lt_gamma: d.lt_gamma,
            lt_attack: d.lt_attack,
            lt_release: d.lt_release,
            lt_slew_up: d.lt_slew_up,
            lt_abs_pulse_hz: d.lt_abs_pulse_hz,
            lt_abs_pulse_depth: d.lt_abs_pulse_depth,
            lt_abs_pulse_shape: d.lt_abs_pulse_shape,
            lt_abs_pulse_duty: d.lt_abs_pulse_duty,
            rt_min_active: d.rt_min_active,
            rt_gamma: d.rt_gamma,
            rt_attack: d.rt_attack,
            rt_release: d.rt_release,
            rt_slew_up: d.rt_slew_up,
            rumble_enabled: d.rumble_enabled,
            impact_enabled: d.impact_enabled,
            drift_enabled: d.drift_enabled,
            rumble_min_speed_kmh: d.rumble_min_speed_kmh,
            drift_side_balance: d.drift_side_balance,
            spawn_ignore_ms: d.spawn_ignore_ms,
            grip_max: d.grip_max,
            grip_min_active: d.grip_min_active,
            grip_gamma: d.grip_gamma,
            grip_deadzone: d.grip_deadzone,
            grip_gain: d.grip_gain,
            grip_rumble_gain: d.grip_rumble_gain,
            grip_impact_gain: d.grip_impact_gain,
            impact_full_m: d.impact_full_m,
            grip_attack: d.grip_attack,
            grip_release: d.grip_release,
            grip_slip_deadzone: d.grip_slip_deadzone,
            grip_slip_full: d.grip_slip_full,
            grip_slip_gain: d.grip_slip_gain,
            watchdog_ms: d.watchdog_ms,
            keepalive_ms: d.keepalive_ms,
            hid_min_delta: d.hid_min_delta,
            log_file: d.log_file,
            vid: d.vid,
            pid: d.pid,
            report_id: d.report_id,
            with_checksum: d.with_checksum,
            ui_theme: d.ui_theme,
            ui_font: d.ui_font,
            ui_lang: d.ui_lang,
            ui_scale_percent: d.ui_scale_percent,
            ui_animations: d.ui_animations,
        }
    }
}

impl Config {
    /// Clamp every value into a safe working range. Reloads and user edits cannot
    /// produce a divide-by-zero, a 0 Hz loop, inverted curves or out-of-range HID bytes.
    pub fn sanitized(mut self) -> Self {
        let defaults = Config::default();

        self.bind_addr = self.bind_addr.trim().to_string();
        if self.bind_addr.is_empty() {
            self.bind_addr = defaults.bind_addr;
        }
        self.send_rate_hz = self.send_rate_hz.clamp(MIN_SEND_HZ, MAX_SEND_HZ);

        // Pedal gates and trigger slip thresholds.
        self.brake_deadzone =
            finite_or(self.brake_deadzone, defaults.brake_deadzone).clamp(0.0, 0.9);
        self.throttle_deadzone =
            finite_or(self.throttle_deadzone, defaults.throttle_deadzone).clamp(0.0, 0.9);
        self.slip_deadzone = finite_or(self.slip_deadzone, defaults.slip_deadzone)
            .clamp(0.0, MAX_TRIGGER_SLIP_DEADZONE);
        let trigger_slip_floor = (self.slip_deadzone + 0.05).min(MAX_SLIP_FULL);
        self.lt_slip_full = finite_or(self.lt_slip_full, defaults.lt_slip_full)
            .clamp(trigger_slip_floor, MAX_SLIP_FULL);
        self.rt_slip_full = finite_or(self.rt_slip_full, defaults.rt_slip_full)
            .clamp(trigger_slip_floor, MAX_SLIP_FULL);

        // Redline RT: ratio thresholds, ceiling and optional pulse modulation.
        self.rpm_start_ratio =
            finite_or(self.rpm_start_ratio, defaults.rpm_start_ratio).clamp(0.05, 1.0);
        self.rpm_full_ratio = finite_or(self.rpm_full_ratio, defaults.rpm_full_ratio)
            .clamp((self.rpm_start_ratio + 0.01).min(1.5), 1.5);
        self.rpm_pulse_hz = finite_or(self.rpm_pulse_hz, defaults.rpm_pulse_hz).clamp(0.0, 40.0);
        self.rpm_pulse_depth =
            finite_or(self.rpm_pulse_depth, defaults.rpm_pulse_depth).clamp(0.0, 1.0);
        self.rpm_pulse_shape = normalize_pulse_shape(&self.rpm_pulse_shape);
        self.rpm_pulse_duty =
            finite_or(self.rpm_pulse_duty, defaults.rpm_pulse_duty).clamp(0.10, 0.90);

        // Shift pulse.
        self.shift_pulse_ms = self.shift_pulse_ms.clamp(0, 1000);

        // Top-speed wall.
        self.top_speed_start_kmh =
            finite_or(self.top_speed_start_kmh, defaults.top_speed_start_kmh).clamp(40.0, 600.0);
        self.top_speed_full_kmh = finite_or(self.top_speed_full_kmh, defaults.top_speed_full_kmh)
            .clamp((self.top_speed_start_kmh + 5.0).min(1000.0), 1000.0);
        let target = self.top_speed_target.trim().to_ascii_lowercase();
        self.top_speed_target = match target.as_str() {
            "rt" => "rt".to_string(),
            "grips" => "grips".to_string(),
            "both" => "both".to_string(),
            _ => defaults.top_speed_target,
        };

        // Crash overlay: thresholds, ceiling, hold/decay times and suspension fallback.
        self.crash_accel_threshold =
            finite_or(self.crash_accel_threshold, defaults.crash_accel_threshold)
                .clamp(1.0, 1000.0);
        let crash_full_floor = (self.crash_accel_threshold + 1.0).min(2000.0);
        self.crash_accel_full = finite_or(self.crash_accel_full, defaults.crash_accel_full)
            .clamp(crash_full_floor, 2000.0);
        self.crash_hold_ms = self.crash_hold_ms.clamp(0, 2000);
        self.crash_decay_ms = self.crash_decay_ms.clamp(0, 2000);
        self.crash_impact_threshold =
            finite_or(self.crash_impact_threshold, defaults.crash_impact_threshold)
                .clamp(0.001, 1.0);
        self.crash_side_balance =
            finite_or(self.crash_side_balance, defaults.crash_side_balance).clamp(0.0, 1.0);

        // Split trigger channels: LT, RT and grips each have their own response and smoothing.
        self.lt_min_active = self.lt_min_active.min(self.lt_max);
        self.rt_min_active = self.rt_min_active.min(self.rt_max);
        self.lt_gamma = finite_or(self.lt_gamma, defaults.lt_gamma).clamp(0.1, 6.0);
        self.rt_gamma = finite_or(self.rt_gamma, defaults.rt_gamma).clamp(0.1, 6.0);
        // attack=0 would stick forever at the start floor, so keep a tiny positive step.
        self.lt_attack = finite_or(self.lt_attack, defaults.lt_attack).clamp(0.01, 1.0);
        self.rt_attack = finite_or(self.rt_attack, defaults.rt_attack).clamp(0.01, 1.0);
        self.lt_release = finite_or(self.lt_release, defaults.lt_release).clamp(0.0, 1.0);
        self.rt_release = finite_or(self.rt_release, defaults.rt_release).clamp(0.0, 1.0);
        self.lt_slew_up = finite_or(self.lt_slew_up, defaults.lt_slew_up).clamp(0.0, 255.0);
        self.rt_slew_up = finite_or(self.rt_slew_up, defaults.rt_slew_up).clamp(0.0, 255.0);
        self.lt_abs_pulse_hz =
            finite_or(self.lt_abs_pulse_hz, defaults.lt_abs_pulse_hz).clamp(0.0, 40.0);
        self.lt_abs_pulse_depth =
            finite_or(self.lt_abs_pulse_depth, defaults.lt_abs_pulse_depth).clamp(0.0, 1.0);
        self.lt_abs_pulse_shape = normalize_pulse_shape(&self.lt_abs_pulse_shape);
        self.lt_abs_pulse_duty =
            finite_or(self.lt_abs_pulse_duty, defaults.lt_abs_pulse_duty).clamp(0.10, 0.90);

        // Grip toggles and drift balance.
        self.rumble_min_speed_kmh =
            finite_or(self.rumble_min_speed_kmh, defaults.rumble_min_speed_kmh).clamp(0.0, 200.0);
        self.drift_side_balance =
            finite_or(self.drift_side_balance, defaults.drift_side_balance).clamp(0.0, 1.0);
        self.spawn_ignore_ms = self.spawn_ignore_ms.clamp(0, 5000);

        // Grip channel: high ceiling, strong gain, smoothing and drift slip.
        self.grip_min_active = self.grip_min_active.min(self.grip_max);
        self.grip_gamma = finite_or(self.grip_gamma, defaults.grip_gamma).clamp(0.1, 6.0);
        self.grip_deadzone = finite_or(self.grip_deadzone, defaults.grip_deadzone).clamp(0.0, 0.9);
        self.grip_gain = finite_or(self.grip_gain, defaults.grip_gain).clamp(0.0, 10.0);
        self.grip_rumble_gain =
            finite_or(self.grip_rumble_gain, defaults.grip_rumble_gain).clamp(0.0, 5.0);
        self.grip_impact_gain =
            finite_or(self.grip_impact_gain, defaults.grip_impact_gain).clamp(0.0, 5.0);
        self.impact_full_m =
            finite_or(self.impact_full_m, defaults.impact_full_m).clamp(0.0005, 1.0);
        self.grip_attack = finite_or(self.grip_attack, defaults.grip_attack).clamp(0.01, 1.0);
        self.grip_release = finite_or(self.grip_release, defaults.grip_release).clamp(0.0, 1.0);

        self.grip_slip_deadzone = finite_or(self.grip_slip_deadzone, defaults.grip_slip_deadzone)
            .clamp(0.0, MAX_GRIP_SLIP_DEADZONE);
        let grip_slip_floor = (self.grip_slip_deadzone + 0.05).min(MAX_SLIP_FULL);
        self.grip_slip_full = finite_or(self.grip_slip_full, defaults.grip_slip_full)
            .clamp(grip_slip_floor, MAX_SLIP_FULL);
        self.grip_slip_gain =
            finite_or(self.grip_slip_gain, defaults.grip_slip_gain).clamp(0.0, 5.0);

        // Safety, transport and HID protocol.
        self.watchdog_ms = self.watchdog_ms.clamp(30, 10_000);
        self.keepalive_ms = self.keepalive_ms.clamp(20, 10_000);
        if self.vid == 0 {
            self.vid = defaults.vid;
        }
        if self.pid == 0 {
            self.pid = defaults.pid;
        }

        // GUI preferences.
        self.ui_theme = match self.ui_theme.trim().to_ascii_lowercase().as_str() {
            "light" => "light".to_string(),
            _ => "dark".to_string(),
        };
        self.ui_font = match self.ui_font.trim().to_ascii_lowercase().as_str() {
            "jetbrains_mono" => "jetbrains_mono".to_string(),
            "system" => "system".to_string(),
            _ => "google_sans".to_string(),
        };
        self.ui_lang = match self.ui_lang.trim().to_ascii_lowercase().as_str() {
            "en" => "en".to_string(),
            _ => "ru".to_string(),
        };
        self.ui_scale_percent = self.ui_scale_percent.clamp(MIN_UI_SCALE, MAX_UI_SCALE);

        self
    }

    /// Writes this config as pretty JSON with a trailing newline.
    pub fn to_json_pretty(&self) -> Result<String, String> {
        let mut text = serde_json::to_string_pretty(self)
            .map_err(|e| format!("сериализация config.json: {e}"))?;
        text.push('\n');
        Ok(text)
    }
}

fn strip_bom(text: &str) -> &str {
    text.strip_prefix('\u{feff}').unwrap_or(text)
}

fn normalize_pulse_shape(value: &str) -> String {
    match value.trim().to_ascii_lowercase().as_str() {
        "square" => "square".to_string(),
        _ => "sine".to_string(),
    }
}

/// Parses JSON text (tolerating a UTF-8 BOM) with legacy field migration and clamping.
pub fn parse_str(text: &str) -> Result<Config, String> {
    let parsed: Config =
        serde_json::from_str(strip_bom(text)).map_err(|e| format!("некорректный JSON: {e}"))?;
    Ok(parsed.sanitized())
}

pub fn load(path: &Path) -> Result<Config, String> {
    let text = fs::read_to_string(path)
        .map_err(|e| format!("не удалось прочитать {}: {e}", path.display()))?;
    parse_str(&text).map_err(|e| format!("{e} в {}", path.display()))
}

/// Saves the config as pretty JSON, creating parent directories when needed.
/// The write is atomic: data goes to `config.json.<pid>.tmp` in the same
/// directory (flush + sync_all, file closed), then renamed over the target.
/// A failed write removes the temporary file and leaves the old config intact.
pub fn save(path: &Path, config: &Config) -> Result<(), String> {
    let parent = path.parent().filter(|p| !p.as_os_str().is_empty());
    if let Some(parent) = parent {
        fs::create_dir_all(parent)
            .map_err(|e| format!("не удалось создать {}: {e}", parent.display()))?;
    }
    let text = config.to_json_pretty()?;
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("config.json");
    let tmp_name = format!("{file_name}.{}.tmp", std::process::id());
    let tmp_path = match parent {
        Some(parent) => parent.join(&tmp_name),
        None => PathBuf::from(&tmp_name),
    };
    let write_result = (|| -> std::io::Result<()> {
        let mut file = fs::File::create(&tmp_path)?;
        file.write_all(text.as_bytes())?;
        file.flush()?;
        file.sync_all()?;
        Ok(())
    })();
    if let Err(e) = write_result {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!("не удалось записать {}: {e}", path.display()));
    }
    if let Err(e) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!("не удалось заменить {}: {e}", path.display()));
    }
    Ok(())
}

/// Automatic save on exit. A file that exists but cannot be loaded (typo in a
/// hand edit) is left untouched; returns `Ok(false)` in that case. The explicit
/// "Save" button keeps using [`save`] and may overwrite it.
pub fn save_on_exit(path: &Path, config: &Config) -> Result<bool, String> {
    if path.exists() && load(path).is_err() {
        return Ok(false);
    }
    save(path, config).map(|()| true)
}

pub fn write_default_if_missing(path: &Path) -> Result<bool, String> {
    if path.exists() {
        return Ok(false);
    }
    save(path, &Config::default())?;
    Ok(true)
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct FileStamp {
    modified: Option<SystemTime>,
    len: u64,
}

fn file_stamp(path: &Path) -> Option<FileStamp> {
    let meta = fs::metadata(path).ok()?;
    Some(FileStamp {
        modified: meta.modified().ok(),
        len: meta.len(),
    })
}

/// Checks config.json's modification time at most once per second.
pub struct ConfigWatcher {
    path: PathBuf,
    stamp: Option<FileStamp>,
    last_check: Instant,
}

impl ConfigWatcher {
    pub fn new(path: PathBuf) -> Self {
        let stamp = file_stamp(&path);
        Self {
            path,
            stamp,
            last_check: Instant::now(),
        }
    }

    /// Forgets the current file stamp so the next poll re-reads even if mtime did not change
    /// (used after GUI saves or external apply).
    pub fn touch(&mut self) {
        self.stamp = None;
        self.last_check = Instant::now();
    }

    /// Synchronizes the watcher after the app itself wrote `config.json`, so
    /// the next poll does not mistake the fresh file for an external edit.
    pub fn mark_saved(&mut self) {
        self.stamp = file_stamp(&self.path);
        self.last_check = Instant::now();
    }

    /// Re-reads the file only when its timestamp/size changed. A parse error keeps
    /// the previous configuration in the caller and is reported exactly once per edit.
    pub fn poll(&mut self) -> Option<Result<Config, String>> {
        let now = Instant::now();
        if now.duration_since(self.last_check) < Duration::from_secs(1) {
            return None;
        }
        self.last_check = now;

        let new_stamp = file_stamp(&self.path);
        if new_stamp == self.stamp {
            return None;
        }
        let missing = new_stamp.is_none();
        self.stamp = new_stamp;

        if missing {
            return Some(Err(format!(
                "{} удалён или недоступен; оставляю прежний конфиг",
                self.path.display()
            )));
        }
        Some(load(&self.path))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_sane() {
        let c = Config::default();
        assert_eq!(c.bind_addr, "127.0.0.1:20440");
        assert_eq!(c.send_rate_hz, 30);

        // Default / «Основной» preset: readable 7.5 Hz ABS pulse, stronger RT
        // with shaped/pulsing redline and an upshift kick independent of rt_max.
        assert_eq!(c.slip_deadzone, 0.85);
        assert_eq!(c.lt_slip_full, 4.0);
        assert_eq!(c.rt_slip_full, 18.0);
        assert_eq!(c.rpm_start_ratio, 0.92);
        assert_eq!(c.rpm_full_ratio, 0.97);
        assert_eq!(c.rpm_rt_max, 75);
        assert_eq!(c.rpm_pulse_hz, 7.5);
        assert_eq!(c.rpm_pulse_depth, 0.35);
        assert_eq!(c.rpm_pulse_shape, "sine");
        assert_eq!(c.rpm_pulse_duty, 0.50);
        assert_eq!(c.crash_accel_threshold, 42.0);
        assert_eq!(c.crash_accel_full, 130.0);
        assert_eq!(c.crash_grip_max, 255);
        assert_eq!(c.crash_hold_ms, 65);
        assert_eq!(c.crash_decay_ms, 160);
        assert_eq!(c.crash_impact_threshold, 0.065);
        assert_eq!(c.lt_max, 95);
        assert_eq!(c.rt_max, 140);
        assert_eq!(c.lt_min_active, 8);
        assert_eq!(c.lt_gamma, 1.0);
        assert_eq!(c.lt_attack, 1.0);
        assert_eq!(c.lt_release, 0.8);
        assert_eq!(c.lt_slew_up, 255.0);
        assert_eq!(c.lt_abs_pulse_hz, 7.5);
        assert_eq!(c.lt_abs_pulse_depth, 0.35);
        assert_eq!(c.lt_abs_pulse_shape, "sine");
        assert_eq!(c.lt_abs_pulse_duty, 0.50);
        assert_eq!(c.rt_min_active, 16);
        assert_eq!(c.rt_gamma, 1.6);
        assert_eq!(c.rt_attack, 1.0);
        assert_eq!(c.rt_release, 0.8);
        assert_eq!(c.rt_slew_up, 255.0);

        // New feature toggles and defaults.
        assert!(c.lt_enabled);
        assert!(c.rt_slip_enabled);
        assert!(c.rpm_enabled);
        assert!(c.shift_pulse_enabled);
        assert_eq!(c.shift_pulse_strength, 140);
        assert_eq!(c.shift_pulse_ms, 65);
        assert!(!c.top_speed_enabled);
        assert_eq!(c.top_speed_start_kmh, 280.0);
        assert_eq!(c.top_speed_full_kmh, 360.0);
        assert_eq!(c.top_speed_gain, 25);
        assert_eq!(c.top_speed_target, "rt");
        assert!(c.top_speed_limiter_boost);
        assert!(c.rumble_enabled);
        assert!(c.impact_enabled);
        assert!(c.drift_enabled);
        assert!(c.crash_enabled);
        assert_eq!(c.rumble_min_speed_kmh, 7.2);
        assert_eq!(c.drift_side_balance, 0.65);
        assert_eq!(c.crash_side_balance, 0.40);
        assert_eq!(c.spawn_ignore_ms, 500);
        assert_eq!(c.vid, 0x37D7);
        assert_eq!(c.pid, 0x2401);
        assert_eq!(c.ui_theme, "dark");
        assert_eq!(c.ui_font, "google_sans");
        assert_eq!(c.ui_lang, "ru");
        assert_eq!(c.ui_scale_percent, 100);
        assert!(c.ui_animations);

        // Default grip tuning: audible road rumble (0.5) with measured smoothing.
        assert_eq!(c.grip_max, 210);
        assert_eq!(c.grip_min_active, 22);
        assert_eq!(c.grip_gamma, 1.2);
        assert_eq!(c.grip_deadzone, 0.04);
        assert_eq!(c.grip_gain, 1.1);
        assert_eq!(c.grip_rumble_gain, 0.5);
        assert_eq!(c.grip_impact_gain, 1.1);
        assert_eq!(c.impact_full_m, 0.055);
        assert_eq!(c.grip_attack, 0.36);
        assert_eq!(c.grip_release, 0.18);
        assert_eq!(c.grip_slip_deadzone, 1.1);
        assert_eq!(c.grip_slip_full, 16.0);
        assert_eq!(c.grip_slip_gain, 0.85);

        assert_eq!(c.watchdog_ms, 250);
        assert_eq!(c.keepalive_ms, 1000);
        assert_eq!(c.hid_min_delta, 3);
        assert!(c.log_file);
        assert_eq!(c.report_id, 0);
        assert!(!c.with_checksum);
        assert_eq!(Config::default().sanitized(), Config::default());
    }

    #[test]
    fn missing_fields_use_defaults_and_bad_values_are_clamped() {
        let text = r#"{
            "send_rate_hz": 0,
            "rpm_start_ratio": 0.5,
            "rpm_full_ratio": 0.2,
            "rpm_rt_max": 255,
            "rpm_pulse_hz": 999.0,
            "shift_pulse_ms": 99999,
            "top_speed_start_kmh": 900.0,
            "top_speed_full_kmh": 10.0,
            "top_speed_target": "warp",
            "crash_accel_threshold": 0.0,
            "crash_accel_full": 0.5,
            "crash_grip_max": 255,
            "crash_hold_ms": 99999,
            "crash_decay_ms": 99999,
            "crash_impact_threshold": 99.0,
            "crash_side_balance": 5.0,
            "lt_max": 200,
            "rt_max": 0,
            "lt_min_active": 250,
            "rt_min_active": 250,
            "lt_gamma": 0.0,
            "rt_gamma": 99.0,
            "lt_attack": 0.0,
            "lt_release": 2.0,
            "lt_slew_up": 999.0,
            "lt_abs_pulse_hz": 999.0,
            "lt_abs_pulse_depth": 5.0,
            "lt_abs_pulse_shape": " TRIANGLE ",
            "lt_abs_pulse_duty": 0.0,
            "rpm_pulse_depth": -2.0,
            "rpm_pulse_shape": " SQUARE ",
            "rpm_pulse_duty": 99.0,
            "rt_attack": 0.0,
            "rt_release": 2.0,
            "rt_slew_up": 999.0,
            "rumble_min_speed_kmh": -5.0,
            "drift_side_balance": -1.0,
            "spawn_ignore_ms": 999999,
            "grip_max": 100,
            "grip_min_active": 250,
            "grip_gamma": 99.0,
            "grip_deadzone": 5.0,
            "grip_gain": 999.0,
            "grip_rumble_gain": 999.0,
            "grip_impact_gain": -5.0,
            "impact_full_m": 0.0,
            "grip_attack": 0.0,
            "grip_release": 2.0,
            "grip_slip_deadzone": 99.0,
            "grip_slip_full": 0.0,
            "grip_slip_gain": 999.0,
            "hid_min_delta": 255,
            "vid": 0,
            "pid": 0,
            "ui_theme": "neon",
            "ui_font": "comic_sans",
            "ui_lang": "de",
            "ui_scale_percent": 999,
            "log_file": false,
            "report_id": 3,
            "with_checksum": true
        }"#;
        let c = parse_str(text).unwrap();
        assert_eq!(c.bind_addr, Config::default().bind_addr);
        assert_eq!(c.send_rate_hz, MIN_SEND_HZ);

        assert_eq!(c.rpm_start_ratio, 0.5);
        assert_eq!(c.rpm_full_ratio, 0.51);
        assert_eq!(c.rpm_rt_max, 255);
        assert_eq!(c.rpm_pulse_hz, 40.0);
        assert_eq!(c.shift_pulse_ms, 1000);
        assert_eq!(c.top_speed_start_kmh, 600.0);
        assert_eq!(c.top_speed_full_kmh, 605.0);
        assert_eq!(c.top_speed_target, "rt");

        assert_eq!(c.crash_accel_threshold, 1.0);
        assert_eq!(c.crash_accel_full, 2.0);
        assert_eq!(c.crash_grip_max, 255);
        assert_eq!(c.crash_hold_ms, 2000);
        assert_eq!(c.crash_decay_ms, 2000);
        assert_eq!(c.crash_impact_threshold, 1.0);
        assert_eq!(c.crash_side_balance, 1.0);

        assert_eq!(c.lt_max, 200);
        assert_eq!(c.rt_max, 0);
        assert_eq!(c.lt_min_active, 200);
        assert_eq!(c.rt_min_active, 0);
        assert_eq!(c.lt_gamma, 0.1);
        assert_eq!(c.rt_gamma, 6.0);
        assert_eq!(c.lt_attack, 0.01);
        assert_eq!(c.lt_release, 1.0);
        assert_eq!(c.lt_slew_up, 255.0);
        assert_eq!(c.lt_abs_pulse_hz, 40.0);
        assert_eq!(c.lt_abs_pulse_depth, 1.0);
        assert_eq!(c.lt_abs_pulse_shape, "sine");
        assert_eq!(c.lt_abs_pulse_duty, 0.10);
        assert_eq!(c.rpm_pulse_depth, 0.0);
        assert_eq!(c.rpm_pulse_shape, "square");
        assert_eq!(c.rpm_pulse_duty, 0.90);
        assert_eq!(c.rt_attack, 0.01);
        assert_eq!(c.rt_release, 1.0);
        assert_eq!(c.rt_slew_up, 255.0);

        assert_eq!(c.rumble_min_speed_kmh, 0.0);
        assert_eq!(c.drift_side_balance, 0.0);
        assert_eq!(c.spawn_ignore_ms, 5000);

        assert_eq!(c.grip_max, 100);
        assert_eq!(c.grip_min_active, 100);
        assert_eq!(c.grip_gamma, 6.0);
        assert_eq!(c.grip_deadzone, 0.9);
        assert_eq!(c.grip_gain, 10.0);
        assert_eq!(c.grip_rumble_gain, 5.0);
        assert_eq!(c.grip_impact_gain, 0.0);
        assert_eq!(c.impact_full_m, 0.0005);
        assert_eq!(c.grip_attack, 0.01);
        assert_eq!(c.grip_release, 1.0);
        assert_eq!(c.grip_slip_deadzone, 49.0);
        assert_eq!(c.grip_slip_full, 49.05);
        assert_eq!(c.grip_slip_gain, 5.0);
        assert_eq!(c.hid_min_delta, 255);
        assert!(!c.log_file);
        assert_eq!(c.vid, 0x37D7);
        assert_eq!(c.pid, 0x2401);
        assert_eq!(c.ui_theme, "dark");
        assert_eq!(c.ui_font, "google_sans");
        assert_eq!(c.ui_lang, "ru");
        assert_eq!(c.ui_scale_percent, 130);

        assert_eq!(c.report_id, 3);
        assert!(c.with_checksum);
    }

    #[test]
    fn ui_font_and_lang_are_validated_with_defaults() {
        for (font, expected) in [
            ("google_sans", "google_sans"),
            ("jetbrains_mono", "jetbrains_mono"),
            ("system", "system"),
            (" JetBrains_Mono ", "jetbrains_mono"),
            ("unknown", "google_sans"),
            ("", "google_sans"),
        ] {
            let c = Config {
                ui_font: font.to_string(),
                ..Config::default()
            }
            .sanitized();
            assert_eq!(c.ui_font, expected, "font input {font:?}");
        }
        for (lang, expected) in [
            ("ru", "ru"),
            ("en", "en"),
            (" EN ", "en"),
            ("de", "ru"),
            ("", "ru"),
        ] {
            let c = Config {
                ui_lang: lang.to_string(),
                ..Config::default()
            }
            .sanitized();
            assert_eq!(c.ui_lang, expected, "lang input {lang:?}");
        }
        // Old configs without ui_font/ui_lang receive the new defaults.
        let old = parse_str(r#"{ "ui_theme": "light" }"#).unwrap();
        assert_eq!(old.ui_theme, "light");
        assert_eq!(old.ui_font, "google_sans");
        assert_eq!(old.ui_lang, "ru");
    }

    #[test]
    fn slip_full_is_always_above_deadzone() {
        let c = Config {
            slip_deadzone: 99.0,
            lt_slip_full: 0.1,
            rt_slip_full: f32::NAN,
            grip_slip_deadzone: 99.0,
            grip_slip_full: f32::NAN,
            ..Config::default()
        }
        .sanitized();
        assert_eq!(c.slip_deadzone, MAX_TRIGGER_SLIP_DEADZONE);
        assert!(c.lt_slip_full >= c.slip_deadzone + 0.05 - 1e-6);
        assert!(c.rt_slip_full >= c.slip_deadzone + 0.05 - 1e-6);
        assert!(c.lt_slip_full <= MAX_SLIP_FULL);
        assert!(c.rt_slip_full <= MAX_SLIP_FULL);

        assert_eq!(c.grip_slip_deadzone, MAX_GRIP_SLIP_DEADZONE);
        assert!(c.grip_slip_full >= c.grip_slip_deadzone + 0.05 - 1e-6);
        assert!(c.grip_slip_full <= MAX_SLIP_FULL);
    }

    #[test]
    fn legacy_shared_fields_are_ignored_and_new_defaults_apply() {
        // Very old configs (shared gain/gamma, single trigger_max) must still load.
        let text = r#"{
            "send_rate_hz": 45,
            "deadzone": 0.2,
            "gain": 0.5,
            "gamma": 0.5,
            "min_active": 1,
            "max_output": 50,
            "smoothing": 0.9,
            "trigger_max": 70
        }"#;
        let c = parse_str(text).unwrap();
        assert_eq!(c.send_rate_hz, 45);
        assert_eq!(c.rpm_start_ratio, 0.92);
        assert_eq!(c.rpm_full_ratio, 0.97);
        assert_eq!(c.rpm_rt_max, 75);
        assert_eq!(c.rpm_pulse_hz, 7.5);
        assert_eq!(c.rpm_pulse_depth, 0.35);
        assert_eq!(c.rpm_pulse_shape, "sine");
        assert_eq!(c.rpm_pulse_duty, 0.50);
        assert_eq!(c.crash_accel_threshold, 42.0);
        assert_eq!(c.crash_accel_full, 130.0);
        assert_eq!(c.crash_grip_max, 255);
        assert_eq!(c.crash_hold_ms, 65);
        assert_eq!(c.crash_decay_ms, 160);
        assert_eq!(c.crash_impact_threshold, 0.065);
        assert_eq!(c.crash_side_balance, 0.40);
        assert_eq!(c.lt_slip_full, 4.0);
        assert_eq!(c.rt_slip_full, 18.0);
        assert_eq!(c.lt_max, 95);
        assert_eq!(c.rt_max, 140);
        assert_eq!(c.lt_min_active, 8);
        assert_eq!(c.lt_gamma, 1.0);
        assert_eq!(c.lt_attack, 1.0);
        assert_eq!(c.lt_release, 0.8);
        assert_eq!(c.lt_slew_up, 255.0);
        assert_eq!(c.lt_abs_pulse_hz, 7.5);
        assert_eq!(c.lt_abs_pulse_depth, 0.35);
        assert_eq!(c.lt_abs_pulse_shape, "sine");
        assert_eq!(c.lt_abs_pulse_duty, 0.50);
        assert_eq!(c.rt_min_active, 16);
        assert_eq!(c.rt_gamma, 1.6);
        assert_eq!(c.rt_attack, 1.0);
        assert_eq!(c.rt_release, 0.8);
        assert_eq!(c.rt_slew_up, 255.0);
        assert!(c.shift_pulse_enabled);
        assert_eq!(c.shift_pulse_strength, 140);
        assert_eq!(c.shift_pulse_ms, 65);
        assert_eq!(c.grip_max, 210);
        assert_eq!(c.grip_min_active, 22);
        assert_eq!(c.grip_gamma, 1.2);
        assert_eq!(c.grip_gain, 1.1);
        assert_eq!(c.grip_rumble_gain, 0.5);
        assert_eq!(c.grip_impact_gain, 1.1);
        assert_eq!(c.grip_attack, 0.36);
        assert_eq!(c.grip_release, 0.18);
        assert_eq!(c.grip_slip_deadzone, 1.1);
        assert_eq!(c.grip_slip_full, 16.0);
        assert_eq!(c.grip_slip_gain, 0.85);
        assert_eq!(c.impact_full_m, 0.055);
        assert_eq!(c.hid_min_delta, 3);
        assert_eq!(c.keepalive_ms, 1000);
        assert_eq!(c.ui_font, "google_sans");
        assert_eq!(c.ui_lang, "ru");
        assert!(c.log_file);
    }

    #[test]
    fn old_trigger_fields_are_fallback_for_split_lt_and_rt() {
        // A config from the previous version: old shared trigger_* fields only.
        let text = r#"{
            "lt_max": 90,
            "rt_max": 75,
            "trigger_min_active": 12,
            "trigger_gamma": 1.7,
            "trigger_attack": 0.35,
            "trigger_release": 0.12,
            "trigger_slew_up": 14.0,
            "grip_attack": 0.3,
            "grip_release": 0.12
        }"#;
        let c = parse_str(text).unwrap();
        for (attack, release, slew, min_active, gamma) in [
            (
                c.lt_attack,
                c.lt_release,
                c.lt_slew_up,
                c.lt_min_active,
                c.lt_gamma,
            ),
            (
                c.rt_attack,
                c.rt_release,
                c.rt_slew_up,
                c.rt_min_active,
                c.rt_gamma,
            ),
        ] {
            assert_eq!(attack, 0.35);
            assert_eq!(release, 0.12);
            assert_eq!(slew, 14.0);
            assert_eq!(min_active, 12);
            assert_eq!(gamma, 1.7);
        }
        // Existing calibrated grip smoothing is kept untouched.
        assert_eq!(c.grip_attack, 0.30);
        assert_eq!(c.grip_release, 0.12);

        // Direct serde deserialization goes through the same migration.
        let direct: Config = serde_json::from_str(text).unwrap();
        assert_eq!(direct.lt_attack, 0.35);
        assert_eq!(direct.rt_slew_up, 14.0);

        // Explicit new split fields win over the legacy fallback independently per field.
        let mixed = r#"{
            "trigger_attack": 0.35,
            "trigger_release": 0.12,
            "trigger_slew_up": 14.0,
            "trigger_min_active": 12,
            "trigger_gamma": 1.7,
            "lt_attack": 0.8,
            "rt_attack": 1.0,
            "lt_gamma": 1.1
        }"#;
        let c = parse_str(mixed).unwrap();
        assert_eq!(c.lt_attack, 0.8);
        assert_eq!(c.lt_release, 0.12);
        assert_eq!(c.rt_attack, 1.0);
        assert_eq!(c.rt_gamma, 1.7);
        assert_eq!(c.lt_gamma, 1.1);
        assert_eq!(c.lt_min_active, 12);
    }

    #[test]
    fn defaults_use_30hz_with_min_delta_3_and_1000ms_keepalive() {
        let text = r#"{ "watchdog_ms": 300 }"#;
        let c: Config = serde_json::from_str(text).unwrap();
        assert_eq!(c.send_rate_hz, 30);
        assert_eq!(c.hid_min_delta, 3);
        assert_eq!(c.keepalive_ms, 1000);
        assert!(c.log_file);
        assert_eq!(c.watchdog_ms, 300);
        assert_eq!(c.lt_attack, 1.0);
        assert_eq!(c.lt_release, 0.8);
        assert_eq!(c.lt_slew_up, 255.0);
        assert_eq!(c.lt_abs_pulse_hz, 7.5);
        assert_eq!(c.lt_abs_pulse_depth, 0.35);
        assert_eq!(c.lt_abs_pulse_shape, "sine");
        assert_eq!(c.lt_abs_pulse_duty, 0.50);
        assert_eq!(c.rt_max, 140);
        assert_eq!(c.rt_min_active, 16);
        assert_eq!(c.rt_gamma, 1.6);
        assert_eq!(c.rt_attack, 1.0);
        assert_eq!(c.rt_release, 0.8);
        assert_eq!(c.rt_slip_full, 18.0);
        assert_eq!(c.rpm_pulse_hz, 7.5);
        assert_eq!(c.rpm_pulse_depth, 0.35);
        assert_eq!(c.rpm_pulse_shape, "sine");
        assert_eq!(c.rpm_pulse_duty, 0.50);
        assert_eq!(c.shift_pulse_strength, 140);
        assert_eq!(c.shift_pulse_ms, 65);
        assert_eq!(c.grip_rumble_gain, 0.5);
        assert_eq!(c.ui_font, "google_sans");
        assert_eq!(c.ui_lang, "ru");
        assert_eq!(c.drift_side_balance, 0.65);
    }

    #[test]
    fn example_config_matches_defaults() {
        let c: Config = serde_json::from_str(include_str!("../config.example.json")).unwrap();
        assert_eq!(c, Config::default());
        let c = c.sanitized();
        assert_eq!(c, Config::default());
    }

    #[test]
    fn exit_save_keeps_a_broken_file() {
        let dir = std::env::temp_dir().join("vader5_fh6_config_exit_save");
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("config.json");
        let broken = "{ \"lt_max\": 120, }";
        fs::write(&path, broken).unwrap();
        assert!(!save_on_exit(&path, &Config::default()).unwrap());
        assert_eq!(fs::read_to_string(&path).unwrap(), broken);
        fs::write(&path, "{}").unwrap();
        assert!(save_on_exit(&path, &Config::default()).unwrap());
        assert_eq!(load(&path).unwrap(), Config::default());
        let _ = fs::remove_file(path);
    }

    #[test]
    fn atomic_save_overwrites_in_place_without_leaving_temp_files() {
        let dir = std::env::temp_dir().join("vader5_fh6_config_atomic_save");
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("config.json");
        let first = Config {
            lt_max: 90,
            ..Config::default()
        };
        save(&path, &first).unwrap();
        let second = Config {
            lt_max: 120,
            ..Config::default()
        };
        save(&path, &second).unwrap();
        assert_eq!(load(&path).unwrap(), second);
        let leftovers: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|name| name.ends_with(".tmp"))
            .collect();
        assert!(
            leftovers.is_empty(),
            "temp files left behind: {leftovers:?}"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn bom_is_tolerated() {
        let dir = std::env::temp_dir().join("vader5_fh6_config_test");
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("bom.json");
        fs::write(&path, "\u{feff}{\"send_rate_hz\": 30}").unwrap();
        let c = load(&path).unwrap();
        assert_eq!(c.send_rate_hz, 30);
        let _ = fs::remove_file(path);
    }

    #[test]
    fn save_and_load_roundtrip_preserves_new_fields() {
        let dir = std::env::temp_dir().join("vader5_fh6_config_roundtrip");
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("config.json");
        let mut c = Config::default();
        c.lt_attack = 0.55;
        c.rt_release = 0.4;
        c.lt_abs_pulse_hz = 9.5;
        c.lt_abs_pulse_depth = 0.8;
        c.lt_abs_pulse_shape = "square".into();
        c.lt_abs_pulse_duty = 0.25;
        c.rpm_pulse_depth = 0.6;
        c.rpm_pulse_shape = "square".into();
        c.rpm_pulse_duty = 0.75;
        c.top_speed_enabled = true;
        c.top_speed_target = "both".into();
        c.drift_side_balance = 0.9;
        save(&path, &c).unwrap();
        let loaded = load(&path).unwrap();
        assert_eq!(loaded, c);
        let text = fs::read_to_string(&path).unwrap();
        assert!(!text.contains("trigger_attack"));
        assert!(text.contains("\"lt_attack\""));
        assert!(text.contains("\"top_speed_target\""));
        assert!(text.contains("\"lt_abs_pulse_shape\""));
        assert!(text.contains("\"rpm_pulse_duty\""));
        let _ = fs::remove_file(path);
    }
}
