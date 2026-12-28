//! Built-in synthetic FH6 Data Out scenario shared by `vader5-fh6-cli --mock-fh6`
//! and the GUI "Запустить встроенный тест FH6" button.

use crate::telemetry::Telemetry;

pub const MOCK_UDP_HZ: f64 = 60.0;
/// Active part of the braking/wheelspin phases; the remaining 0.8 s of each 2 s
/// phase releases the pedal/slip so the slow trigger_release can fade to zero
/// before the next phase starts (no carry-over into wheelspin or rumble).
pub const MOCK_TRIGGER_ACTIVE_S: f32 = 1.2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MockPhase {
    Steady,
    BrakingAbs,
    Wheelspin,
    Drift,
    Rumble,
    Menu,
    Crash,
    Redline,
}

impl MockPhase {
    pub fn label(self) -> &'static str {
        match self {
            MockPhase::Steady => "ровная езда (Throttle 0.45, slip ~0.2..0.5)",
            MockPhase::BrakingAbs => {
                "жёсткое торможение с ABS (front combined slip 1.8..7.8), затем отпускание 0.8 с"
            }
            MockPhase::Wheelspin => {
                "разгон с пробуксовкой (RWD, rear traction slip 7..17), затем сброс газа 0.8 с"
            }
            MockPhase::Drift => {
                "дрифт на асфальте (combined slip 8..35, SurfaceRumble=0, газ сброшен)"
            }
            MockPhase::Rumble => "поребрики/неровности (SurfaceRumble + SuspensionTravelM)",
            MockPhase::Menu => "меню/пауза (IsRaceOn=0, весь пакет нулевой, сброс хвостов)",
            MockPhase::Crash => {
                "столкновение 1 кадр (30→12 м/с, AccelZ=160 м/с²), ударная огибающая L/R"
            }
            MockPhase::Redline => {
                "красная зона на прямой без слипа (Gear=2, газ 0.95, RPM 0.84..0.98 max)"
            }
        }
    }

    pub fn short(self) -> &'static str {
        match self {
            MockPhase::Steady => "steady",
            MockPhase::BrakingAbs => "brake-abs",
            MockPhase::Wheelspin => "wheelspin",
            MockPhase::Drift => "drift",
            MockPhase::Rumble => "rumble",
            MockPhase::Menu => "menu",
            MockPhase::Crash => "crash",
            MockPhase::Redline => "redline",
        }
    }
}

pub const MOCK_PHASES: [(MockPhase, u32); 8] = [
    (MockPhase::Steady, 2000),
    (MockPhase::BrakingAbs, 2000),
    (MockPhase::Wheelspin, 2000),
    (MockPhase::Drift, 2000),
    (MockPhase::Rumble, 2000),
    // Menu resets the engine to strict zero, so crash and redline start with no tail.
    (MockPhase::Menu, 1000),
    // Crash triggers at 0.60 s (after the 0.5 s spawn blackout) and finishes by ~0.83 s.
    (MockPhase::Crash, 1000),
    (MockPhase::Redline, 1500),
];

/// Total duration of the built-in scenario, milliseconds.
pub fn scenario_duration_ms() -> u32 {
    MOCK_PHASES.iter().map(|(_, ms)| *ms).sum()
}

pub fn frames_for_ms(duration_ms: u32) -> u32 {
    (((f64::from(duration_ms) * MOCK_UDP_HZ) / 1000.0).round() as u32).max(1)
}

/// Builds one synthetic FH6 frame for a phase at local phase time `t` seconds
/// (`u` is progress 0..1 through the phase).
pub fn mock_frame(phase: MockPhase, u: f32, t: f32, frame_index: u64) -> Telemetry {
    let mut x = Telemetry::default();
    x.timestamp_ms = (frame_index * 1000 / 60) as u32;

    // Menu / pause: FH6 zeroes the whole packet; IsRaceOn is 0.
    if phase == MockPhase::Menu {
        return x;
    }

    x.is_race_on = true;
    x.drivetrain = 1; // RWD for the wheelspin phase
    x.gear = 4;
    x.throttle = 0.45;
    x.brake = 0.0;
    x.suspension_travel = [0.38; 4];
    x.suspension_travel_m = [0.055; 4];
    x.tire_slip_ratio = [0.01, -0.01, 0.012, -0.012];
    x.tire_combined_slip = [0.025, 0.025, 0.03, 0.03];
    x.tire_slip_angle = [0.01, -0.01, 0.01, -0.01];
    x.distance_m = frame_index as f32 * 0.5;
    x.current_race_time_s = t;
    x.current_lap_s = t;

    match phase {
        MockPhase::Steady => {
            x.throttle = 0.45 + 0.02 * (t * 3.0).sin();
            x.speed_ms = 30.0 + 0.5 * (t * 0.8).sin();
            x.steer = 0.02 * (t * 0.7).sin();
        }
        MockPhase::BrakingAbs => {
            x.throttle = 0.0;
            x.gear = 3;
            if t < MOCK_TRIGGER_ACTIVE_S {
                // ~6 Hz ABS modulation. With real-FH6-like slip (deadzone 0.85, full 6.0)
                // the request swings from below the deadzone to full.
                let a = (t / MOCK_TRIGGER_ACTIVE_S).clamp(0.0, 1.0);
                let pulse = 0.5 + 0.5 * (t * std::f32::consts::TAU * 6.0).sin();
                let front_comb = 1.8 + 6.0 * pulse; // 1.8 .. 7.8
                let front_sr = -(1.2 + 3.6 * pulse); // -1.2 .. -4.8
                x.brake = 0.60 + 0.35 * a;
                x.speed_ms = 30.0 * (1.0 - 0.65 * a);
                x.tire_slip_ratio = [front_sr, front_sr * 0.95, -0.10, -0.10];
                x.tire_combined_slip = [
                    front_comb,
                    front_comb * 0.96,
                    0.15 + 0.08 * pulse,
                    0.15 + 0.08 * pulse,
                ];
            } else {
                // Brake released, slip gone: raw LT target = 0.
                x.brake = 0.0;
                x.speed_ms = 10.5;
            }
        }
        MockPhase::Wheelspin => {
            x.drivetrain = 1;
            if t < MOCK_TRIGGER_ACTIVE_S {
                // RWD: rear tyres spin much faster than the car while the fronts roll normally.
                let a = (t / MOCK_TRIGGER_ACTIVE_S).clamp(0.0, 1.0);
                let pulse = 0.5 + 0.5 * (t * std::f32::consts::TAU * 3.0 + 0.4).sin();
                let spin = 5.0 + 10.0 * pulse; // 5 .. 15, raw TireSlipRatio
                let rear_comb = (spin + 2.0).min(18.0); // 7 .. 17, drives RT together with spin
                x.gear = 2;
                x.throttle = 0.85 + 0.10 * a;
                x.brake = 0.0;
                // Starts at the braking tail speed (10.5 m/s) so phase boundaries do not
                // create a fake speed-drop crash spike; accelerates smoothly to 22 m/s.
                x.speed_ms = 10.5 + 11.5 * a;
                x.tire_slip_ratio = [0.02, 0.02, spin, spin * 0.95];
                x.tire_combined_slip = [0.03, 0.03, rear_comb, (rear_comb * 0.96).min(18.0)];
            } else {
                // Throttle lifted, wheelspin gone: raw RT target = 0.
                x.throttle = 0.0;
                x.brake = 0.0;
                x.gear = 3;
                x.speed_ms = 22.0;
            }
        }
        MockPhase::Drift => {
            // Asphalt drift with no SurfaceRumble: only tyre slip feeds the grips.
            // Pedals are released so LT/RT stay at zero and only L/R are demonstrated.
            let wave = 0.5 + 0.5 * (t * std::f32::consts::TAU * 2.0 + 0.5).sin();
            let base = 8.0 + 22.0 * wave; // 8 .. 30
            x.throttle = 0.0;
            x.brake = 0.0;
            x.gear = 3;
            x.speed_ms = 24.0 + 3.0 * u;
            x.steer = 0.6 * (t * std::f32::consts::TAU * 2.0).sin();
            x.tire_slip_ratio = [base * 0.70, base * 0.64, base * 1.10, base * 1.04];
            x.tire_combined_slip = [base * 0.85, base * 0.78, base * 1.15, base * 1.09];
        }
        MockPhase::Rumble => {
            // 12 Hz surface rumble alternating left/right + 9 Hz suspension bounce.
            let lfo_l = 0.5 + 0.5 * (t * std::f32::consts::TAU * 12.0).sin();
            let lfo_r = 0.5 + 0.5 * (t * std::f32::consts::TAU * 12.0 + std::f32::consts::PI).sin();
            let surf_l = 0.25 + 0.55 * lfo_l;
            let surf_r = 0.25 + 0.55 * lfo_r;
            let strip_l = 0.40 + 0.60 * lfo_l;
            let strip_r = 0.40 + 0.60 * lfo_r;
            let bounce = 0.010 * (t * std::f32::consts::TAU * 9.0).sin();

            x.throttle = 0.45;
            x.brake = 0.0;
            x.gear = 3;
            // Continues from the drift end speed (27 m/s) without a sudden drop.
            x.speed_ms = 27.0 + 1.0 * u;
            x.surface_rumble = [surf_l, surf_r, surf_l * 0.9, surf_r * 0.9];
            x.wheel_on_rumble_strip = [strip_l, strip_r, strip_l, strip_r];
            x.suspension_travel_m = [
                0.055 + bounce,
                0.055 - bounce,
                0.055 + bounce * 0.8,
                0.055 - bounce * 0.8,
            ];
            x.tire_slip_ratio = [0.03, -0.03, 0.035, -0.035];
            x.tire_combined_slip = [0.04; 4];
        }
        MockPhase::Crash => {
            // Straight-line driving for 0.60 s (also clears the 0.5 s spawn blackout),
            // then exactly one collision frame: 30 -> 12 m/s with AccelZ = 160 m/s².
            x.gear = 3;
            x.throttle = 0.55;
            x.brake = 0.0;
            x.drivetrain = 1;
            x.speed_ms = 30.0;
            x.acceleration = [0.0; 3];
            if t >= 0.60 && t < 0.615 {
                x.speed_ms = 12.0;
                x.acceleration = [0.0, 0.0, 160.0];
            } else if t >= 0.615 {
                x.speed_ms = 12.0;
            }
        }
        MockPhase::Redline => {
            // Straight-line pull in 2nd gear: no wheelspin, no rumble, no impact.
            // RPM climbs through the visual red zone (0.86..0.95 of EngineMaxRpm).
            x.gear = 2;
            x.throttle = 0.95;
            x.brake = 0.0;
            x.speed_ms = 50.0;
            x.engine_max_rpm = 10_000.0;
            x.engine_idle_rpm = 800.0;
            x.current_engine_rpm = 10_000.0 * (0.84 + 0.14 * u);
            x.tire_slip_ratio = [0.01, -0.01, 0.012, -0.012];
            x.tire_combined_slip = [0.025, 0.025, 0.03, 0.03];
            x.surface_rumble = [0.0; 4];
            x.wheel_on_rumble_strip = [0.0; 4];
        }
        MockPhase::Menu => unreachable!("menu is handled before the driving fields"),
    }

    x
}
