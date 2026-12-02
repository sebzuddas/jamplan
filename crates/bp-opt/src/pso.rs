//! Particle swarm optimiser (OPT-014; method after Barretto and Silva 2026).
//!
//! Each particle holds, per candidate node, three reals in [0, 1]: the position across and up the
//! region, and an on/off value switched on at 0.5 or above. Inertia falls linearly from `w_max` to
//! `w_min`. Velocities are capped at `v_max` per step; a particle that leaves [0, 1] is put back
//! on the edge with that velocity component zeroed. Particles are evaluated in parallel, but every
//! random number is drawn serially from one seeded generator, so the same seed gives the same
//! result for any number of threads (SIM-016).

use crate::{Objective, Optimiser, Outcome, Progress, Site};
use bp_geo::BBox;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pso {
    pub swarm: usize,
    pub iterations: usize,
    pub w_max: f64,
    pub w_min: f64,
    pub c1: f64,
    pub c2: f64,
    /// Largest step per iteration, as a fraction of the region.
    pub v_max: f64,
    pub seed: u64,
}

impl Default for Pso {
    /// Defaults from the plan (open item O1): w 0.9 to 0.4, c1 = c2 = 1.05.
    fn default() -> Self {
        Self { swarm: 30, iterations: 100, w_max: 0.9, w_min: 0.4, c1: 1.05, c2: 1.05, v_max: 0.2, seed: 1 }
    }
}

impl Pso {
    /// Every invalid setting, stated. Empty means valid.
    pub fn problems(&self) -> Vec<String> {
        let mut p = Vec::new();
        if !(2..=500).contains(&self.swarm) {
            p.push(format!("swarm size {} must be 2 to 500", self.swarm));
        }
        if !(1..=5000).contains(&self.iterations) {
            p.push(format!("iterations {} must be 1 to 5000", self.iterations));
        }
        if !(0.0..=1.5).contains(&self.w_min) || !(self.w_min..=1.5).contains(&self.w_max) {
            p.push(format!("inertia must satisfy 0 ≤ w_min ({}) ≤ w_max ({}) ≤ 1.5", self.w_min, self.w_max));
        }
        if !(0.0..=4.0).contains(&self.c1) || !(0.0..=4.0).contains(&self.c2) {
            p.push(format!("c1 ({}) and c2 ({}) must be 0 to 4", self.c1, self.c2));
        }
        if !(self.v_max > 0.0 && self.v_max <= 1.0) {
            p.push(format!("v_max {} must be above 0 and at most 1", self.v_max));
        }
        p
    }
}

/// SplitMix64: small, fast and fully specified, so seeds reproduce on every platform.
struct Rng(u64);

impl Rng {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    /// Uniform in [0, 1).
    fn unit(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }
}

fn decode(x: &[f64], r: BBox) -> Vec<Site> {
    x.chunks_exact(3)
        .map(|c| Site { lon: r.west + c[0] * (r.east - r.west), lat: r.south + c[1] * (r.north - r.south), on: c[2] >= 0.5 })
        .collect()
}

/// Index of the first maximum.
fn argmax(f: &[f64]) -> usize {
    (1..f.len()).fold(0, |b, i| if f[i] > f[b] { i } else { b })
}

impl Optimiser for Pso {
    fn optimise(&self, objective: &dyn Objective, progress: &mut dyn FnMut(&Progress) -> bool) -> Outcome {
        let (k, region) = (objective.k(), objective.region());
        let (n, d) = (self.swarm.max(1), 3 * k);
        let mut rng = Rng(self.seed);
        let mut x: Vec<Vec<f64>> = (0..n).map(|_| (0..d).map(|_| rng.unit()).collect()).collect();
        let mut v: Vec<Vec<f64>> = (0..n).map(|_| (0..d).map(|_| (2.0 * rng.unit() - 1.0) * self.v_max).collect()).collect();
        let eval = |xs: &[Vec<f64>]| -> Vec<f64> { xs.par_iter().map(|x| objective.fitness(&decode(x, region))).collect() };

        let mut pbest = x.clone();
        let mut pbest_f = eval(&x);
        let g = argmax(&pbest_f);
        let (mut gbest, mut gbest_f) = (pbest[g].clone(), pbest_f[g]);
        let mut best = decode(&gbest, region);
        let outcome = |best: &[Site], f: f64, iterations: usize, cancelled: bool| Outcome { best: best.to_vec(), best_fitness: f, iterations, cancelled };
        if !progress(&Progress { iter: 0, iterations: self.iterations, best_fitness: gbest_f, best: &best, improved: true }) {
            return outcome(&best, gbest_f, 0, true);
        }

        for t in 0..self.iterations {
            let w = self.w_max - (self.w_max - self.w_min) * t as f64 / self.iterations.saturating_sub(1).max(1) as f64;
            for i in 0..n {
                for j in 0..d {
                    let (r1, r2) = (rng.unit(), rng.unit());
                    let vel = (w * v[i][j] + self.c1 * r1 * (pbest[i][j] - x[i][j]) + self.c2 * r2 * (gbest[j] - x[i][j]))
                        .clamp(-self.v_max, self.v_max);
                    let pos = x[i][j] + vel;
                    if (0.0..=1.0).contains(&pos) {
                        (x[i][j], v[i][j]) = (pos, vel);
                    } else {
                        (x[i][j], v[i][j]) = (pos.clamp(0.0, 1.0), 0.0);
                    }
                }
            }
            let f = eval(&x);
            for i in 0..n {
                if f[i] > pbest_f[i] {
                    pbest_f[i] = f[i];
                    pbest[i].clone_from(&x[i]);
                }
            }
            let g = argmax(&pbest_f);
            let improved = pbest_f[g] > gbest_f;
            if improved {
                (gbest, gbest_f) = (pbest[g].clone(), pbest_f[g]);
                best = decode(&gbest, region);
            }
            if !progress(&Progress { iter: t + 1, iterations: self.iterations, best_fitness: gbest_f, best: &best, improved }) {
                return outcome(&best, gbest_f, t + 1, true);
            }
        }
        outcome(&best, gbest_f, self.iterations, false)
    }
}
