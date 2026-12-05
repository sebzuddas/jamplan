//! World model for RF planning (S4): nodes carrying N radios, each comms or jam.
//! Pure data and validation, no I/O (A1). Out-of-model values are rejected with the limit
//! that failed, never clamped (JAM-004, DRM-0640).

mod archetypes;
pub use archetypes::{ARCHETYPES, Archetype, archetype};

use serde::{Deserialize, Serialize};

/// Supported frequency range of the first-order model [MHz].
pub const FREQ_MIN_MHZ: f64 = 20.0;
pub const FREQ_MAX_MHZ: f64 = 6000.0;
/// Radio cap per node (T11 proposal).
pub const MAX_RADIOS: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Function {
    Comms,
    Jam,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Pattern {
    Omni,
    /// Sector or directional antenna with a horizontal 3 dB beamwidth.
    Sector { beamwidth_deg: f64 },
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Strategy {
    Spot,
    Barrage,
    /// Sweeps its bandwidth across a wider span [MHz].
    Sweep { span_mhz: f64 },
}

/// The link class an antenna provides or denies. A planning label only: it does not change the
/// physics, which depend on band, power, gain and strategy (JAM-010).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    ProvideC2,
    ProvideData,
    ProvideRelay,
    DenyCommand,
    DenyVideo,
    DenyNavigation,
    DenyMesh,
    Unassigned,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Radio {
    pub name: String,
    pub function: Function,
    pub enabled: bool,
    pub pattern: Pattern,
    pub gain_dbi: f64,
    /// Boresight azimuth, degrees clockwise from true north (ignored for omni).
    pub azimuth_deg: f64,
    pub freq_mhz: f64,
    pub bandwidth_mhz: f64,
    pub power_w: f64,
    pub power_max_w: f64,
    /// Amplifier efficiency (radiated / drawn), 0..1.
    pub efficiency: f64,
    pub role: Role,
    /// Jam radios only.
    pub strategy: Option<Strategy>,
    /// Comms radios: SINR a receiver needs to hold the link [dB].
    pub required_sinr_db: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum PlatformKind {
    Mast,
    Vehicle,
    Airborne,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Node {
    pub platform: PlatformKind,
    /// Radio height above the platform's base [m]: the mast. The base is the ground, or the top
    /// of the structure the node stands on (`mount_m`).
    pub height_agl_m: f64,
    /// Highest the platform can carry its radios [m] (JAM-014). Limits the mast, not the mount.
    pub max_height_m: f64,
    /// Height of the structure the node stands on, such as a roof, above the ground [m]; 0 on the
    /// ground. The antenna is `mount_m + height_agl_m` above the terrain (see `antenna_agl_m`).
    #[serde(default)]
    pub mount_m: f64,
    /// Electrical budget the node's supply can deliver [W] (JAM-005).
    pub power_budget_w: f64,
    /// Draw of electronics other than amplifiers [W] (PWR-001).
    pub overhead_w: f64,
    pub radios: Vec<Radio>,
}

impl Radio {
    /// Transmit power [dBm].
    pub fn power_dbm(&self) -> f64 {
        10.0 * (self.power_w * 1000.0).log10()
    }

    /// Electrical draw [W] (PWR-001).
    pub fn draw_w(&self) -> f64 {
        if self.enabled { self.power_w / self.efficiency } else { 0.0 }
    }

    /// Every violated limit, each stated (JAM-004). Empty means valid.
    // `!(x > 0.0)` on purpose: it also rejects NaN.
    #[allow(clippy::neg_cmp_op_on_partial_ord)]
    pub fn problems(&self) -> Vec<String> {
        let mut p = Vec::new();
        let n = &self.name;
        if !(FREQ_MIN_MHZ..=FREQ_MAX_MHZ).contains(&self.freq_mhz) {
            p.push(format!("{n}: frequency {} MHz is outside the supported {FREQ_MIN_MHZ}–{FREQ_MAX_MHZ} MHz", self.freq_mhz));
        }
        if !(self.bandwidth_mhz > 0.0 && self.bandwidth_mhz <= self.freq_mhz * 0.5) {
            p.push(format!("{n}: bandwidth {} MHz must be above 0 and at most half the frequency", self.bandwidth_mhz));
        }
        if !(self.power_max_w > 0.0) {
            p.push(format!("{n}: maximum power must be above 0 W"));
        }
        if !(self.power_w > 0.0 && self.power_w <= self.power_max_w) {
            p.push(format!("{n}: power {} W exceeds the radio maximum {} W (or is not positive)", self.power_w, self.power_max_w));
        }
        if !(-10.0..=40.0).contains(&self.gain_dbi) {
            p.push(format!("{n}: gain {} dBi is outside −10 to 40 dBi", self.gain_dbi));
        }
        if !(self.efficiency > 0.0 && self.efficiency <= 1.0) {
            p.push(format!("{n}: amplifier efficiency {} must be in (0, 1]", self.efficiency));
        }
        if let Pattern::Sector { beamwidth_deg } = self.pattern
            && !(1.0..=360.0).contains(&beamwidth_deg)
        {
            p.push(format!("{n}: beamwidth {beamwidth_deg}° must be between 1° and 360°"));
        }
        match (self.function, self.strategy) {
            (Function::Jam, None) => p.push(format!("{n}: a jam radio needs a strategy")),
            (Function::Comms, Some(_)) => p.push(format!("{n}: a comms radio has no jamming strategy")),
            (Function::Jam, Some(Strategy::Sweep { span_mhz })) if span_mhz < self.bandwidth_mhz => {
                p.push(format!("{n}: sweep span {span_mhz} MHz is narrower than the bandwidth {} MHz", self.bandwidth_mhz));
            }
            _ => {}
        }
        if self.function == Function::Comms && self.required_sinr_db.is_none() {
            p.push(format!("{n}: a comms radio needs a required SINR"));
        }
        p
    }
}

/// Highest structure a node may stand on [m].
pub const MAX_MOUNT_M: f64 = 500.0;

impl Node {
    /// Antenna height above the terrain [m]: the structure under the node plus the mast.
    pub fn antenna_agl_m(&self) -> f64 {
        self.mount_m + self.height_agl_m
    }

    /// Total electrical draw [W] (PWR-001).
    pub fn draw_w(&self) -> f64 {
        self.overhead_w + self.radios.iter().map(Radio::draw_w).sum::<f64>()
    }

    /// Every violated limit of the node and its radios. Empty means valid.
    pub fn problems(&self) -> Vec<String> {
        let mut p = Vec::new();
        if self.radios.is_empty() || self.radios.len() > MAX_RADIOS {
            p.push(format!("a node carries 1 to {MAX_RADIOS} radios, not {}", self.radios.len()));
        }
        if !(self.height_agl_m >= 0.0 && self.height_agl_m <= self.max_height_m) {
            p.push(format!("height {} m exceeds the platform maximum {} m (or is negative)", self.height_agl_m, self.max_height_m));
        }
        if !(0.0..=MAX_MOUNT_M).contains(&self.mount_m) {
            p.push(format!("mount height {} m must be 0 to {MAX_MOUNT_M} m", self.mount_m));
        }
        let draw = self.draw_w();
        if draw > self.power_budget_w {
            p.push(format!("power draw {draw:.0} W exceeds the node budget {:.0} W", self.power_budget_w));
        }
        for a in &self.radios {
            p.extend(a.problems());
        }
        p
    }
}

/// Overlap of two bands given as centre and width [MHz].
pub fn overlap_mhz(f1: f64, b1: f64, f2: f64, b2: f64) -> f64 {
    let lo = (f1 - b1 / 2.0).max(f2 - b2 / 2.0);
    let hi = (f1 + b1 / 2.0).min(f2 + b2 / 2.0);
    (hi - lo).max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_are_rejected_with_reasons_and_archetypes_are_valid() {
        for a in ARCHETYPES {
            let n = (a.build)();
            assert!(n.problems().is_empty(), "{}: {:?}", a.id, n.problems());
            assert_eq!(n.radios.len(), 4, "{} should carry four radios", a.id);
        }
        let mut n = archetype("relay-uhf").unwrap();
        n.height_agl_m = n.max_height_m + 1.0;
        n.radios[0].power_w = n.radios[0].power_max_w * 2.0;
        n.radios[0].freq_mhz = 10_000.0;
        let p = n.problems().join("\n");
        assert!(p.contains("platform maximum") && p.contains("exceeds the radio maximum") && p.contains("outside the supported"), "{p}");
        // V-10: a node whose draw exceeds its budget is rejected with the figure.
        let mut n = archetype("relay-uhf").unwrap();
        n.power_budget_w = 1.0;
        assert!(n.problems().iter().any(|m| m.contains("exceeds the node budget")));
        // A roof raises the antenna without counting against the mast limit (JAM-014).
        let mut n = archetype("relay-uhf").unwrap();
        n.mount_m = 30.0;
        assert!(n.problems().is_empty(), "{:?}", n.problems());
        assert_eq!(n.antenna_agl_m(), 40.0);
        n.mount_m = -1.0;
        assert!(n.problems().iter().any(|m| m.contains("mount height")));
        // Specifications stored before the mount existed still load, on the ground.
        let mut v = serde_json::to_value(archetype("relay-uhf").unwrap()).unwrap();
        v.as_object_mut().unwrap().remove("mount_m");
        assert_eq!(serde_json::from_value::<Node>(v).unwrap().mount_m, 0.0);
    }
}
