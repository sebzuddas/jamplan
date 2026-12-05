//! Quick propagation model (Planning fidelity, A25 coarse-to-fine): the fast backup to Sionna RT
//! and the engine behind live placement previews.
//!
//! Path loss = free space + single knife-edge diffraction at the dominant obstacle of the terrain
//! profile (ITU-R P.526 approximation), Earth curvature with k = 4/3. Pure: no I/O (A1, A2).

use bp_geo::{BBox, LonLat};
use bp_terrain::{Dem, Grid};
use rayon::prelude::*;

const EARTH_R: f64 = 6_371_000.0;
const K_FACTOR: f64 = 4.0 / 3.0;
/// Profile samples per path (upper bound) over terrain only, and with buildings.
const MAX_PROFILE: usize = 64;
const MAX_PROFILE_BUILDINGS: usize = 768;

/// The obstacle surface: terrain, plus building tops where buildings are rasterised.
#[derive(Clone, Copy)]
pub struct Surface<'a> {
    pub dem: &'a Dem,
    /// Absolute building-top elevation [m] per cell, NaN where there is no building.
    pub buildings: Option<&'a Grid>,
}

impl Surface<'_> {
    pub fn terrain(dem: &Dem) -> Surface<'_> {
        Surface { dem, buildings: None }
    }
    fn ground(&self, p: LonLat) -> f64 {
        f64::from(self.dem.sample_extended(p).unwrap_or(0.0))
    }
    fn top(&self, p: LonLat) -> f64 {
        let g = self.ground(p);
        match self.buildings.and_then(|b| b.cell(p)) {
            Some(t) => g.max(f64::from(t)),
            None => g,
        }
    }
    /// Profile step [m]: fine enough to catch buildings when they are present.
    fn samples(&self, d: f64) -> usize {
        match self.buildings {
            Some(b) => ((d / b.resolution_m().0.max(1.0)) as usize).clamp(2, MAX_PROFILE_BUILDINGS),
            None => ((d / 30.0) as usize).clamp(2, MAX_PROFILE),
        }
    }
}

/// Rasterise building footprints (outer ring first, then holes; lon/lat) with heights [m] into
/// absolute top elevations. The base is the lowest terrain under the footprint: the GLO-30 DSM
/// already contains buildings smoothed to 30 m, so a building only adds where it stands above
/// that surface (no double counting).
pub fn rasterize_buildings(dem: &Dem, bbox: BBox, cell_m: f64, footprints: &[(Vec<Vec<LonLat>>, f64)]) -> Grid {
    let raster = Raster::over(bbox, cell_m, 4000);
    let (nx, ny) = (raster.nx, raster.ny);
    let dlon = (bbox.east - bbox.west) / nx as f64;
    let dlat = (bbox.north - bbox.south) / ny as f64;
    let mut data = vec![f32::NAN; nx * ny];
    for (rings, height) in footprints {
        let Some(outer) = rings.first() else { continue };
        if outer.len() < 3 || height.is_nan() || *height <= 0.0 {
            continue;
        }
        let base = outer.iter().map(|p| dem.sample_extended(*p).unwrap_or(0.0)).fold(f32::INFINITY, f32::min);
        let top = base + *height as f32;
        let (mut w, mut s, mut e, mut n) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for p in outer {
            (w, s, e, n) = (w.min(p.lon), s.min(p.lat), e.max(p.lon), n.max(p.lat));
        }
        let i0 = (((w - bbox.west) / dlon).floor().max(0.0) as usize).min(nx);
        let i1 = (((e - bbox.west) / dlon).ceil().max(0.0) as usize).min(nx);
        let j0 = (((bbox.north - n) / dlat).floor().max(0.0) as usize).min(ny);
        let j1 = (((bbox.north - s) / dlat).ceil().max(0.0) as usize).min(ny);
        for j in j0..j1 {
            for i in i0..i1 {
                let c = LonLat { lon: bbox.west + (i as f64 + 0.5) * dlon, lat: bbox.north - (j as f64 + 0.5) * dlat };
                // Even-odd over all rings: holes (courtyards) stay open.
                if rings.iter().filter(|r| inside(r, c)).count() % 2 == 1 {
                    let v = &mut data[j * nx + i];
                    *v = if v.is_nan() { top } else { v.max(top) };
                }
            }
        }
    }
    Grid { west: bbox.west, north: bbox.north, dlon, dlat, nx, ny, data }
}

fn inside(ring: &[LonLat], p: LonLat) -> bool {
    let mut c = false;
    let n = ring.len();
    for k in 0..n {
        let (a, b) = (ring[k], ring[(k + n - 1) % n]);
        if (a.lat > p.lat) != (b.lat > p.lat) && p.lon < (b.lon - a.lon) * (p.lat - a.lat) / (b.lat - a.lat) + a.lon {
            c = !c;
        }
    }
    c
}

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
    /// Antenna height above the terrain [m], including any structure the node stands on.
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

/// Path loss [dB] from `tx` to a receiver at `rx`. The transmitter is `tx_h` above the terrain:
/// a node on a roof carries the roof in `tx_h` (its mount height), so it is not lifted again by
/// the building raster. The receiver is `rx_h` above the surface (on a roof inside a footprint).
pub fn path_loss_db(surf: Surface, tx: LonLat, tx_h: f64, rx: LonLat, rx_h: f64, f_mhz: f64) -> f64 {
    let (dx, dy) = enu(tx, rx);
    let d = dx.hypot(dy).max(1.0);
    let zt = surf.ground(tx) + tx_h;
    let zr = surf.top(rx) + rx_h;
    let lambda = 299.792_458 / f_mhz; // m
    let n = surf.samples(d);
    let mut nu_max = f64::NEG_INFINITY;
    for k in 1..n {
        let t = k as f64 / n as f64;
        let p = LonLat { lon: tx.lon + (rx.lon - tx.lon) * t, lat: tx.lat + (rx.lat - tx.lat) * t };
        let (d1, d2) = (d * t, d * (1.0 - t));
        let bulge = d1 * d2 / (2.0 * K_FACTOR * EARTH_R);
        let los = zt + (zr - zt) * t;
        let h = surf.top(p) + bulge - los;
        let nu = h * (2.0 * (d1 + d2) / (lambda * d1 * d2)).sqrt();
        nu_max = nu_max.max(nu);
    }
    fspl_db(f_mhz, d / 1000.0) + knife_edge_db(nu_max)
}

/// Received power [dBm] per raster cell from one emitter, receiver `rx_h` above the surface, 0 dBi.
pub fn received(surf: Surface, raster: &Raster, rx_h: f64, e: &Emitter) -> Vec<f32> {
    (0..raster.nx * raster.ny)
        .into_par_iter()
        .map(|c| {
            let p = raster.centre(c % raster.nx, c / raster.nx);
            let (dx, dy) = enu(e.at, p);
            let bearing = dx.atan2(dy).to_degrees().rem_euclid(360.0);
            let loss = path_loss_db(surf, e.at, e.height_agl_m, p, rx_h, e.freq_mhz) + pattern_loss_db(e.beam, bearing);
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
        let l = path_loss_db(Surface::terrain(&dem), tx, 30.0, rx, 30.0, 900.0);
        assert!((l - fspl_db(900.0, 1.1121)).abs() < 0.2, "{l}");

        // A 40 m building half-way between two 10 m antennas blocks the path: roughly
        // 20+ dB of diffraction loss on top of free space.
        let mid = LonLat { lon: 0.0, lat: 51.005 };
        let d = 0.0002;
        let fp = vec![(vec![vec![
            LonLat { lon: mid.lon - d, lat: mid.lat - d }, LonLat { lon: mid.lon + d, lat: mid.lat - d },
            LonLat { lon: mid.lon + d, lat: mid.lat + d }, LonLat { lon: mid.lon - d, lat: mid.lat + d },
        ]], 40.0)];
        let bbox = BBox { west: -0.01, south: 50.99, east: 0.01, north: 51.02 };
        let b = rasterize_buildings(&dem, bbox, 5.0, &fp);
        let blocked = path_loss_db(Surface { dem: &dem, buildings: Some(&b) }, tx, 10.0, rx, 10.0, 900.0);
        let clear = path_loss_db(Surface::terrain(&dem), tx, 10.0, rx, 10.0, 900.0);
        assert!(blocked - clear > 20.0, "building adds only {:.1} dB", blocked - clear);

        // A transmitter inside a footprint stands at terrain + its own height: the building
        // raster does not lift it, so a node on that 40 m roof needs the roof in its height.
        let surf = Surface { dem: &dem, buildings: Some(&b) };
        let on_roof = path_loss_db(surf, mid, 40.0 + 2.0, rx, 1.5, 900.0);
        let at_ground = path_loss_db(surf, mid, 2.0, rx, 1.5, 900.0);
        assert!(at_ground - on_roof > 10.0, "roof gains only {:.1} dB", at_ground - on_roof);
    }
}
