//! Forza Horizon 6 "Data Out" UDP packet (324 bytes, little-endian).
//!
//! Offset source (checked against a live FH6 feed, 2026-06-04):
//! https://github.com/Tautellini/ForzaTuningAdvisor/blob/main/Docs/forza-data-format.md
//!
//! Key FH6 difference from FH4/FH5: after the standard 232-byte "sled" block
//! there are 12 reserved bytes (three s32 at 232..243), so the whole "dash"
//! block starts at 244 instead of 232. Everything below 232 is unchanged.
//! The packet is still exactly 324 bytes; the old 12 trailing bytes of padding
//! are consumed by the inserted block.

// The module intentionally keeps the complete documented offset table even for
// fields the haptics engine does not consume (useful for --dump-udp follow-ups).
#![allow(dead_code)]

use std::fmt;

/// Fixed FH6 Data Out packet size.
pub const PACKET_LEN: usize = 324;

// ---------------------------------------------------------------------------
// Sled block: offsets 0..231 (standard Forza layout, identical in FH4/FH5/FH6)
// ---------------------------------------------------------------------------

/// s32: 1 while driving, 0 in menus / pause (FH6 zeroes the whole packet then).
pub const OFF_IS_RACE_ON: usize = 0;
/// u32: milliseconds since game start.
pub const OFF_TIMESTAMP_MS: usize = 4;
pub const OFF_ENGINE_MAX_RPM: usize = 8;
pub const OFF_ENGINE_IDLE_RPM: usize = 12;
pub const OFF_CURRENT_ENGINE_RPM: usize = 16;
pub const OFF_ACCELERATION_X: usize = 20;
pub const OFF_ACCELERATION_Y: usize = 24;
pub const OFF_ACCELERATION_Z: usize = 28;
/// f32[3]: VelocityX/Y/Z in m/s. Indices 32, 36, 40.
pub const OFF_VELOCITY_X: usize = 32;
pub const OFF_VELOCITY_Y: usize = 36;
pub const OFF_VELOCITY_Z: usize = 40;
pub const OFF_ANGULAR_VELOCITY_X: usize = 44;
pub const OFF_ANGULAR_VELOCITY_Y: usize = 48;
pub const OFF_ANGULAR_VELOCITY_Z: usize = 52;
pub const OFF_YAW: usize = 56;
pub const OFF_PITCH: usize = 60;
pub const OFF_ROLL: usize = 64;
/// f32[4]: NormalizedSuspensionTravel FL, FR, RL, RR (0..1). Offsets 68, 72, 76, 80.
pub const OFF_SUSPENSION_TRAVEL_NORM: usize = 68;
/// f32[4]: TireSlipRatio FL, FR, RL, RR. Negative = wheel slower than car (lockup),
/// positive = wheel faster than car (wheelspin). Offsets 84, 88, 92, 96.
pub const OFF_TIRE_SLIP_RATIO: usize = 84;
/// f32[4]: WheelRotationSpeed FL, FR, RL, RR. Offsets 100, 104, 108, 112.
pub const OFF_WHEEL_ROTATION_SPEED: usize = 100;
/// f32[4]: WheelOnRumbleStrip FL, FR, RL, RR (0 or 1). Offsets 116, 120, 124, 128.
pub const OFF_WHEEL_ON_RUMBLE_STRIP: usize = 116;
/// f32[4]: WheelInPuddleDepth FL, FR, RL, RR. Offsets 132, 136, 140, 144.
pub const OFF_WHEEL_IN_PUDDLE_DEPTH: usize = 132;
/// f32[4]: SurfaceRumble FL, FR, RL, RR (0..1). Offsets 148, 152, 156, 160.
pub const OFF_SURFACE_RUMBLE: usize = 148;
/// f32[4]: TireSlipAngle FL, FR, RL, RR. Offsets 164, 168, 172, 176.
pub const OFF_TIRE_SLIP_ANGLE: usize = 164;
/// f32[4]: TireCombinedSlip FL, FR, RL, RR. Offsets 180, 184, 188, 192.
pub const OFF_TIRE_COMBINED_SLIP: usize = 180;
/// f32[4]: SuspensionTravelMeters FL, FR, RL, RR. Offsets 196, 200, 204, 208.
pub const OFF_SUSPENSION_TRAVEL_M: usize = 196;
/// s32: CarOrdinal.
pub const OFF_CAR_ORDINAL: usize = 212;
/// s32: CarClass.
pub const OFF_CAR_CLASS: usize = 216;
/// s32: CarPerformanceIndex.
pub const OFF_CAR_PERFORMANCE_INDEX: usize = 220;
/// s32: DrivetrainType (0 = FWD, 1 = RWD, 2 = AWD).
pub const OFF_DRIVETRAIN_TYPE: usize = 224;
/// s32: NumCylinders.
pub const OFF_NUM_CYLINDERS: usize = 228;

// ---------------------------------------------------------------------------
// FH6 dash block: 232..323. FH6 inserts 12 bytes before the usual dash fields.
// ---------------------------------------------------------------------------

/// FH6-only reserved block: 3 x s32 at 232, 236, 240 (12 bytes; value unmapped).
/// FH5 had PositionX here. Do not read these as floats.
pub const OFF_FH6_DASH_RESERVED: usize = 232;
/// f32: PositionX (FH5 offset 232 + 12).
pub const OFF_POSITION_X: usize = 244;
/// f32: PositionY.
pub const OFF_POSITION_Y: usize = 248;
/// f32: PositionZ.
pub const OFF_POSITION_Z: usize = 252;
/// f32: Speed in m/s (FH5 offset 244 + 12).
pub const OFF_SPEED: usize = 256;
/// f32: Power in watts.
pub const OFF_POWER_W: usize = 260;
/// f32: Torque in Nm.
pub const OFF_TORQUE_NM: usize = 264;
/// f32[4]: TireTemp FL, FR, RL, RR in degrees Fahrenheit. Offsets 268, 272, 276, 280.
pub const OFF_TIRE_TEMP_F: usize = 268;
/// f32: Boost in psi.
pub const OFF_BOOST_PSI: usize = 284;
/// f32: Fuel (0..1).
pub const OFF_FUEL: usize = 288;
/// f32: DistanceTraveled in metres.
pub const OFF_DISTANCE_TRAVELLED: usize = 292;
/// f32: BestLap in seconds.
pub const OFF_BEST_LAP: usize = 296;
/// f32: LastLap in seconds.
pub const OFF_LAST_LAP: usize = 300;
/// f32: CurrentLap in seconds.
pub const OFF_CURRENT_LAP: usize = 304;
/// f32: CurrentRaceTime in seconds.
pub const OFF_CURRENT_RACE_TIME: usize = 308;
/// u16: LapNumber.
pub const OFF_LAP_NUMBER: usize = 312;
/// u8: RacePosition.
pub const OFF_RACE_POSITION: usize = 314;
/// u8: Accel (throttle), 0..255. FH5 offset 303 + 12.
pub const OFF_ACCEL: usize = 315;
/// u8: Brake, 0..255. FH5 offset 304 + 12. Confirmed by --dump-udp in live FH6.
pub const OFF_BRAKE: usize = 316;
/// u8: Clutch, 0..255.
pub const OFF_CLUTCH: usize = 317;
/// u8: HandBrake, 0..255.
pub const OFF_HANDBRAKE: usize = 318;
/// u8: Gear.
pub const OFF_GEAR: usize = 319;
/// s8: Steer, -127..127.
pub const OFF_STEER: usize = 320;
/// s8: NormalizedDrivingLine.
pub const OFF_NORMALIZED_DRIVING_LINE: usize = 321;
/// s8: NormalizedAIBrakeDifference.
pub const OFF_NORMALIZED_AI_BRAKE_DIFFERENCE: usize = 322;
/// Padding byte that brings the packet to 324 bytes.
pub const OFF_PADDING: usize = 323;

/// Wheel indices used by all `[f32; 4]` arrays.
pub const WHEEL_FL: usize = 0;
pub const WHEEL_FR: usize = 1;
pub const WHEEL_RL: usize = 2;
pub const WHEEL_RR: usize = 3;

#[derive(Debug, Clone, PartialEq)]
pub struct Telemetry {
    pub is_race_on: bool,
    pub timestamp_ms: u32,
    pub engine_max_rpm: f32,
    pub engine_idle_rpm: f32,
    pub current_engine_rpm: f32,
    /// AccelerationX (lateral), AccelerationY (vertical), AccelerationZ (longitudinal), m/s².
    /// FH6 Data Out offsets 20, 24, 28 (standard Forza sled layout).
    pub acceleration: [f32; 3],
    pub position: [f32; 3],
    pub velocity: [f32; 3],
    pub speed_ms: f32,
    pub drivetrain: i32,
    pub car_ordinal: i32,
    pub num_cylinders: i32,
    pub suspension_travel: [f32; 4],
    pub suspension_travel_m: [f32; 4],
    pub tire_slip_ratio: [f32; 4],
    pub tire_slip_angle: [f32; 4],
    pub tire_combined_slip: [f32; 4],
    pub wheel_on_rumble_strip: [f32; 4],
    pub wheel_in_puddle_depth: [f32; 4],
    pub surface_rumble: [f32; 4],
    pub tire_temp_f: [f32; 4],
    pub power_w: f32,
    pub torque_nm: f32,
    pub boost_psi: f32,
    pub fuel: f32,
    pub distance_m: f32,
    pub best_lap_s: f32,
    pub last_lap_s: f32,
    pub current_lap_s: f32,
    pub current_race_time_s: f32,
    pub lap_number: u16,
    pub race_position: u8,
    /// Normalized 0..1 from the raw 0..255 Accel byte.
    pub throttle: f32,
    /// Normalized 0..1 from the raw 0..255 Brake byte.
    pub brake: f32,
    pub clutch: f32,
    pub handbrake: f32,
    pub gear: u8,
    /// Normalized -1..1 from the s8 Steer byte.
    pub steer: f32,
    pub normalized_driving_line: i8,
    pub normalized_ai_brake_difference: i8,
}

impl Default for Telemetry {
    fn default() -> Self {
        Self {
            is_race_on: false,
            timestamp_ms: 0,
            engine_max_rpm: 0.0,
            engine_idle_rpm: 0.0,
            current_engine_rpm: 0.0,
            acceleration: [0.0; 3],
            position: [0.0; 3],
            velocity: [0.0; 3],
            speed_ms: 0.0,
            drivetrain: 0,
            car_ordinal: 0,
            num_cylinders: 0,
            suspension_travel: [0.0; 4],
            suspension_travel_m: [0.0; 4],
            tire_slip_ratio: [0.0; 4],
            tire_slip_angle: [0.0; 4],
            tire_combined_slip: [0.0; 4],
            wheel_on_rumble_strip: [0.0; 4],
            wheel_in_puddle_depth: [0.0; 4],
            surface_rumble: [0.0; 4],
            tire_temp_f: [0.0; 4],
            power_w: 0.0,
            torque_nm: 0.0,
            boost_psi: 0.0,
            fuel: 0.0,
            distance_m: 0.0,
            best_lap_s: 0.0,
            last_lap_s: 0.0,
            current_lap_s: 0.0,
            current_race_time_s: 0.0,
            lap_number: 0,
            race_position: 0,
            throttle: 0.0,
            brake: 0.0,
            clutch: 0.0,
            handbrake: 0.0,
            gear: 0,
            steer: 0.0,
            normalized_driving_line: 0,
            normalized_ai_brake_difference: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TelemetryError {
    WrongSize { got: usize, expected: usize },
}

impl fmt::Display for TelemetryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TelemetryError::WrongSize { got, expected } => {
                write!(f, "пакет {got} байт, ожидается {expected}")
            }
        }
    }
}

impl std::error::Error for TelemetryError {}

#[inline]
fn rd_f32(buf: &[u8], off: usize) -> f32 {
    f32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]])
}

#[inline]
fn rd_u32(buf: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]])
}

#[inline]
fn rd_i32(buf: &[u8], off: usize) -> i32 {
    i32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]])
}

#[inline]
fn rd_u16(buf: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([buf[off], buf[off + 1]])
}

#[inline]
fn rd_f32x3(buf: &[u8], off: usize) -> [f32; 3] {
    [rd_f32(buf, off), rd_f32(buf, off + 4), rd_f32(buf, off + 8)]
}

#[inline]
fn rd_f32x4(buf: &[u8], off: usize) -> [f32; 4] {
    [
        rd_f32(buf, off),
        rd_f32(buf, off + 4),
        rd_f32(buf, off + 8),
        rd_f32(buf, off + 12),
    ]
}

#[inline]
fn wr_f32(buf: &mut [u8], off: usize, value: f32) {
    buf[off..off + 4].copy_from_slice(&value.to_le_bytes());
}

#[inline]
fn wr_f32x4(buf: &mut [u8], off: usize, values: [f32; 4]) {
    for (i, value) in values.into_iter().enumerate() {
        wr_f32(buf, off + i * 4, value);
    }
}

#[inline]
fn clamp_u8(value: f32) -> u8 {
    (value.clamp(0.0, 1.0) * 255.0).round() as u8
}

#[inline]
fn clamp_s8(value: f32) -> i8 {
    (value.clamp(-1.0, 1.0) * 127.0).round() as i8
}

/// Parses one FH6 Data Out packet. The size check is strict: anything other
/// than 324 bytes is rejected instead of being read at stale FH4/FH5 offsets.
pub fn parse_fh6_packet(bytes: &[u8]) -> Result<Telemetry, TelemetryError> {
    if bytes.len() != PACKET_LEN {
        return Err(TelemetryError::WrongSize {
            got: bytes.len(),
            expected: PACKET_LEN,
        });
    }

    Ok(Telemetry {
        is_race_on: rd_i32(bytes, OFF_IS_RACE_ON) != 0,
        timestamp_ms: rd_u32(bytes, OFF_TIMESTAMP_MS),
        engine_max_rpm: rd_f32(bytes, OFF_ENGINE_MAX_RPM),
        engine_idle_rpm: rd_f32(bytes, OFF_ENGINE_IDLE_RPM),
        current_engine_rpm: rd_f32(bytes, OFF_CURRENT_ENGINE_RPM),
        acceleration: rd_f32x3(bytes, OFF_ACCELERATION_X),
        position: rd_f32x3(bytes, OFF_POSITION_X),
        velocity: rd_f32x3(bytes, OFF_VELOCITY_X),
        speed_ms: rd_f32(bytes, OFF_SPEED),
        drivetrain: rd_i32(bytes, OFF_DRIVETRAIN_TYPE),
        car_ordinal: rd_i32(bytes, OFF_CAR_ORDINAL),
        num_cylinders: rd_i32(bytes, OFF_NUM_CYLINDERS),
        suspension_travel: rd_f32x4(bytes, OFF_SUSPENSION_TRAVEL_NORM),
        suspension_travel_m: rd_f32x4(bytes, OFF_SUSPENSION_TRAVEL_M),
        tire_slip_ratio: rd_f32x4(bytes, OFF_TIRE_SLIP_RATIO),
        tire_slip_angle: rd_f32x4(bytes, OFF_TIRE_SLIP_ANGLE),
        tire_combined_slip: rd_f32x4(bytes, OFF_TIRE_COMBINED_SLIP),
        wheel_on_rumble_strip: rd_f32x4(bytes, OFF_WHEEL_ON_RUMBLE_STRIP),
        wheel_in_puddle_depth: rd_f32x4(bytes, OFF_WHEEL_IN_PUDDLE_DEPTH),
        surface_rumble: rd_f32x4(bytes, OFF_SURFACE_RUMBLE),
        tire_temp_f: rd_f32x4(bytes, OFF_TIRE_TEMP_F),
        power_w: rd_f32(bytes, OFF_POWER_W),
        torque_nm: rd_f32(bytes, OFF_TORQUE_NM),
        boost_psi: rd_f32(bytes, OFF_BOOST_PSI),
        fuel: rd_f32(bytes, OFF_FUEL),
        distance_m: rd_f32(bytes, OFF_DISTANCE_TRAVELLED),
        best_lap_s: rd_f32(bytes, OFF_BEST_LAP),
        last_lap_s: rd_f32(bytes, OFF_LAST_LAP),
        current_lap_s: rd_f32(bytes, OFF_CURRENT_LAP),
        current_race_time_s: rd_f32(bytes, OFF_CURRENT_RACE_TIME),
        lap_number: rd_u16(bytes, OFF_LAP_NUMBER),
        race_position: bytes[OFF_RACE_POSITION],
        throttle: f32::from(bytes[OFF_ACCEL]) / 255.0,
        brake: f32::from(bytes[OFF_BRAKE]) / 255.0,
        clutch: f32::from(bytes[OFF_CLUTCH]) / 255.0,
        handbrake: f32::from(bytes[OFF_HANDBRAKE]) / 255.0,
        gear: bytes[OFF_GEAR],
        steer: f32::from(bytes[OFF_STEER] as i8) / 127.0,
        normalized_driving_line: bytes[OFF_NORMALIZED_DRIVING_LINE] as i8,
        normalized_ai_brake_difference: bytes[OFF_NORMALIZED_AI_BRAKE_DIFFERENCE] as i8,
    })
}

impl Telemetry {
    /// Car speed in km/h. Non-finite or negative values are clamped to zero.
    pub fn speed_kmh(&self) -> f32 {
        if self.speed_ms.is_finite() {
            (self.speed_ms * 3.6).max(0.0)
        } else {
            0.0
        }
    }

    /// `CurrentEngineRpm / EngineMaxRpm`, or `0.0` when `EngineMaxRpm` is invalid
    /// (<= 500 RPM, non-finite) so missing/zero packets can never drive the redline RT.
    pub fn rpm_ratio(&self) -> f32 {
        if self.engine_max_rpm.is_finite()
            && self.engine_max_rpm > 500.0
            && self.current_engine_rpm.is_finite()
        {
            (self.current_engine_rpm / self.engine_max_rpm).max(0.0)
        } else {
            0.0
        }
    }

    /// Encodes a packet using the same FH6 offsets. Used by `--mock-fh6` so the
    /// synthetic feed travels through a real UDP socket and the production parser.
    /// Fields without a stored counterpart stay zero.
    pub fn encode_fh6(&self) -> [u8; PACKET_LEN] {
        let mut b = [0u8; PACKET_LEN];

        b[OFF_IS_RACE_ON..OFF_IS_RACE_ON + 4]
            .copy_from_slice(&(if self.is_race_on { 1i32 } else { 0i32 }).to_le_bytes());
        b[OFF_TIMESTAMP_MS..OFF_TIMESTAMP_MS + 4].copy_from_slice(&self.timestamp_ms.to_le_bytes());
        wr_f32(&mut b, OFF_ENGINE_MAX_RPM, self.engine_max_rpm);
        wr_f32(&mut b, OFF_ENGINE_IDLE_RPM, self.engine_idle_rpm);
        wr_f32(&mut b, OFF_CURRENT_ENGINE_RPM, self.current_engine_rpm);

        for i in 0..3 {
            wr_f32(&mut b, OFF_ACCELERATION_X + i * 4, self.acceleration[i]);
            wr_f32(&mut b, OFF_VELOCITY_X + i * 4, self.velocity[i]);
            wr_f32(&mut b, OFF_POSITION_X + i * 4, self.position[i]);
        }
        wr_f32x4(&mut b, OFF_SUSPENSION_TRAVEL_NORM, self.suspension_travel);
        wr_f32x4(&mut b, OFF_TIRE_SLIP_RATIO, self.tire_slip_ratio);
        wr_f32x4(
            &mut b,
            OFF_WHEEL_ON_RUMBLE_STRIP,
            self.wheel_on_rumble_strip,
        );
        wr_f32x4(
            &mut b,
            OFF_WHEEL_IN_PUDDLE_DEPTH,
            self.wheel_in_puddle_depth,
        );
        wr_f32x4(&mut b, OFF_SURFACE_RUMBLE, self.surface_rumble);
        wr_f32x4(&mut b, OFF_TIRE_SLIP_ANGLE, self.tire_slip_angle);
        wr_f32x4(&mut b, OFF_TIRE_COMBINED_SLIP, self.tire_combined_slip);
        wr_f32x4(&mut b, OFF_SUSPENSION_TRAVEL_M, self.suspension_travel_m);

        b[OFF_CAR_ORDINAL..OFF_CAR_ORDINAL + 4].copy_from_slice(&self.car_ordinal.to_le_bytes());
        b[OFF_DRIVETRAIN_TYPE..OFF_DRIVETRAIN_TYPE + 4]
            .copy_from_slice(&self.drivetrain.to_le_bytes());
        b[OFF_NUM_CYLINDERS..OFF_NUM_CYLINDERS + 4]
            .copy_from_slice(&self.num_cylinders.to_le_bytes());

        wr_f32(&mut b, OFF_SPEED, self.speed_ms);
        wr_f32(&mut b, OFF_POWER_W, self.power_w);
        wr_f32(&mut b, OFF_TORQUE_NM, self.torque_nm);
        wr_f32x4(&mut b, OFF_TIRE_TEMP_F, self.tire_temp_f);
        wr_f32(&mut b, OFF_BOOST_PSI, self.boost_psi);
        wr_f32(&mut b, OFF_FUEL, self.fuel);
        wr_f32(&mut b, OFF_DISTANCE_TRAVELLED, self.distance_m);
        wr_f32(&mut b, OFF_BEST_LAP, self.best_lap_s);
        wr_f32(&mut b, OFF_LAST_LAP, self.last_lap_s);
        wr_f32(&mut b, OFF_CURRENT_LAP, self.current_lap_s);
        wr_f32(&mut b, OFF_CURRENT_RACE_TIME, self.current_race_time_s);
        b[OFF_LAP_NUMBER..OFF_LAP_NUMBER + 2].copy_from_slice(&self.lap_number.to_le_bytes());
        b[OFF_RACE_POSITION] = self.race_position;
        b[OFF_ACCEL] = clamp_u8(self.throttle);
        b[OFF_BRAKE] = clamp_u8(self.brake);
        b[OFF_CLUTCH] = clamp_u8(self.clutch);
        b[OFF_HANDBRAKE] = clamp_u8(self.handbrake);
        b[OFF_GEAR] = self.gear;
        b[OFF_STEER] = clamp_s8(self.steer) as u8;
        b[OFF_NORMALIZED_DRIVING_LINE] = self.normalized_driving_line as u8;
        b[OFF_NORMALIZED_AI_BRAKE_DIFFERENCE] = self.normalized_ai_brake_difference as u8;
        b[OFF_PADDING] = 0;
        b
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put_f32(b: &mut [u8], off: usize, v: f32) {
        b[off..off + 4].copy_from_slice(&v.to_le_bytes());
    }

    fn put_i32(b: &mut [u8], off: usize, v: i32) {
        b[off..off + 4].copy_from_slice(&v.to_le_bytes());
    }

    /// Builds a packet by raw byte offsets (independent from encode_fh6) and checks
    /// that the parser reads the FH6 +12 dash layout and the standard sled layout.
    #[test]
    fn parses_known_fh6_offsets() {
        let mut b = [0u8; PACKET_LEN];
        put_i32(&mut b, 0, 1); // IsRaceOn
        b[4..8].copy_from_slice(&123_456u32.to_le_bytes());
        put_f32(&mut b, 8, 10_000.0); // EngineMaxRpm
        put_f32(&mut b, 12, 800.0); // EngineIdleRpm
        put_f32(&mut b, 16, 9_250.0); // CurrentEngineRpm
        put_f32(&mut b, 20, 1.5); // AccelerationX (lateral)
        put_f32(&mut b, 24, -9.8); // AccelerationY (vertical)
        put_f32(&mut b, 28, 3.25); // AccelerationZ (longitudinal)
        put_f32(&mut b, 68, 0.11); // suspension FL
        put_f32(&mut b, 72, 0.22); // FR
        put_f32(&mut b, 76, 0.33); // RL
        put_f32(&mut b, 80, 0.44); // RR
        put_f32(&mut b, 84, -0.25); // slip ratio FL (lockup)
        put_f32(&mut b, 88, 0.05);
        put_f32(&mut b, 92, 0.70); // slip ratio RL (wheelspin)
        put_f32(&mut b, 96, -0.02);
        put_f32(&mut b, 148, 0.61); // surface rumble FL
        put_f32(&mut b, 152, 0.62);
        put_f32(&mut b, 156, 0.63);
        put_f32(&mut b, 160, 0.64);
        put_f32(&mut b, 180, 0.81); // combined slip FL
        put_f32(&mut b, 184, 0.82);
        put_f32(&mut b, 188, 0.83);
        put_f32(&mut b, 192, 0.84);
        put_f32(&mut b, 196, 0.051); // suspension metres FL
        put_f32(&mut b, 200, 0.052);
        put_f32(&mut b, 204, 0.053);
        put_f32(&mut b, 208, 0.054);
        put_i32(&mut b, 224, 1); // RWD
        put_i32(&mut b, 228, 8);
        // FH6 dash (FH5 offsets + 12): PositionX at 244, Speed at 256, Accel 315, Brake 316.
        put_f32(&mut b, 244, 101.5); // PositionX
        put_f32(&mut b, 248, 202.5); // PositionY
        put_f32(&mut b, 252, 303.5); // PositionZ
        put_f32(&mut b, 256, 42.25); // Speed
        put_f32(&mut b, 260, 123_456.0); // Power
        put_f32(&mut b, 264, 321.0); // Torque
        put_f32(&mut b, 268, 180.0); // tire temp FL
        put_f32(&mut b, 284, 14.7); // boost
        put_f32(&mut b, 288, 0.75); // fuel
        put_f32(&mut b, 292, 1234.5); // distance
        b[312..314].copy_from_slice(&3u16.to_le_bytes()); // lap
        b[314] = 4; // race position
        b[315] = 128; // Accel
        b[316] = 255; // Brake
        b[317] = 10; // clutch
        b[318] = 20; // handbrake
        b[319] = 5; // gear
        b[320] = (-64i8) as u8; // steer
        b[321] = 7; // driving line
        b[322] = (-9i8) as u8; // AI brake diff

        let t = parse_fh6_packet(&b).unwrap();
        assert!(t.is_race_on);
        assert_eq!(t.timestamp_ms, 123_456);
        assert_eq!(t.engine_max_rpm, 10_000.0);
        assert_eq!(t.engine_idle_rpm, 800.0);
        assert_eq!(t.current_engine_rpm, 9_250.0);
        assert!((t.rpm_ratio() - 0.925).abs() < 1e-6);
        assert_eq!(t.acceleration, [1.5, -9.8, 3.25]);
        assert_eq!(t.suspension_travel, [0.11, 0.22, 0.33, 0.44]);
        assert_eq!(t.tire_slip_ratio, [-0.25, 0.05, 0.70, -0.02]);
        assert_eq!(t.surface_rumble, [0.61, 0.62, 0.63, 0.64]);
        assert_eq!(t.tire_combined_slip, [0.81, 0.82, 0.83, 0.84]);
        assert_eq!(t.suspension_travel_m, [0.051, 0.052, 0.053, 0.054]);
        assert_eq!(t.drivetrain, 1);
        assert_eq!(t.num_cylinders, 8);
        assert_eq!(t.position, [101.5, 202.5, 303.5]);
        assert_eq!(t.speed_ms, 42.25);
        assert_eq!(t.power_w, 123_456.0);
        assert_eq!(t.torque_nm, 321.0);
        assert_eq!(t.tire_temp_f[0], 180.0);
        assert_eq!(t.boost_psi, 14.7);
        assert_eq!(t.fuel, 0.75);
        assert_eq!(t.distance_m, 1234.5);
        assert_eq!(t.lap_number, 3);
        assert_eq!(t.race_position, 4);
        assert!((t.throttle - 128.0 / 255.0).abs() < 1e-6);
        assert_eq!(t.brake, 1.0);
        assert!((t.clutch - 10.0 / 255.0).abs() < 1e-6);
        assert!((t.handbrake - 20.0 / 255.0).abs() < 1e-6);
        assert_eq!(t.gear, 5);
        assert!((t.steer - (-64.0 / 127.0)).abs() < 1e-6);
        assert_eq!(t.normalized_driving_line, 7);
        assert_eq!(t.normalized_ai_brake_difference, -9);
    }

    #[test]
    fn rejects_wrong_packet_size() {
        for len in [0usize, 1, 232, 323, 325, 331, 336] {
            let err = parse_fh6_packet(&vec![0u8; len]).unwrap_err();
            assert_eq!(
                err,
                TelemetryError::WrongSize {
                    got: len,
                    expected: PACKET_LEN
                }
            );
        }
    }

    #[test]
    fn zero_packet_means_menu() {
        let t = parse_fh6_packet(&[0u8; PACKET_LEN]).unwrap();
        assert!(!t.is_race_on);
        assert_eq!(t.throttle, 0.0);
        assert_eq!(t.brake, 0.0);
        assert_eq!(t.speed_ms, 0.0);
        assert_eq!(t.tire_slip_ratio, [0.0; 4]);
        assert_eq!(t.surface_rumble, [0.0; 4]);
    }

    #[test]
    fn speed_kmh_converts_and_guards_invalid_values() {
        let mut t = Telemetry::default();
        assert_eq!(t.speed_kmh(), 0.0);
        t.speed_ms = 10.0;
        assert!((t.speed_kmh() - 36.0).abs() < 1e-6);
        t.speed_ms = -5.0;
        assert_eq!(t.speed_kmh(), 0.0);
        t.speed_ms = f32::NAN;
        assert_eq!(t.speed_kmh(), 0.0);
    }

    #[test]
    fn rpm_ratio_is_safe_for_zero_and_invalid_max_rpm() {
        let mut t = Telemetry::default();
        assert_eq!(t.rpm_ratio(), 0.0);

        t.engine_max_rpm = 0.0;
        t.current_engine_rpm = 9_000.0;
        assert_eq!(t.rpm_ratio(), 0.0);

        t.engine_max_rpm = 500.0;
        assert_eq!(t.rpm_ratio(), 0.0);

        t.engine_max_rpm = f32::NAN;
        assert_eq!(t.rpm_ratio(), 0.0);

        t.engine_max_rpm = 10_000.0;
        t.current_engine_rpm = f32::INFINITY;
        assert_eq!(t.rpm_ratio(), 0.0);

        t.current_engine_rpm = -100.0;
        assert_eq!(t.rpm_ratio(), 0.0);

        t.current_engine_rpm = 9_200.0;
        assert!((t.rpm_ratio() - 0.92).abs() < 1e-6);
    }

    #[test]
    fn encode_parse_roundtrip_preserves_all_fields() {
        let t = Telemetry {
            is_race_on: true,
            timestamp_ms: 987_654,
            engine_max_rpm: 10_000.0,
            engine_idle_rpm: 750.0,
            current_engine_rpm: 9_200.0,
            acceleration: [12.5, -9.81, -27.25],
            position: [1.25, -2.5, 3.75],
            velocity: [10.0, 0.5, -0.25],
            speed_ms: 12.5,
            drivetrain: 2,
            car_ordinal: 4242,
            num_cylinders: 6,
            suspension_travel: [0.1, 0.2, 0.3, 0.4],
            suspension_travel_m: [0.01, 0.02, 0.03, 0.04],
            tire_slip_ratio: [-0.3, 0.02, 0.5, -0.1],
            tire_slip_angle: [0.01, -0.02, 0.03, -0.04],
            tire_combined_slip: [0.5, 0.4, 0.7, 0.2],
            wheel_on_rumble_strip: [1.0, 0.0, 1.0, 0.0],
            wheel_in_puddle_depth: [0.0, 0.25, 0.0, 0.5],
            surface_rumble: [0.9, 0.1, 0.8, 0.2],
            tire_temp_f: [150.0, 151.0, 152.0, 153.0],
            power_w: 200_000.0,
            torque_nm: 450.0,
            boost_psi: 18.0,
            fuel: 0.6,
            distance_m: 5000.0,
            best_lap_s: 61.5,
            last_lap_s: 63.25,
            current_lap_s: 12.75,
            current_race_time_s: 137.5,
            lap_number: 4,
            race_position: 2,
            throttle: 204.0 / 255.0,
            brake: 51.0 / 255.0,
            clutch: 0.0,
            handbrake: 1.0,
            gear: 4,
            steer: -64.0 / 127.0,
            normalized_driving_line: -12,
            normalized_ai_brake_difference: 13,
        };
        let packet = t.encode_fh6();
        assert_eq!(packet.len(), 324);
        let parsed = parse_fh6_packet(&packet).unwrap();
        assert_eq!(parsed, t);
    }
}
