//! Monte Carlo over trials (SIM-004, MIS-001, THR-013, THR-015).
//!
//! Trial i runs with seed `trial_seed(seed, i)`, so trials are independent of each other and of
//! the order they finish in. They run in parallel with Rayon and are returned and summarised in
//! trial order, so results are identical for any number of threads (SIM-016).
//!
//! A trial **protects** the asset when no RF-addressable drone gets inside the standoff. Drones
//! jamming cannot address (RF-immune, A5) are reported as a separate residual and do not count
//! against jamming (THR-015); P(protect) counting them too is given alongside.

use crate::Rng;
use crate::drone::Autonomy;
use crate::engine::{Cause, Outcome, Sim, Trial};
use rayon::prelude::*;
use serde::Serialize;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// Seed of trial `i` of a run seeded with `seed`.
pub fn trial_seed(seed: u64, i: usize) -> u64 {
    Rng::new(seed ^ (i as u64).wrapping_mul(0xD1B5_4A32_D192_ED03)).next_u64()
}

/// Wilson score interval for k successes in n trials at 95 % (z = 1.96).
pub fn wilson(k: usize, n: usize) -> [f64; 2] {
    if n == 0 {
        return [0.0, 1.0];
    }
    let (z, n, p) = (1.96f64, n as f64, k as f64 / n as f64);
    let denom = 1.0 + z * z / n;
    let centre = (p + z * z / (2.0 * n)) / denom;
    let half = z * (p * (1.0 - p) / n + z * z / (4.0 * n * n)).sqrt() / denom;
    [(centre - half).max(0.0), (centre + half).min(1.0)]
}

/// Run `trials` trials, recording traces for the first `record`. Stops starting trials once
/// `cancel` is set; returns the finished ones as (index, trial), in index order. `progress` gets
/// the number finished so far.
pub fn run_trials(sim: &Sim, trials: usize, seed: u64, record: usize, cancel: &AtomicBool, progress: &(dyn Fn(usize) + Sync)) -> Vec<(usize, Trial)> {
    let done = AtomicUsize::new(0);
    let mut out: Vec<(usize, Trial)> = (0..trials)
        .into_par_iter()
        .filter_map(|i| {
            if cancel.load(Ordering::Relaxed) {
                return None;
            }
            let t = sim.trial(trial_seed(seed, i), i < record);
            progress(done.fetch_add(1, Ordering::Relaxed) + 1);
            Some((i, t))
        })
        .collect();
    out.sort_by_key(|(i, _)| *i);
    out
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ProfileStats {
    pub profile: String,
    pub autonomy: Autonomy,
    pub immune: bool,
    /// Drone-trials of this profile, summed over trials.
    pub drones: usize,
    pub leaked: usize,
    pub neutralised: usize,
    /// Neutralised (or held off) because a link was jammed, not lost to range or terrain.
    pub by_jamming: usize,
    /// Neutralised (or held off) by link loss that would have happened without jamming.
    pub by_range: usize,
    /// Still airborne outside the standoff when the run ended.
    pub held_off: usize,
    pub not_launched: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Summary {
    pub trials: usize,
    /// Trials in which no RF-addressable drone leaked.
    pub protected: usize,
    pub p_protect: f64,
    pub ci95: [f64; 2],
    /// Counting RF-immune drones as well.
    pub protected_all: usize,
    pub p_protect_all: f64,
    pub ci95_all: [f64; 2],
    /// Mean RF-addressable drones leaked per trial.
    pub mean_leaked: f64,
    /// Mean RF-immune drones leaked per trial: the residual jamming cannot address (THR-015).
    pub mean_residual: f64,
    pub by_profile: Vec<ProfileStats>,
    /// Count of each outcome over all drone-trials.
    pub outcomes: Vec<(Outcome, usize)>,
}

/// Summarise trials (in the order given).
pub fn summarise(trials: &[Trial]) -> Summary {
    let n = trials.len();
    let leaked = |t: &Trial, immune: bool| t.drones.iter().filter(|d| d.immune == immune && d.outcome == Outcome::Leaked).count();
    let protected = trials.iter().filter(|t| leaked(t, false) == 0).count();
    let protected_all = trials.iter().filter(|t| leaked(t, false) + leaked(t, true) == 0).count();
    let mean = |immune: bool| if n == 0 { 0.0 } else { trials.iter().map(|t| leaked(t, immune)).sum::<usize>() as f64 / n as f64 };

    let mut by_profile: Vec<ProfileStats> = Vec::new();
    let mut outcomes: Vec<(Outcome, usize)> = Vec::new();
    for d in trials.iter().flat_map(|t| &t.drones) {
        let s = match by_profile.iter_mut().position(|s| s.profile == d.profile) {
            Some(i) => &mut by_profile[i],
            None => {
                by_profile.push(ProfileStats { profile: d.profile.clone(), autonomy: d.autonomy, immune: d.immune, drones: 0, leaked: 0, neutralised: 0, by_jamming: 0, by_range: 0, held_off: 0, not_launched: 0 });
                by_profile.last_mut().expect("just pushed")
            }
        };
        s.drones += 1;
        if d.outcome != Outcome::Leaked {
            match d.cause {
                Some(Cause::Jamming) => s.by_jamming += 1,
                Some(Cause::Range) => s.by_range += 1,
                None => {}
            }
        }
        match d.outcome {
            Outcome::Leaked => s.leaked += 1,
            Outcome::Airborne => s.held_off += 1,
            Outcome::NotLaunched => s.not_launched += 1,
            o if o.neutralised() => s.neutralised += 1,
            _ => {}
        }
        match outcomes.iter_mut().find(|(o, _)| *o == d.outcome) {
            Some((_, c)) => *c += 1,
            None => outcomes.push((d.outcome, 1)),
        }
    }
    outcomes.sort();
    let p = |k: usize| if n == 0 { 0.0 } else { k as f64 / n as f64 };
    Summary {
        trials: n,
        protected,
        p_protect: p(protected),
        ci95: wilson(protected, n),
        protected_all,
        p_protect_all: p(protected_all),
        ci95_all: wilson(protected_all, n),
        mean_leaked: mean(false),
        mean_residual: mean(true),
        by_profile,
        outcomes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drone::profiles;
    use crate::engine::{Group, Scenario, Shape, Target, Wave};
    use crate::link::Jammer;
    use bp_geo::LonLat;
    use bp_rf::{Beam, Surface};
    use bp_terrain::Dem;
    use bp_world::Strategy;

    #[test]
    fn wilson_matches_hand_value() {
        let [lo, hi] = wilson(8, 10);
        assert!((lo - 0.4902).abs() < 1e-4 && (hi - 0.9433).abs() < 1e-4, "{lo} {hi}");
        assert_eq!(wilson(0, 0), [0.0, 1.0]);
    }

    /// SIM-016: identical trials and summary on 1 and on 4 threads. V-7 / THR-015: the fibre-optic
    /// drone is counted as residual, not against jamming.
    #[test]
    fn thread_count_does_not_change_results() {
        let dem = Dem::default();
        let asset = LonLat { lon: 0.0, lat: 51.0 };
        let jam = |f: f64, bw: f64| Jammer { at: asset, height_agl_m: 10.0, freq_mhz: f, bandwidth_mhz: bw, eirp_dbm: 47.0, beam: Beam::Omni, strategy: Strategy::Barrage };
        let sc = Scenario {
            waves: vec![Wave { groups: vec![Group { profile: "fpv-a0".into(), count: 2 }, Group { profile: "fpv-a5".into(), count: 1 }], bearings: 3, ..Wave::default() }],
            duration_s: 300.0,
            ..Scenario::default()
        };
        let sim = Sim::new(Surface::terrain(&dem), &[Target { name: "a".into(), shape: Shape::Point(asset) }], &[], vec![jam(868.0, 2.0), jam(5800.0, 40.0)], sc, &profiles()).unwrap();
        let cancel = AtomicBool::new(false);
        let run = |threads| rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap().install(|| run_trials(&sim, 12, 5, 2, &cancel, &|_| {}));
        let (one, four) = (run(1), run(4));
        assert_eq!(one, four);
        assert!(one[0].1.samples.len() > 10 && one[2].1.samples.is_empty(), "only the first two trials are recorded");
        let trials: Vec<Trial> = one.into_iter().map(|(_, t)| t).collect();
        let s = summarise(&trials);
        assert_eq!(s.trials, 12);
        assert_eq!(s.mean_residual, 1.0, "the fibre drone leaks every trial: {s:?}");
        assert_eq!(s.protected_all, 0);
        assert!(s.p_protect > 0.5, "jamming stops most A0 drones: {s:?}");
    }
}
