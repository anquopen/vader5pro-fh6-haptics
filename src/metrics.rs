//! Live telemetry metrics and per-second peaks shared by the CLI `[status]` line
//! and the GUI debug panel.

use crate::haptics::CrashAccelEstimator;
use crate::telemetry::{Telemetry, WHEEL_FL, WHEEL_FR, WHEEL_RL, WHEEL_RR};

/// Raw telemetry peaks collected between two `[status]` lines.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct PeakSnapshot {
    pub max_slip_f: f32,
    pub max_slip_r: f32,
    pub max_rumble: f32,
    pub max_impact_m: f32,
    pub max_rpm_r: f32,
    pub max_crash_a: f32,
}

/// Tracks raw maxima per second independently from the motor engine, so the
/// status line shows the real FH6 numbers even when outputs are currently zero.
#[derive(Debug, Default, Clone, Copy)]
pub struct StatusPeaks {
    pub current: PeakSnapshot,
    prev_susp_m: Option<[f32; 4]>,
    crash_accel: CrashAccelEstimator,
}

pub fn finite_abs(v: f32) -> f32 {
    if v.is_finite() {
        v.abs().max(0.0)
    } else {
        0.0
    }
}

pub fn finite_nonneg(v: f32) -> f32 {
    if v.is_finite() {
        v.max(0.0)
    } else {
        0.0
    }
}

/// Raw axle slip: max(|TireSlipRatio|, TireCombinedSlip) over both wheels of the axle.
/// This is the number to compare with `slip_deadzone` and `lt/rt_slip_full`.
pub fn axle_slip_max(t: &Telemetry, front: bool) -> f32 {
    let wheels = if front {
        [WHEEL_FL, WHEEL_FR]
    } else {
        [WHEEL_RL, WHEEL_RR]
    };
    let mut peak = 0.0f32;
    for wheel in wheels {
        peak = peak
            .max(finite_abs(t.tire_slip_ratio[wheel]))
            .max(finite_abs(t.tire_combined_slip[wheel]));
    }
    peak
}

/// Rumble peak over all four wheels (SurfaceRumble and WheelOnRumbleStrip).
pub fn rumble_max(t: &Telemetry) -> f32 {
    let mut rumble = 0.0f32;
    for wheel in 0..4 {
        rumble = rumble
            .max(finite_nonneg(t.surface_rumble[wheel]))
            .max(finite_nonneg(t.wheel_on_rumble_strip[wheel]));
    }
    rumble
}

impl StatusPeaks {
    /// Forget the previous suspension sample (menu, watchdog, config reload),
    /// so the first frame after a gap cannot produce a fake impact delta.
    pub fn reset_history(&mut self) {
        self.prev_susp_m = None;
        self.crash_accel.reset();
    }

    /// Observe one valid 324-byte telemetry packet. Returns the live crash_accel
    /// (m/s²) for this frame.
    pub fn observe(&mut self, t: &Telemetry) -> f32 {
        if !t.is_race_on {
            self.prev_susp_m = None;
            self.crash_accel.reset();
            return 0.0;
        }

        let crash_a = self.crash_accel.update(t);
        self.current.max_slip_f = self.current.max_slip_f.max(axle_slip_max(t, true));
        self.current.max_slip_r = self.current.max_slip_r.max(axle_slip_max(t, false));
        self.current.max_rpm_r = self.current.max_rpm_r.max(t.rpm_ratio());
        self.current.max_crash_a = self.current.max_crash_a.max(crash_a);
        self.current.max_rumble = self.current.max_rumble.max(rumble_max(t));

        let susp = t.suspension_travel_m;
        if susp.iter().all(|v| v.is_finite()) {
            if let Some(prev) = self.prev_susp_m {
                let mut max_delta = 0.0f32;
                for wheel in 0..4 {
                    max_delta = max_delta.max((susp[wheel] - prev[wheel]).abs());
                }
                self.current.max_impact_m = self.current.max_impact_m.max(max_delta);
            }
            self.prev_susp_m = Some(susp);
        } else {
            self.prev_susp_m = None;
        }
        crash_a
    }

    /// Returns peaks for the finished second and starts a new window while
    /// keeping the last suspension sample for delta continuity.
    pub fn take(&mut self) -> PeakSnapshot {
        let snapshot = self.current;
        self.current = PeakSnapshot::default();
        snapshot
    }
}

/// Current car speed in km/h for `[status]`: zero when not racing or invalid.
pub fn current_speed_kmh(latest: Option<&Telemetry>, racing_now: bool) -> f64 {
    if !racing_now {
        return 0.0;
    }
    match latest {
        Some(t) if t.speed_ms.is_finite() && t.speed_ms > 0.0 => f64::from(t.speed_ms) * 3.6,
        _ => 0.0,
    }
}

/// Current gear for `[status]`: 0 when not racing or no telemetry is available.
pub fn current_gear(latest: Option<&Telemetry>, racing_now: bool) -> u8 {
    if !racing_now {
        return 0;
    }
    latest.map_or(0, |t| t.gear)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_peaks_track_raw_maxima_and_reset_per_window() {
        let mut p = StatusPeaks::default();

        let mut a = Telemetry::default();
        a.is_race_on = true;
        a.tire_slip_ratio = [-1.5, 0.8, 3.3, -0.5];
        a.tire_combined_slip = [2.2, 0.1, 3.4, 1.0];
        a.surface_rumble = [0.2, 0.7, 0.1, 0.0];
        a.wheel_on_rumble_strip = [0.0, 0.1, 0.9, 0.0];
        a.suspension_travel_m = [0.055, 0.060, 0.050, 0.055];
        a.engine_max_rpm = 10_000.0;
        a.current_engine_rpm = 9_200.0;
        p.observe(&a);

        let mut b = a.clone();
        b.tire_slip_ratio = [0.5, 0.4, 3.5, 0.2];
        b.tire_combined_slip = [0.3, 0.6, 0.2, 2.8];
        b.surface_rumble = [0.4, 0.1, 0.95, 0.0];
        b.wheel_on_rumble_strip = [0.0, 0.0, 0.0, 0.8];
        b.suspension_travel_m = [0.065, 0.050, 0.060, 0.045];
        b.current_engine_rpm = 9_800.0;
        p.observe(&b);

        let s = p.take();
        assert!(
            (s.max_slip_f - 2.2).abs() < 1e-5,
            "front slip {}",
            s.max_slip_f
        );
        assert!(
            (s.max_slip_r - 3.5).abs() < 1e-5,
            "rear slip {}",
            s.max_slip_r
        );
        assert!(
            (s.max_rumble - 0.95).abs() < 1e-5,
            "rumble {}",
            s.max_rumble
        );
        assert!(
            (s.max_impact_m - 0.010).abs() < 1e-5,
            "impact {}",
            s.max_impact_m
        );
        assert!(
            (s.max_rpm_r - 0.98).abs() < 1e-5,
            "rpm ratio {}",
            s.max_rpm_r
        );

        // take() starts a new peak window but keeps the previous suspension sample:
        // the same suspension height must not create an impact delta in the next window.
        assert_eq!(p.take(), PeakSnapshot::default());
        let mut c = Telemetry::default();
        c.is_race_on = true;
        c.suspension_travel_m = b.suspension_travel_m;
        p.observe(&c);
        assert_eq!(p.take(), PeakSnapshot::default());

        // IsRaceOn == 0 clears suspension history: resuming at another height is not an impact.
        p.observe(&b);
        p.observe(&Telemetry::default());
        let mut after_menu = b.clone();
        after_menu.suspension_travel_m = [0.090, 0.050, 0.060, 0.045];
        p.observe(&after_menu);
        let s = p.take();
        assert_eq!(s.max_impact_m, 0.0);
    }

    #[test]
    fn status_peaks_ignore_non_finite_values_and_reset_history() {
        let mut p = StatusPeaks::default();
        let mut a = Telemetry::default();
        a.is_race_on = true;
        a.tire_slip_ratio = [f32::NAN, f32::INFINITY, -f32::INFINITY, 2.5];
        a.tire_combined_slip = [f32::NAN; 4];
        a.surface_rumble = [f32::INFINITY, 0.25, f32::NAN, -1.0];
        a.wheel_on_rumble_strip = [0.0; 4];
        a.suspension_travel_m = [0.055; 4];
        a.engine_max_rpm = 10_000.0;
        a.current_engine_rpm = f32::NAN;
        p.observe(&a);
        let s = p.take();
        assert_eq!(s.max_slip_f, 0.0);
        assert_eq!(s.max_slip_r, 2.5);
        assert_eq!(s.max_rumble, 0.25);
        assert_eq!(s.max_impact_m, 0.0);
        assert_eq!(s.max_rpm_r, 0.0);

        // A corrupt suspension frame clears history; the next good frame is not a jolt.
        p.observe(&a);
        let mut bad = a.clone();
        bad.suspension_travel_m = [f32::NAN; 4];
        p.observe(&bad);
        let mut good = a.clone();
        good.tire_slip_ratio = [0.1; 4];
        good.tire_combined_slip = [0.1; 4];
        good.surface_rumble = [0.1; 4];
        good.suspension_travel_m = [0.090; 4];
        p.observe(&good);
        let s = p.take();
        assert_eq!(s.max_impact_m, 0.0);

        // Explicit history reset behaves the same way.
        p.observe(&good);
        p.reset_history();
        good.suspension_travel_m = [0.030; 4];
        p.observe(&good);
        assert_eq!(p.take().max_impact_m, 0.0);
    }

    #[test]
    fn status_speed_kmh_is_zero_when_not_racing_and_converts_mps() {
        let mut t = Telemetry::default();
        t.speed_ms = 10.0;
        assert_eq!(current_speed_kmh(None, true), 0.0);
        assert_eq!(current_speed_kmh(Some(&t), false), 0.0);
        assert!((current_speed_kmh(Some(&t), true) - 36.0).abs() < 1e-9);
        t.speed_ms = f32::NAN;
        assert_eq!(current_speed_kmh(Some(&t), true), 0.0);
        t.speed_ms = -5.0;
        assert_eq!(current_speed_kmh(Some(&t), true), 0.0);
    }

    #[test]
    fn status_gear_is_zero_when_not_racing_and_reads_packet_gear() {
        let mut t = Telemetry::default();
        t.gear = 2;
        assert_eq!(current_gear(None, true), 0);
        assert_eq!(current_gear(Some(&t), false), 0);
        assert_eq!(current_gear(Some(&t), true), 2);
    }

    #[test]
    fn status_peaks_track_max_crash_accel_and_reset_history() {
        let mut p = StatusPeaks::default();
        let mut a = Telemetry::default();
        a.is_race_on = true;
        a.timestamp_ms = 1_000;
        a.speed_ms = 20.75; // 74.7 km/h
        a.acceleration = [30.0, 9.8, 20.0]; // hypot = 36.06 m/s²
        p.observe(&a);
        assert!((p.take().max_crash_a - 36.0555).abs() < 0.01);

        // One-frame 74.7 -> 9.5 km/h collision: 18.11 m/s drop over 16 ms = ~1132 m/s².
        let mut b = a.clone();
        b.timestamp_ms = 1_016;
        b.speed_ms = 2.64; // 9.5 km/h
        b.acceleration = [0.0, 9.8, 0.0];
        p.observe(&b);
        let peak = p.take().max_crash_a;
        assert!(peak > 1_000.0, "crash peak {peak}");

        // reset_history forgets speed/Ay history: the same drop cannot fake a spike.
        p.observe(&a);
        let _ = p.take(); // clear peak window, keep history from `a`
        p.reset_history();
        p.observe(&b);
        let quiet = p.take().max_crash_a;
        assert!(quiet < 1.0, "after reset history crash peak {quiet}");
    }
}
