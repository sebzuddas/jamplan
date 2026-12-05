//! Native vehicle models (VEH-007, VEH-008) behind a physics backend interface (SIM-003).
//!
//! Both are point-mass models in a local east/north frame, with altitude held above ground
//! level (the terrain under the vehicle is followed; no ground collision model). Wind is a
//! constant horizontal vector. Attitude is reduced to heading (and bank for fixed-wing); the
//! attitude-dependent antenna gain of RF-030 is deferred.

use serde::{Deserialize, Serialize};
use std::ops::{Add, Mul, Sub};

pub const G: f64 = 9.806_65;

/// East (x) and north (y) [m or m/s].
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Vec2 {
    pub x: f64,
    pub y: f64,
}

impl Vec2 {
    pub const ZERO: Vec2 = Vec2 { x: 0.0, y: 0.0 };
    pub fn len(self) -> f64 {
        self.x.hypot(self.y)
    }
    /// Unit vector (zero stays zero).
    pub fn unit(self) -> Vec2 {
        let l = self.len();
        if l > 1e-12 { self * (1.0 / l) } else { Vec2::ZERO }
    }
    /// Scaled down to at most `max` long.
    pub fn cap(self, max: f64) -> Vec2 {
        let l = self.len();
        if l > max { self * (max / l) } else { self }
    }
    /// Unit vector along a bearing, degrees clockwise from north.
    pub fn from_bearing(deg: f64) -> Vec2 {
        let r = deg.to_radians();
        Vec2 { x: r.sin(), y: r.cos() }
    }
    /// Bearing of the vector, degrees clockwise from north, in [0, 360).
    pub fn bearing(self) -> f64 {
        self.x.atan2(self.y).to_degrees().rem_euclid(360.0)
    }
}
impl Add for Vec2 {
    type Output = Vec2;
    fn add(self, o: Vec2) -> Vec2 {
        Vec2 { x: self.x + o.x, y: self.y + o.y }
    }
}
impl Sub for Vec2 {
    type Output = Vec2;
    fn sub(self, o: Vec2) -> Vec2 {
        Vec2 { x: self.x - o.x, y: self.y - o.y }
    }
}
impl Mul<f64> for Vec2 {
    type Output = Vec2;
    fn mul(self, k: f64) -> Vec2 {
        Vec2 { x: self.x * k, y: self.y * k }
    }
}

/// What the guidance asks of the vehicle: fly to a point at a speed and altitude.
#[derive(Debug, Clone, Copy)]
pub struct Command {
    pub target: Vec2,
    pub alt_agl_m: f64,
    pub speed_m_s: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct State {
    pub pos: Vec2,
    pub alt_agl_m: f64,
    /// Ground velocity.
    pub vel: Vec2,
    /// Heading of the airframe, degrees clockwise from north.
    pub heading_deg: f64,
}

/// The physics backend interface: native models now, JSBSim later (ADR-0011).
pub trait Physics {
    fn step(&mut self, cmd: &Command, wind: Vec2, dt: f64);
    fn state(&self) -> State;
}

fn climb(alt: f64, target: f64, up: f64, down: f64, dt: f64) -> f64 {
    alt + (target - alt).clamp(-down * dt, up * dt)
}

/// Multirotor parameters (VEH-007), generic.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct MultirotorParams {
    /// Highest airspeed (drag balanced by the thrust limit) [m/s].
    pub max_speed_m_s: f64,
    /// Largest tilt; horizontal acceleration is limited to g·tan(tilt).
    pub max_tilt_deg: f64,
    /// Velocity response time constant [s].
    pub response_s: f64,
    pub climb_m_s: f64,
    pub descent_m_s: f64,
}

/// Fixed-wing parameters (VEH-008), generic.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct FixedWingParams {
    pub stall_m_s: f64,
    pub cruise_m_s: f64,
    pub max_m_s: f64,
    pub max_bank_deg: f64,
    pub roll_rate_deg_s: f64,
    /// Along-track acceleration limit [m/s²].
    pub accel_m_s2: f64,
    pub climb_m_s: f64,
    pub descent_m_s: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "class", rename_all = "snake_case")]
pub enum Airframe {
    Multirotor(MultirotorParams),
    FixedWing(FixedWingParams),
}

impl Airframe {
    pub fn cruise_m_s(&self) -> f64 {
        match self {
            Airframe::Multirotor(p) => p.max_speed_m_s * 0.8,
            Airframe::FixedWing(p) => p.cruise_m_s,
        }
    }
    pub fn label(&self) -> &'static str {
        match self {
            Airframe::Multirotor(_) => "multirotor",
            Airframe::FixedWing(_) => "fixed-wing",
        }
    }
    #[allow(clippy::neg_cmp_op_on_partial_ord)]
    pub fn problems(&self) -> Vec<String> {
        let mut p = Vec::new();
        match *self {
            Airframe::Multirotor(m) => {
                if !(m.max_speed_m_s > 0.0 && m.response_s > 0.0 && m.climb_m_s > 0.0 && m.descent_m_s > 0.0) {
                    p.push("multirotor speeds, rates and response time must be above 0".into());
                }
                if !(m.max_tilt_deg > 0.0 && m.max_tilt_deg < 80.0) {
                    p.push(format!("tilt {}° must be above 0° and below 80°", m.max_tilt_deg));
                }
            }
            Airframe::FixedWing(f) => {
                if !(f.stall_m_s > 0.0 && f.stall_m_s < f.cruise_m_s && f.cruise_m_s <= f.max_m_s) {
                    p.push(format!("fixed-wing speeds must satisfy 0 < stall ({}) < cruise ({}) ≤ max ({})", f.stall_m_s, f.cruise_m_s, f.max_m_s));
                }
                if !(f.max_bank_deg > 0.0 && f.max_bank_deg < 80.0) {
                    p.push(format!("bank {}° must be above 0° and below 80°", f.max_bank_deg));
                }
                if !(f.roll_rate_deg_s > 0.0 && f.accel_m_s2 > 0.0 && f.climb_m_s > 0.0 && f.descent_m_s > 0.0) {
                    p.push("fixed-wing roll rate, acceleration and climb rates must be above 0".into());
                }
            }
        }
        p
    }
    /// A vehicle of this airframe at a position, altitude and heading, at cruise speed.
    pub fn spawn(&self, pos: Vec2, alt_agl_m: f64, heading_deg: f64) -> Body {
        match *self {
            Airframe::Multirotor(p) => Body::Multirotor(Multirotor { p, pos, alt: alt_agl_m, v_air: Vec2::ZERO, vel: Vec2::ZERO, heading_deg }),
            Airframe::FixedWing(p) => Body::FixedWing(FixedWing { p, pos, alt: alt_agl_m, psi: heading_deg.to_radians(), bank: 0.0, v: p.cruise_m_s, vel: Vec2::from_bearing(heading_deg) * p.cruise_m_s }),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Multirotor {
    p: MultirotorParams,
    pos: Vec2,
    alt: f64,
    v_air: Vec2,
    /// Ground velocity.
    vel: Vec2,
    heading_deg: f64,
}

impl Physics for Multirotor {
    fn step(&mut self, cmd: &Command, wind: Vec2, dt: f64) {
        let p = &self.p;
        let a_max = G * p.max_tilt_deg.to_radians().tan();
        let to = cmd.target - self.pos;
        // Approach at the commanded speed, braking so it stops at the target.
        let speed = cmd.speed_m_s.min(p.max_speed_m_s).min((a_max * to.len()).sqrt());
        let want_air = (to.unit() * speed - wind).cap(p.max_speed_m_s);
        let accel = ((want_air - self.v_air) * (1.0 / p.response_s)).cap(a_max);
        self.v_air = (self.v_air + accel * dt).cap(p.max_speed_m_s);
        self.vel = self.v_air + wind;
        self.pos = self.pos + self.vel * dt;
        self.alt = climb(self.alt, cmd.alt_agl_m, p.climb_m_s, p.descent_m_s, dt);
        if self.v_air.len() > 0.5 {
            self.heading_deg = self.v_air.bearing();
        }
    }
    fn state(&self) -> State {
        State { pos: self.pos, alt_agl_m: self.alt, vel: self.vel, heading_deg: self.heading_deg }
    }
}

#[derive(Debug, Clone)]
pub struct FixedWing {
    p: FixedWingParams,
    pos: Vec2,
    alt: f64,
    /// Heading [rad], clockwise from north.
    psi: f64,
    /// Bank [rad], positive turns right.
    bank: f64,
    /// Airspeed [m/s].
    v: f64,
    vel: Vec2,
}

/// Bank per radian of heading error.
const BANK_GAIN: f64 = 2.0;

impl Physics for FixedWing {
    fn step(&mut self, cmd: &Command, wind: Vec2, dt: f64) {
        let p = &self.p;
        let to = cmd.target - self.pos;
        let course = to.x.atan2(to.y);
        let err = (course - self.psi + 3.0 * std::f64::consts::PI).rem_euclid(2.0 * std::f64::consts::PI) - std::f64::consts::PI;
        let max_bank = p.max_bank_deg.to_radians();
        let bank_cmd = (BANK_GAIN * err).clamp(-max_bank, max_bank);
        let roll = p.roll_rate_deg_s.to_radians() * dt;
        self.bank += (bank_cmd - self.bank).clamp(-roll, roll);
        let v_cmd = cmd.speed_m_s.clamp(p.stall_m_s, p.max_m_s);
        self.v = (self.v + (v_cmd - self.v).clamp(-p.accel_m_s2 * dt, p.accel_m_s2 * dt)).clamp(p.stall_m_s, p.max_m_s);
        self.psi += G * self.bank.tan() / self.v * dt;
        self.vel = Vec2 { x: self.psi.sin(), y: self.psi.cos() } * self.v + wind;
        self.pos = self.pos + self.vel * dt;
        self.alt = climb(self.alt, cmd.alt_agl_m, p.climb_m_s, p.descent_m_s, dt);
    }
    fn state(&self) -> State {
        State { pos: self.pos, alt_agl_m: self.alt, vel: self.vel, heading_deg: self.psi.to_degrees().rem_euclid(360.0) }
    }
}

/// Either native model (static dispatch keeps the hot loop cheap).
#[derive(Debug, Clone)]
pub enum Body {
    Multirotor(Multirotor),
    FixedWing(FixedWing),
}

impl Physics for Body {
    fn step(&mut self, cmd: &Command, wind: Vec2, dt: f64) {
        match self {
            Body::Multirotor(m) => m.step(cmd, wind, dt),
            Body::FixedWing(f) => f.step(cmd, wind, dt),
        }
    }
    fn state(&self) -> State {
        match self {
            Body::Multirotor(m) => m.state(),
            Body::FixedWing(f) => f.state(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f64 = 0.05;
    const QUAD: MultirotorParams = MultirotorParams { max_speed_m_s: 30.0, max_tilt_deg: 45.0, response_s: 0.5, climb_m_s: 8.0, descent_m_s: 6.0 };
    const PLANE: FixedWingParams = FixedWingParams {
        stall_m_s: 14.0, cruise_m_s: 25.0, max_m_s: 35.0, max_bank_deg: 35.0, roll_rate_deg_s: 60.0, accel_m_s2: 2.0, climb_m_s: 5.0, descent_m_s: 8.0,
    };

    fn run(b: &mut Body, cmd: Command, wind: Vec2, seconds: f64) {
        for _ in 0..(seconds / DT).round() as usize {
            b.step(&cmd, wind, DT);
        }
    }

    /// VEH-008: a saturated turn has radius V²/(g·tan φ) (±5 %), and speed never drops below stall.
    #[test]
    fn fixed_wing_turn_radius_and_stall() {
        let mut b = Airframe::FixedWing(PLANE).spawn(Vec2::ZERO, 100.0, 0.0);
        // Target far behind and slightly right: a long right turn at full bank, at cruise speed.
        let cmd = Command { target: Vec2 { x: 10.0, y: -5000.0 }, alt_agl_m: 100.0, speed_m_s: PLANE.cruise_m_s };
        run(&mut b, cmd, Vec2::ZERO, 2.0); // roll in
        let mut pts = Vec::new();
        for _ in 0..3 {
            pts.push(b.state().pos);
            run(&mut b, cmd, Vec2::ZERO, 1.0);
        }
        // Circumradius of three points on the turn.
        let (a, b2, c) = ((pts[1] - pts[0]).len(), (pts[2] - pts[1]).len(), (pts[2] - pts[0]).len());
        let cross = (pts[1] - pts[0]).x * (pts[2] - pts[0]).y - (pts[1] - pts[0]).y * (pts[2] - pts[0]).x;
        let r = a * b2 * c / (2.0 * cross.abs());
        let v = PLANE.cruise_m_s;
        let expected = v * v / (G * PLANE.max_bank_deg.to_radians().tan());
        assert!((r - expected).abs() / expected < 0.05, "radius {r:.1} m, expected {expected:.1} m");
        // Asked to fly at 0 m/s it slows to stall speed and no further.
        for _ in 0..400 {
            b.step(&Command { speed_m_s: 0.0, ..cmd }, Vec2::ZERO, DT);
            assert!(b.state().vel.len() >= PLANE.stall_m_s - 1e-9);
        }
        assert!((b.state().vel.len() - PLANE.stall_m_s).abs() < 1e-9);
    }

    /// VEH-007: a multirotor flies to a waypoint and stops there.
    #[test]
    fn multirotor_reaches_waypoint() {
        let mut b = Airframe::Multirotor(QUAD).spawn(Vec2::ZERO, 20.0, 0.0);
        let target = Vec2 { x: 300.0, y: 400.0 };
        run(&mut b, Command { target, alt_agl_m: 50.0, speed_m_s: 25.0 }, Vec2::ZERO, 60.0);
        let s = b.state();
        assert!((s.pos - target).len() < 2.0 && s.vel.len() < 0.5, "{s:?}");
        assert!((s.alt_agl_m - 50.0).abs() < 1e-9);
    }

    /// VEH-007: in a steady wind below its top speed a multirotor holds its point.
    #[test]
    fn multirotor_holds_in_wind() {
        let mut b = Airframe::Multirotor(QUAD).spawn(Vec2::ZERO, 20.0, 0.0);
        let wind = Vec2 { x: 8.0, y: -3.0 };
        let cmd = Command { target: Vec2::ZERO, alt_agl_m: 20.0, speed_m_s: 25.0 };
        run(&mut b, cmd, wind, 30.0);
        assert!(b.state().pos.len() < 2.0, "drifted {:.1} m", b.state().pos.len());
        // Wind stronger than its top speed blows it away.
        run(&mut b, cmd, Vec2 { x: 40.0, y: 0.0 }, 10.0);
        assert!(b.state().pos.x > 50.0);
    }
}
