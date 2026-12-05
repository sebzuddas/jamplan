//! Generic node archetypes (JAM-006, LEG-002): no vendor, real system or classified data.
//! Every value is a round, textbook-scale placeholder, labelled generic.

use crate::{Radio, Function, Node, Pattern, PlatformKind, Role, Strategy};

pub struct Archetype {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub build: fn() -> Node,
}

#[allow(clippy::too_many_arguments)]
fn comms(name: &str, freq: f64, bw: f64, power: f64, gain: f64, pattern: Pattern, role: Role, sinr: f64) -> Radio {
    Radio {
        name: name.into(), function: Function::Comms, enabled: true, pattern, gain_dbi: gain, azimuth_deg: 0.0,
        freq_mhz: freq, bandwidth_mhz: bw, power_w: power, power_max_w: power * 2.0, efficiency: 0.35, role,
        strategy: None, required_sinr_db: Some(sinr),
    }
}

#[allow(clippy::too_many_arguments)]
fn jam(name: &str, freq: f64, bw: f64, power: f64, gain: f64, pattern: Pattern, role: Role, s: Strategy) -> Radio {
    Radio {
        name: name.into(), function: Function::Jam, enabled: true, pattern, gain_dbi: gain, azimuth_deg: 0.0,
        freq_mhz: freq, bandwidth_mhz: bw, power_w: power, power_max_w: power * 2.0, efficiency: 0.3, role,
        strategy: Some(s), required_sinr_db: None,
    }
}

/// A spare radio slot, switched off, so every node shows its four radios.
fn spare(n: u8) -> Radio {
    let mut r = comms(&format!("Radio {n} (spare)"), 433.0, 0.025, 1.0, 2.0, OMNI, Role::Unassigned, 10.0);
    r.enabled = false;
    r
}

const OMNI: Pattern = Pattern::Omni;
const SECTOR90: Pattern = Pattern::Sector { beamwidth_deg: 90.0 };

pub const ARCHETYPES: &[Archetype] = &[
    Archetype {
        id: "relay-uhf",
        name: "Comms relay, UHF mast (generic)",
        description: "Two omni UHF comms radios on a 12 m mast",
        build: || Node {
            platform: PlatformKind::Mast, height_agl_m: 10.0, max_height_m: 12.0, mount_m: 0.0, power_budget_w: 400.0, overhead_w: 30.0,
            radios: vec![
                comms("C2 UHF", 400.0, 0.025, 10.0, 3.0, OMNI, Role::ProvideC2, 10.0),
                comms("Data UHF", 450.0, 1.0, 20.0, 5.0, OMNI, Role::ProvideData, 15.0),
                comms("Backhaul 2.4G", 2400.0, 20.0, 1.0, 12.0, SECTOR90, Role::ProvideRelay, 15.0),
                spare(4),
            ],
        },
    },
    Archetype {
        id: "relay-ism-vehicle",
        name: "Comms relay, 2.4 GHz vehicle (generic)",
        description: "Sector mesh radios on a vehicle mast",
        build: || Node {
            platform: PlatformKind::Vehicle, height_agl_m: 4.0, max_height_m: 6.0, mount_m: 0.0, power_budget_w: 200.0, overhead_w: 20.0,
            radios: vec![
                comms("Mesh A", 2400.0, 20.0, 1.0, 12.0, SECTOR90, Role::ProvideRelay, 12.0),
                comms("Mesh B", 2400.0, 20.0, 1.0, 12.0, Pattern::Sector { beamwidth_deg: 90.0 }, Role::ProvideRelay, 12.0),
                comms("Mesh C", 2400.0, 20.0, 1.0, 12.0, Pattern::Sector { beamwidth_deg: 90.0 }, Role::ProvideRelay, 12.0),
                comms("C2 UHF", 433.0, 0.025, 5.0, 3.0, OMNI, Role::ProvideC2, 10.0),
            ],
        },
    },
    Archetype {
        id: "jammer-omni-4band",
        name: "Jamming node, 4-band omni (generic)",
        description: "Spot, barrage and sweep radios across command, video and navigation bands",
        build: || Node {
            platform: PlatformKind::Mast, height_agl_m: 6.0, max_height_m: 8.0, mount_m: 0.0, power_budget_w: 1500.0, overhead_w: 50.0,
            radios: vec![
                jam("Command spot 868", 868.0, 2.0, 20.0, 3.0, OMNI, Role::DenyCommand, Strategy::Spot),
                jam("Command barrage 2.4G", 2440.0, 80.0, 50.0, 5.0, OMNI, Role::DenyCommand, Strategy::Barrage),
                jam("Video sweep 5.8G", 5800.0, 20.0, 50.0, 6.0, OMNI, Role::DenyVideo, Strategy::Sweep { span_mhz: 150.0 }),
                jam("GNSS L1 barrage", 1575.0, 20.0, 10.0, 3.0, OMNI, Role::DenyNavigation, Strategy::Barrage),
            ],
        },
    },
    Archetype {
        id: "jammer-directional",
        name: "Jamming node, directional 2.4/5.8 GHz (generic)",
        description: "High-gain sector radios for a threat bearing",
        build: || Node {
            platform: PlatformKind::Vehicle, height_agl_m: 3.0, max_height_m: 5.0, mount_m: 0.0, power_budget_w: 800.0, overhead_w: 40.0,
            radios: vec![
                jam("Command 2.4G sector", 2440.0, 80.0, 40.0, 14.0, SECTOR90, Role::DenyCommand, Strategy::Barrage),
                jam("Video 5.8G sector", 5800.0, 40.0, 40.0, 14.0, Pattern::Sector { beamwidth_deg: 60.0 }, Role::DenyVideo, Strategy::Barrage),
                jam("Command 900 sector", 915.0, 26.0, 20.0, 10.0, SECTOR90, Role::DenyCommand, Strategy::Barrage),
                spare(4),
            ],
        },
    },
    Archetype {
        id: "jammer-portable",
        name: "Jamming node, portable (generic)",
        description: "Low-power spot jammer for close protection",
        build: || Node {
            platform: PlatformKind::Mast, height_agl_m: 2.0, max_height_m: 3.0, mount_m: 0.0, power_budget_w: 150.0, overhead_w: 10.0,
            radios: vec![
                jam("Command spot 2.4G", 2440.0, 10.0, 10.0, 3.0, OMNI, Role::DenyCommand, Strategy::Spot),
                jam("Video spot 5.8G", 5800.0, 20.0, 5.0, 3.0, OMNI, Role::DenyVideo, Strategy::Spot),
                spare(3),
                spare(4),
            ],
        },
    },
];

/// A fresh node built from an archetype id.
pub fn archetype(id: &str) -> Option<Node> {
    ARCHETYPES.iter().find(|a| a.id == id).map(|a| (a.build)())
}
