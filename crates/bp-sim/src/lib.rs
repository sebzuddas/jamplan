//! Drone-wave simulation with jamming. Pure: no I/O (A1).
//!
//! Red drones (FPV multirotors and fixed-wing aircraft) fly at a protected asset. Jamming never
//! touches the airframe, only the RF links a drone depends on (command, video, navigation), so
//! each RF step evaluates every link against every in-band jammer and the drone reacts to losing
//! a link as its autonomy level dictates. See ADR-0014.
//!
//! - [`link`]: J/S, strategy factors, analog and digital link curves (RF-002 to RF-006, RF-027 to RF-029).
//! - [`vehicle`]: native multirotor and fixed-wing models behind [`vehicle::Physics`] (VEH-007, VEH-008).
//! - [`drone`]: drone profiles, autonomy levels and link-loss responses (THR-001 to THR-004).
//! - [`engine`]: waves and the fixed-step multi-rate scheduler for one trial (THR-006, THR-008, SIM-002, SIM-007).
//! - [`montecarlo`]: seeded trials in parallel and P(protect) with an interval (SIM-004, MIS-001, THR-013, THR-015).

pub mod drone;
pub mod engine;
pub mod link;
pub mod montecarlo;
pub mod vehicle;

pub use drone::{Autonomy, Avoid, LinkRole, Nav, Profile, Response, profile, profiles};
pub use engine::{Cause, DroneResult, Event, Group, LaunchSite, Mode, Origin, Outcome, Polygon, Sample, Scenario, Shape, Sim, Target, Trial, Wave};
pub use link::{Jammer, LinkModel, Quality};
pub use montecarlo::{Summary, run_trials, summarise, trial_seed, wilson};
pub use vehicle::Vec2;

use serde::{Deserialize, Serialize};

/// What a simulation run is: the scenario, how many Monte Carlo trials, the seed, and how many
/// trials keep full traces. The same in the app, the scenario document and the CLI.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct SimSettings {
    pub scenario: Scenario,
    /// Monte Carlo trials (SIM-004).
    pub trials: usize,
    pub seed: u64,
    /// The first this many trials keep full traces for replay (S2: the rest keep scores only).
    pub record_trials: usize,
}

impl SimSettings {
    /// Every problem, with at most `max_trials` trials (the app and the CLI set different caps).
    pub fn problems(&self, max_trials: usize) -> Vec<String> {
        let mut p = self.scenario.problems();
        if !(1..=max_trials).contains(&self.trials) {
            p.push(format!("trials {} must be 1 to {max_trials}", self.trials));
        }
        if self.record_trials > 10 || self.record_trials > self.trials {
            p.push(format!("recorded trials {} must be at most 10 and at most the number of trials", self.record_trials));
        }
        p
    }
}

use bp_geo::LonLat;

/// A local east/north frame in metres around an origin, with the WGS84 radii of curvature at the
/// origin (the same approximation as the Quick propagation model; error well under 0.1 % over a
/// 10 km site).
#[derive(Debug, Clone, Copy)]
pub struct Frame {
    pub origin: LonLat,
    m_per_deg_lon: f64,
    m_per_deg_lat: f64,
}

impl Frame {
    pub fn new(origin: LonLat) -> Self {
        let phi = origin.lat.to_radians();
        let e2 = 6.694_379_990_141_316e-3;
        let w = (1.0 - e2 * phi.sin().powi(2)).sqrt();
        let m = 6_378_137.0 * (1.0 - e2) / w.powi(3);
        let n = 6_378_137.0 / w;
        Self { origin, m_per_deg_lon: n * phi.cos() * std::f64::consts::PI / 180.0, m_per_deg_lat: m * std::f64::consts::PI / 180.0 }
    }
    pub fn to_local(&self, p: LonLat) -> Vec2 {
        Vec2 { x: (p.lon - self.origin.lon) * self.m_per_deg_lon, y: (p.lat - self.origin.lat) * self.m_per_deg_lat }
    }
    pub fn to_lonlat(&self, v: Vec2) -> LonLat {
        LonLat { lon: self.origin.lon + v.x / self.m_per_deg_lon, lat: self.origin.lat + v.y / self.m_per_deg_lat }
    }
}

/// SplitMix64: small, fast and fully specified, so seeds reproduce on every platform.
#[derive(Debug, Clone)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    /// Uniform in [0, 1).
    pub fn unit(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }
    /// Uniform in [−1, 1).
    pub fn signed(&mut self) -> f64 {
        2.0 * self.unit() - 1.0
    }
}
