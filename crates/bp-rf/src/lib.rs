//! Quick propagation model (Planning fidelity, A25 coarse-to-fine): the fast backup to Sionna RT
//! and the engine behind live placement previews.
//!
//! Path loss = free space + single knife-edge diffraction at the dominant obstacle of the terrain
//! profile (ITU-R P.526 approximation), Earth curvature with k = 4/3. Pure: no I/O (A1, A2).

use bp_geo::{BBox, LonLat};
use bp_terrain::Dem;
use rayon::prelude::*;

const EARTH_R: f64 = 6_371_000.0;
const K_FACTOR: f64 = 4.0 / 3.0;
/// Profile samples per path (upper bound); paths shorter than this × 30 m use fewer.
const MAX_PROFILE: usize = 64;

/// Free-space path loss [dB], f in MHz, d in km.
pub fn fspl_db(f_mhz: f64, d_km: f64) -> f64 {
    32.44 + 20.0 * f_mhz.log10() + 20.0 * d_km.max(1e-6).log10()
}

/// Single knife-edge diffraction loss [dB] for parameter ν (ITU-R P.526 eq. 31); 0 for ν ≤ −0.78.
pub fn knife_edge_db(nu: f64) -> f64 {
    if nu <= -0.78 {
        0.0
    } else {
        6.9 + 20.0 * (((nu - 0.1).powi(2) + 1.0).sqrt() + nu - 0.1).log10()
    }
}

#[derive(Debug, Clone, Copy)]
pub enum Beam {
    Omni,
    /// Horizontal 3 dB beamwidth and boresight azimuth (clockwise from north), degrees.
    Sector { beamwidth_deg: f64, azimuth_deg: f64 },
}

#[derive(Debug, Clone, Copy)]
pub struct Emitter {
    pub at: LonLat,
    pub height_agl_m: f64,
    pub freq_mhz: f64,
    /// Transmit power plus antenna gain [dBm].
    pub eirp_dbm: f64,
    pub beam: Beam,
}

/// Horizontal pattern loss [dB] off boresight: 12 (Δ/θ3dB)², capped at 20 dB front-to-back.
pub fn pattern_loss_db(beam: Beam, bearing_deg: f64) -> f64 {
    match beam {
        Beam::Omni => 0.0,
        Beam::Sector { beamwidth_deg, azimuth_deg } => {
            let d = ((bearing_deg - azimuth_deg + 540.0) % 360.0) - 180.0;
            (12.0 * (d / beamwidth_deg).powi(2)).min(20.0)
        }
    }
}

/// A regular lon/lat raster over a box, cell (i, j) with j counted from the north edge.
#[derive(Debug, Clone, Copy)]
pub struct Raster {
    pub bbox: BBox,
    pub nx: usize,
    pub ny: usize,
}

impl Raster {
    /// Cells of about `cell_m`, at most `max_cells` along a side.
    pub fn over(bbox: BBox, cell_m: f64, max_cells: usize) -> Self {
        let (w, h) = bp_geo::extent::bbox_size_km(bbox);
        let n = |km: f64| ((km * 1000.0 / cell_m).round() as usize).clamp(2, max_cells);
        Self { bbox, nx: n(w), ny: n(h) }
    }
    pub fn centre(&self, i: usize, j: usize) -> LonLat {
        let b = self.bbox;
        LonLat {
            lon: b.west + (b.east - b.west) * (i as f64 + 0.5) / self.nx as f64,
            lat: b.north - (b.north - b.south) * (j as f64 + 0.5) / self.ny as f64,
        }
    }
    pub fn cell_size_m(&self) -> (f64, f64) {
        let (w, h) = bp_geo::extent::bbox_size_km(self.bbox);
        (w * 1000.0 / self.nx as f64, h * 1000.0 / self.ny as f64)
    }
}

/// Local metric offsets of `p` from `o` [m] (east, north), ellipsoid radii at `o`.
fn enu(o: LonLat, p: LonLat) -> (f64, f64) {
    let phi = o.lat.to_radians();
    let e2 = 6.694_379_990_141_316e-3;
    let w = (1.0 - e2 * phi.sin().powi(2)).sqrt();
    let m = 6_378_137.0 * (1.0 - e2) / w.powi(3);
    let n = 6_378_137.0 / w;
    ((p.lon - o.lon).to_radians() * n * phi.cos(), (p.lat - o.lat).to_radians() * m)
}

fn ground(dem: &Dem, p: LonLat) -> f64 {
    f64::from(dem.sample_extended(p).unwrap_or(0.0))
}

/// Path loss [dB] from `tx` to a receiver at `rx` (heights above ground).
pub fn path_loss_db(dem: &Dem, tx: LonLat, tx_h: f64, rx: LonLat, rx_h: f64, f_mhz: f64) -> f64 {
    let (dx, dy) = enu(tx, rx);
    let d = dx.hypot(dy).max(1.0);
    let zt = ground(dem, tx) + tx_h;
    let zr = ground(dem, rx) + rx_h;
    let lambda = 299.792_458 / f_mhz; // m
    let n = ((d / 30.0) as usize).clamp(2, MAX_PROFILE);
    let mut nu_max = f64::NEG_INFINITY;
    for k in 1..n {
        let t = k as f64 / n as f64;
        let p = LonLat { lon: tx.lon + (rx.lon - tx.lon) * t, lat: tx.lat + (rx.lat - tx.lat) * t };
        let (d1, d2) = (d * t, d * (1.0 - t));
        let bulge = d1 * d2 / (2.0 * K_FACTOR * EARTH_R);
        let los = zt + (zr - zt) * t;
        let h = ground(dem, p) + bulge - los;
        let nu = h * (2.0 * (d1 + d2) / (lambda * d1 * d2)).sqrt();
        nu_max = nu_max.max(nu);
    }
    fspl_db(f_mhz, d / 1000.0) + knife_edge_db(nu_max)
}

/// Received power [dBm] per raster cell from one emitter, receiver `rx_h` above ground, 0 dBi.
pub fn received(dem: &Dem, raster: &Raster, rx_h: f64, e: &Emitter) -> Vec<f32> {
    (0..raster.nx * raster.ny)
        .into_par_iter()
        .map(|c| {
            let p = raster.centre(c % raster.nx, c / raster.nx);
            let (dx, dy) = enu(e.at, p);
            let bearing = dx.atan2(dy).to_degrees().rem_euclid(360.0);
            let loss = path_loss_db(dem, e.at, e.height_agl_m, p, rx_h, e.freq_mhz) + pattern_loss_db(e.beam, bearing);
            (e.eirp_dbm - loss) as f32
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oracles() {
        // V-2: 60 MHz, 10 km free space = 88.0 dB (32.44 + 35.56 + 20).
        assert!((fspl_db(60.0, 10.0) - 88.0).abs() < 0.05);
        // ITU-R P.526: J(0) ≈ 6.0 dB; grazing obstacle costs ~6 dB.
        assert!((knife_edge_db(0.0) - 6.0).abs() < 0.1);
        assert_eq!(knife_edge_db(-1.0), 0.0);
        // Sector: −3 dB at half the beamwidth off boresight, capped at 20 dB behind.
        let s = Beam::Sector { beamwidth_deg: 60.0, azimuth_deg: 90.0 };
        assert!((pattern_loss_db(s, 120.0) - 3.0).abs() < 1e-9);
        assert_eq!(pattern_loss_db(s, 270.0), 20.0);
        // Flat (no) terrain and short range: path loss is free space.
        let dem = Dem::default();
        let tx = LonLat { lon: 0.0, lat: 51.0 };
        let rx = LonLat { lon: 0.0, lat: 51.01 }; // ~1.11 km north
        let l = path_loss_db(&dem, tx, 30.0, rx, 30.0, 900.0);
        assert!((l - fspl_db(900.0, 1.1121)).abs() < 0.2, "{l}");
    }
}
