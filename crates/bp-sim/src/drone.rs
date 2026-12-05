//! Drone profiles (THR-001, THR-002): airframe, autonomy level, the RF links the drone depends on
//! and what it does when each link is lost (THR-003, FLT-010, FLT-011).
//!
//! Every archetype is generic: round, textbook-scale placeholders with no vendor or real-system
//! data (LEG-002). The autonomy ladder follows the ConOps (§3.7) and awaits practitioner review
//! (open item T10).

use crate::link::{LinkModel, RateStep};
use crate::vehicle::{Airframe, FixedWingParams, MultirotorParams};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Autonomy {
    A0,
    A1,
    A2,
    A3,
    A4,
    A5,
}

/// Which link, and so where its receiver is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LinkRole {
    /// Operator → drone; received on the drone.
    Command,
    /// Drone → operator; received at the operator.
    Video,
    /// Satellites → drone; received on the drone at a fixed signal level.
    Gnss,
}

/// What the drone does once a link has been down for longer than its failsafe timer (THR-003).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Response {
    /// Ignore the loss (a supervision-only link).
    Continue,
    /// Stop and hold (a fixed-wing loiters); resumes if the link returns.
    Hover,
    ReturnToLaunch,
    Land,
    Crash,
    /// GNSS loss: navigate on inertial or visual navigation with drift (FLT-011); GNSS back
    /// returns to normal navigation.
    Inertial,
    /// Continue to the target on its own and stop depending on links (terminal homing).
    Autonomous,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DroneLink {
    pub role: LinkRole,
    pub freq_mhz: f64,
    pub bandwidth_mhz: f64,
    /// Command: operator EIRP. Video: drone EIRP. GNSS: received signal power [dBm].
    pub power_dbm: f64,
    /// Receive antenna gain, applied to the wanted signal and the jamming alike (RF-002; the
    /// jammer sits near the drone's target, so roughly in the same direction).
    pub rx_gain_dbi: f64,
    pub noise_figure_db: f64,
    pub model: LinkModel,
    /// How long the link must stay down before the response applies [s] (FLT-010).
    pub failsafe_s: f64,
    pub response: Response,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub autonomy: Autonomy,
    pub airframe: Airframe,
    /// Cruise height above ground [m].
    pub cruise_agl_m: f64,
    pub endurance_s: f64,
    /// Position drift while on inertial navigation [m/s] (FLT-011).
    pub drift_m_s: f64,
    /// Links the drone depends on; empty means RF-immune (fibre-optic, THR-004).
    pub links: Vec<DroneLink>,
    /// How it flies to the target and reacts to jamming it senses.
    #[serde(default)]
    pub nav: Nav,
}

/// Reactive routing: the drone knows nothing of the jammers before it flies. Its route weaves
/// through seeded waypoints, and when a receiver on the drone senses jamming it detours around
/// the area ahead and remembers it (THR-017 terrain masking and THR-018 learning across waves are
/// not modelled).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Nav {
    /// Largest sideways offset of the intermediate waypoints from the straight line [m].
    pub weave_m: f64,
    /// Intermediate waypoints between launch and target (0 to 4).
    pub waypoints: usize,
    /// Detour on sensed jamming; None flies on regardless.
    pub avoid: Option<Avoid>,
}

/// When and how a drone detours around jamming it senses.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Avoid {
    /// Jamming-to-noise ratio on a receiver on the drone (command or GNSS) that counts as sensed [dB].
    pub detect_jn_db: f64,
    /// Radius of the area ahead that the drone then avoids and remembers [m].
    pub memory_m: f64,
    /// First turn off the bearing to the target [degrees].
    pub detour_deg: f64,
    /// If jamming still rises this long after a detour began, try the other side [s].
    pub probe_s: f64,
}

impl Default for Nav {
    fn default() -> Self {
        Self { weave_m: 250.0, waypoints: 2, avoid: Some(Avoid::default()) }
    }
}

impl Default for Avoid {
    fn default() -> Self {
        Self { detect_jn_db: 0.0, memory_m: 400.0, detour_deg: 60.0, probe_s: 3.0 }
    }
}

impl Nav {
    /// Straight at the target with no reaction (for tests and comparison).
    pub fn direct() -> Self {
        Self { weave_m: 0.0, waypoints: 0, avoid: None }
    }
    pub fn problems(&self) -> Vec<String> {
        let mut p = Vec::new();
        if !(0.0..=5000.0).contains(&self.weave_m) || self.waypoints > 4 {
            p.push("weave must be 0 to 5000 m with at most 4 waypoints".into());
        }
        if let Some(a) = &self.avoid
            && (!(0.0..=60.0).contains(&a.detect_jn_db) || !(50.0..=5000.0).contains(&a.memory_m) || !(0.0..=120.0).contains(&a.detour_deg) || !(0.0..=120.0).contains(&a.probe_s))
        {
            p.push("avoidance: detection −10 to 60 dB, memory 50 to 5000 m, detour 0 to 120°, probe 0 to 120 s".into());
        }
        p
    }
}

impl Profile {
    pub fn immune(&self) -> bool {
        self.links.is_empty()
    }
    #[allow(clippy::neg_cmp_op_on_partial_ord)]
    pub fn problems(&self) -> Vec<String> {
        let mut p: Vec<String> = self.airframe.problems();
        p.extend(self.nav.problems());
        if !(self.cruise_agl_m > 0.0 && self.endurance_s > 0.0 && self.drift_m_s >= 0.0) {
            p.push("cruise height and endurance must be above 0, drift 0 or more".into());
        }
        for l in &self.links {
            if !(l.freq_mhz > 0.0 && l.bandwidth_mhz > 0.0 && l.failsafe_s >= 0.0) {
                p.push(format!("{:?} link: frequency and bandwidth must be above 0, failsafe 0 or more", l.role));
            }
            p.extend(l.model.problems().into_iter().map(|m| format!("{:?} link: {m}", l.role)));
            if l.response == Response::Inertial && l.role != LinkRole::Gnss {
                p.push("only the GNSS link can fall back to inertial navigation".into());
            }
        }
        p.into_iter().map(|m| format!("{}: {m}", self.id)).collect()
    }
}

const FPV: Airframe = Airframe::Multirotor(MultirotorParams { max_speed_m_s: 30.0, max_tilt_deg: 45.0, response_s: 0.5, climb_m_s: 8.0, descent_m_s: 6.0 });
const WING: Airframe = Airframe::FixedWing(FixedWingParams {
    stall_m_s: 14.0, cruise_m_s: 25.0, max_m_s: 35.0, max_bank_deg: 35.0, roll_rate_deg_s: 60.0, accel_m_s2: 2.0, climb_m_s: 5.0, descent_m_s: 8.0,
});

/// Narrow fixed-channel command link (no spreading), 868 MHz, 0.5 W at the operator.
fn command_fixed(response: Response) -> DroneLink {
    DroneLink {
        role: LinkRole::Command, freq_mhz: 868.0, bandwidth_mhz: 0.5, power_dbm: 27.0, rx_gain_dbi: 0.0, noise_figure_db: 6.0,
        model: LinkModel::Digital { steps: vec![RateStep { rate_kbps: 50.0, sinr50_db: 5.0 }], width_db: 0.5, processing_gain_db: 0.0, frame_ms: 20.0 },
        failsafe_s: 1.0, response,
    }
}
/// Hopping 2.4 GHz command link: about 15 dB processing gain (RF-004).
fn command_hopping(response: Response) -> DroneLink {
    DroneLink {
        role: LinkRole::Command, freq_mhz: 2440.0, bandwidth_mhz: 1.0, power_dbm: 27.0, rx_gain_dbi: 0.0, noise_figure_db: 6.0,
        model: LinkModel::Digital { steps: vec![RateStep { rate_kbps: 100.0, sinr50_db: 5.0 }], width_db: 0.5, processing_gain_db: 15.0, frame_ms: 10.0 },
        failsafe_s: 1.0, response,
    }
}
/// Analog FM video, 5.8 GHz, 20 MHz channel, 0.5 W from the drone, 10 dBi patch at the goggles.
fn video_analog(response: Response) -> DroneLink {
    DroneLink {
        role: LinkRole::Video, freq_mhz: 5800.0, bandwidth_mhz: 20.0, power_dbm: 27.0, rx_gain_dbi: 10.0, noise_figure_db: 8.0,
        model: LinkModel::Analog { capture_db: 3.0, sinr50_db: 8.0, width_db: 1.5 },
        failsafe_s: 2.0, response,
    }
}
/// Digital video, 5.8 GHz, 20 MHz, with three rate steps.
fn video_digital(response: Response) -> DroneLink {
    DroneLink {
        role: LinkRole::Video, freq_mhz: 5800.0, bandwidth_mhz: 20.0, power_dbm: 27.0, rx_gain_dbi: 10.0, noise_figure_db: 8.0,
        model: LinkModel::Digital {
            steps: vec![RateStep { rate_kbps: 2_000.0, sinr50_db: 2.0 }, RateStep { rate_kbps: 8_000.0, sinr50_db: 8.0 }, RateStep { rate_kbps: 25_000.0, sinr50_db: 15.0 }],
            width_db: 0.5, processing_gain_db: 0.0, frame_ms: 10.0,
        },
        failsafe_s: 2.0, response,
    }
}
/// GNSS L1: −130 dBm at the antenna and about 43 dB of despreading gain, so a receiver loses
/// lock near J/S ≈ 33 dB (generic).
fn gnss(response: Response) -> DroneLink {
    DroneLink {
        role: LinkRole::Gnss, freq_mhz: 1575.42, bandwidth_mhz: 2.0, power_dbm: -130.0, rx_gain_dbi: 0.0, noise_figure_db: 3.0,
        model: LinkModel::Digital { steps: vec![RateStep { rate_kbps: 0.05, sinr50_db: 10.0 }], width_db: 1.0, processing_gain_db: 43.0, frame_ms: 20.0 },
        failsafe_s: 2.0, response,
    }
}
/// Supervision telemetry for a waypoint drone: losing it changes nothing.
fn telemetry() -> DroneLink {
    DroneLink { failsafe_s: 5.0, ..command_fixed(Response::Continue) }
}

/// The generic drone archetypes (THR-002), one per rung the slice covers (A6 swarms deferred).
pub fn profiles() -> Vec<Profile> {
    let fpv = |id: &str, name: &str, autonomy, links| Profile {
        id: id.into(), name: name.into(), autonomy, airframe: FPV, cruise_agl_m: 30.0, endurance_s: 600.0, drift_m_s: 0.0, links,
        nav: Nav::default(),
    };
    let wing = |id: &str, name: &str, autonomy, drift_m_s, links| Profile {
        id: id.into(), name: name.into(), autonomy, airframe: WING, cruise_agl_m: 120.0, endurance_s: 3600.0, drift_m_s, links,
        nav: Nav::default(),
    };
    vec![
        fpv("fpv-a0", "FPV, analog video, fixed channel (A0, generic)", Autonomy::A0, vec![command_fixed(Response::Crash), video_analog(Response::Crash)]),
        fpv("fpv-a1", "FPV, digital hopping links (A1, generic)", Autonomy::A1, vec![command_hopping(Response::Land), video_digital(Response::Crash)]),
        fpv("fpv-a4", "FPV, terminal homing after link loss (A4, generic)", Autonomy::A4, vec![command_hopping(Response::Autonomous), video_digital(Response::Autonomous)]),
        // No receiver to sense jamming with, so no avoidance.
        Profile { nav: Nav { avoid: None, ..Nav::default() }, ..fpv("fpv-a5", "FPV, fibre-optic tether (A5, RF-immune, generic)", Autonomy::A5, vec![]) },
        wing("fw-a2", "Fixed-wing, GNSS waypoints (A2, generic)", Autonomy::A2, 0.0, vec![telemetry(), gnss(Response::Hover)]),
        wing("fw-a3", "Fixed-wing, inertial fallback (A3, generic)", Autonomy::A3, 0.5, vec![telemetry(), gnss(Response::Inertial)]),
    ]
}

/// One archetype by id.
pub fn profile(id: &str) -> Option<Profile> {
    profiles().into_iter().find(|p| p.id == id)
}

#[cfg(test)]
mod tests {
    #[test]
    fn archetypes_are_valid() {
        for p in super::profiles() {
            assert!(p.problems().is_empty(), "{:?}", p.problems());
        }
        assert!(super::profile("fpv-a5").unwrap().immune());
    }
}
