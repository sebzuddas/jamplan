//! Placement optimisation (OPT-014 to OPT-016): the placement problem, the coverage objective
//! and a particle swarm optimiser. Pure: no I/O (A1).
//!
//! The optimiser and the fitness sit behind the [`Optimiser`] and [`Objective`] traits, so the
//! PSO can be replaced or joined by NSGA (OPT-003) and further fitness terms (AoI weights and
//! power, OPT-019 and OPT-020) can be added without touching the optimiser.

mod problem;
mod pso;
mod siting;

pub use problem::{Area, AreaInfo, AreaScore, Polygon, Problem, Radio, Score, Spec, polygon_contains};
pub use pso::Pso;
pub use siting::{Geom, PowerSource, SiteInfo, Siting, power_credit, tree_weight};

use bp_geo::{BBox, LonLat};
use serde::{Deserialize, Serialize};

/// A candidate node position, switched on or off.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Site {
    pub lon: f64,
    pub lat: f64,
    pub on: bool,
}

/// What an optimiser maximises.
pub trait Objective: Sync {
    /// Number of candidate nodes K.
    fn k(&self) -> usize;
    /// Where nodes may be placed.
    fn region(&self) -> BBox;
    /// Fitness of a layout of K sites; higher is better.
    fn fitness(&self, layout: &[Site]) -> f64;
}

/// Reported after the initial swarm (iteration 0) and after every iteration.
pub struct Progress<'a> {
    pub iter: usize,
    pub iterations: usize,
    pub best_fitness: f64,
    pub best: &'a [Site],
    /// The best layout changed in this iteration.
    pub improved: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Outcome {
    pub best: Vec<Site>,
    pub best_fitness: f64,
    /// Iterations completed.
    pub iterations: usize,
    /// Stopped early because the progress callback returned false.
    pub cancelled: bool,
}

pub trait Optimiser {
    /// Maximise `objective`. `progress` runs after every iteration; returning false stops.
    fn optimise(&self, objective: &dyn Objective, progress: &mut dyn FnMut(&Progress) -> bool) -> Outcome;
}

/// OPT-015 and OPT-020: f = a1·f1 + a2·f2 + a3·f3 − a4·f4, with f1 the coverage (OPT-016),
/// f2 = (K − M)/K for M nodes on, f3 the mean power credit and f4 the mean tree cover of the
/// switched-on nodes. Each switched-on node inside a keep-out zone costs a1 + a2 + a3 + a4 + 1,
/// so one violation puts a layout below every feasible one.
pub struct WeightedCoverage<'a> {
    pub problem: Problem<'a>,
    pub a1: f64,
    pub a2: f64,
    /// Reward for power at the sites.
    pub a3: f64,
    /// Penalty for trees at the sites.
    pub a4: f64,
}

impl WeightedCoverage<'_> {
    /// Fitness lost per switched-on node in a keep-out zone.
    pub fn keepout_penalty(&self) -> f64 {
        self.a1 + self.a2 + self.a3 + self.a4 + 1.0
    }
}

impl Objective for WeightedCoverage<'_> {
    fn k(&self) -> usize {
        self.problem.spec().k
    }
    fn region(&self) -> BBox {
        self.problem.spec().region
    }
    fn fitness(&self, layout: &[Site]) -> f64 {
        let k = self.k() as f64;
        let on: Vec<&Site> = layout.iter().filter(|s| s.on).collect();
        let at = |s: &&Site| LonLat { lon: s.lon, lat: s.lat };
        let violations = on.iter().filter(|s| self.problem.in_keepout(at(s))).count();
        let (mut power, mut trees) = (0.0, 0.0);
        for s in &on {
            let info = self.problem.site(at(s));
            power += info.power;
            trees += info.trees;
        }
        let m = (on.len() as f64).max(1.0);
        self.a1 * self.problem.coverage(layout) + self.a2 * (k - on.len() as f64) / k + self.a3 * power / m - self.a4 * trees / m
            - self.keepout_penalty() * violations as f64
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bp_rf::{Beam, Surface};
    use bp_terrain::Dem;

    const C: LonLat = LonLat { lon: 0.0, lat: 51.0 };
    const R: f64 = 6_371_000.0;

    fn offset(east_m: f64, north_m: f64) -> LonLat {
        LonLat { lon: C.lon + (east_m / (R * C.lat.to_radians().cos())).to_degrees(), lat: C.lat + (north_m / R).to_degrees() }
    }
    fn dist_m(p: LonLat) -> f64 {
        let dx = (p.lon - C.lon).to_radians() * R * C.lat.to_radians().cos();
        let dy = (p.lat - C.lat).to_radians() * R;
        dx.hypot(dy)
    }
    fn square(half_m: f64) -> Polygon {
        vec![vec![offset(-half_m, -half_m), offset(half_m, -half_m), offset(half_m, half_m), offset(-half_m, half_m)]]
    }
    fn bbox(half_m: f64) -> BBox {
        let (sw, ne) = (offset(-half_m, -half_m), offset(half_m, half_m));
        BBox { west: sw.lon, south: sw.lat, east: ne.lon, north: ne.lat }
    }
    const RADIO: Radio = Radio { height_agl_m: 10.0, freq_mhz: 400.0, eirp_dbm: 40.0, beam: Beam::Omni };

    /// Flat ground: a threshold that one omni node meets out to `radius_m`.
    fn spec(dem: &Dem, aoi_half_m: f64, region_half_m: f64, radius_m: f64, k: usize, points: usize) -> Spec {
        let loss = bp_rf::path_loss_db(Surface::terrain(dem), C, RADIO.height_agl_m, offset(0.0, radius_m), 1.5, RADIO.freq_mhz);
        Spec {
            region: bbox(region_half_m),
            areas: vec![Area { id: "a".into(), name: "AoI".into(), polygons: vec![square(aoi_half_m)] }],
            keepouts: vec![],
            radio: RADIO,
            rx_height_m: 1.5,
            threshold_dbm: RADIO.eirp_dbm - loss,
            k,
            points_per_side: points,
            siting: Siting::default(),
            attenuation: bp_rf::Excess::default(),
        }
    }
    fn at_centre(on: bool) -> Vec<Site> {
        vec![Site { lon: C.lon, lat: C.lat, on }]
    }

    /// OPT-016: on flat ground, one omni node covers a disc of the expected radius (± one cell).
    #[test]
    fn coverage_radius() {
        let dem = Dem::default();
        let p = Problem::new(Surface::terrain(&dem), spec(&dem, 2000.0, 3000.0, 1200.0, 1, 40)).unwrap();
        let s = p.evaluate(&at_centre(true));
        let (sx, sy) = p.areas()[0].spacing_m;
        let covered = s.coverage * p.points().len() as f64;
        let radius = (covered * sx * sy / std::f64::consts::PI).sqrt();
        assert!((radius - 1200.0).abs() < sx.max(sy), "radius {radius:.0} m, cell {sx:.0} m");
        assert!(s.coverage_minus10 > s.coverage && s.coverage_plus10 < s.coverage);
        assert_eq!(p.evaluate(&at_centre(false)).coverage, 0.0);
    }

    /// A switched-on node in a keep-out zone scores below having no node at all.
    #[test]
    fn keepout_is_penalised() {
        let dem = Dem::default();
        let mut sp = spec(&dem, 1000.0, 2000.0, 1600.0, 1, 10);
        sp.keepouts = vec![square(100.0)];
        let obj = WeightedCoverage { problem: Problem::new(Surface::terrain(&dem), sp).unwrap(), a1: 0.9, a2: 0.1, a3: 0.0, a4: 0.0 };
        assert!(obj.fitness(&at_centre(true)) < obj.fitness(&at_centre(false)));
        assert_eq!(obj.problem.evaluate(&at_centre(true)).in_keepout, 1);
    }

    /// V-28 (OPT-014, OPT-015): flat ground and a square area. One node: the optimum is the
    /// centre, within one reception-point spacing. K = 3 and an area one node can cover: two nodes
    /// are switched off. The same seed gives the identical result (SIM-016).
    #[test]
    fn v28_pso_sanity() {
        let dem = Dem::default();
        let pso = Pso::default();
        let mut quiet = |_: &Progress| true;

        // The node reaches 1.2 km: past the sides (1 km) but not the corners (1.41 km).
        let p = Problem::new(Surface::terrain(&dem), spec(&dem, 1000.0, 2000.0, 1200.0, 1, 20)).unwrap();
        let (sx, sy) = p.areas()[0].spacing_m;
        let out = pso.optimise(&WeightedCoverage { problem: p, a1: 1.0, a2: 0.0, a3: 0.0, a4: 0.0 }, &mut quiet);
        let b = out.best[0];
        assert!(b.on);
        let d = dist_m(LonLat { lon: b.lon, lat: b.lat });
        assert!(d <= sx.max(sy), "best node {d:.0} m from the centre, spacing {sx:.0} m");

        // The node reaches 1.6 km: one node near the centre covers the whole area.
        let obj = WeightedCoverage { problem: Problem::new(Surface::terrain(&dem), spec(&dem, 1000.0, 1500.0, 1600.0, 3, 20)).unwrap(), a1: 0.9, a2: 0.1, a3: 0.0, a4: 0.0 };
        let out = pso.optimise(&obj, &mut quiet);
        let s = obj.problem.evaluate(&out.best);
        assert_eq!((s.nodes_on, s.coverage), (1, 1.0), "{s:?}");
        assert_eq!(pso.optimise(&obj, &mut quiet), out, "same seed, different result");
    }

    /// OPT-020: power at a site is rewarded and trees are penalised; a node on a roof stands on it
    /// and covers more.
    #[test]
    fn siting_power_trees_and_roofs() {
        let dem = Dem::default();
        let mut sp = spec(&dem, 1000.0, 2000.0, 900.0, 1, 20);
        let plain = Problem::new(Surface::terrain(&dem), sp.clone()).unwrap();
        sp.siting.power = vec![PowerSource { geom: Geom::Point(offset(0.0, 0.0)), credit: power_credit("substation") }];
        sp.siting.trees = vec![(square(50.0), tree_weight("wood"))];
        sp.siting.roofs = vec![(square(20.0), 30.0)];
        let sited = Problem::new(Surface::terrain(&dem), sp).unwrap();

        let info = sited.site(C);
        assert_eq!((info.roof_m, info.power, info.trees), (30.0, 1.0, 1.0));
        assert_eq!(sited.site(offset(0.0, 400.0)), SiteInfo::default(), "beyond the power reach, off the roof and out of the trees");
        let half = sited.site(offset(165.0, 0.0)).power;
        assert!((half - 0.5).abs() < 0.05, "credit halves between 30 and 300 m: {half}");

        assert!(sited.coverage(&at_centre(true)) > plain.coverage(&at_centre(true)), "the roof raises the antenna");
        let f = |problem, a3, a4| WeightedCoverage { problem, a1: 0.0, a2: 0.0, a3, a4 }.fitness(&at_centre(true));
        let p = || Problem::new(Surface::terrain(&dem), sited.spec().clone()).unwrap();
        assert_eq!(f(p(), 0.2, 0.0), 0.2, "power rewarded");
        assert_eq!(f(p(), 0.0, 0.3), -0.3, "trees penalised");
    }
}
