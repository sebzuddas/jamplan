//! Quick propagation model (Planning fidelity, A25 coarse-to-fine): the fast backup to Sionna RT
//! and the engine behind live placement previews.
//!
//! Path loss = free space + single knife-edge diffraction at the dominant obstacle of the terrain
//! profile (ITU-R P.526 approximation), Earth curvature with k = 4/3. Pure: no I/O (A1, A2).

use bp_geo::{BBox, LonLat};
use bp_terrain::{Dem, Grid};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

const EARTH_R: f64 = 6_371_000.0;
const K_FACTOR: f64 = 4.0 / 3.0;
/// Profile samples per path (upper bound) over terrain only, and with buildings.
const MAX_PROFILE: usize = 64;
const MAX_PROFILE_BUILDINGS: usize = 768;

/// Excess path loss set by the user (VIEW-008): a flat loss plus a specific attenuation applied
/// over the path length. A quick sensitivity for weather and other unmodelled losses, not a
/// weather model. Zero by default, so stored settings without it load unchanged.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Excess {
    /// Flat loss on every path [dB], 0 to 40.
    #[serde(default)]
    pub flat_db: f64,
    /// Specific attenuation [dB/km] times the path length, 0 to 10.
    #[serde(default)]
    pub db_per_km: f64,
}

impl Excess {
    /// Excess loss [dB] over a path of `d_m` metres.
    pub fn loss_db(&self, d_m: f64) -> f64 {
        self.flat_db + self.db_per_km * d_m / 1000.0
    }
    pub fn is_zero(&self) -> bool {
        self.flat_db == 0.0 && self.db_per_km == 0.0
    }
    /// The reason the values are out of range, if they are.
    pub fn problem(&self) -> Option<String> {
        if !(0.0..=40.0).contains(&self.flat_db) {
            return Some(format!("flat excess loss {} dB must be 0 to 40 dB", self.flat_db));
        }
        if !(0.0..=10.0).contains(&self.db_per_km) {
            return Some(format!("specific attenuation {} dB/km must be 0 to 10 dB/km", self.db_per_km));
        }
        None
    }
    /// For model cards and run records.
    pub fn describe(&self) -> String {
        let (f, k) = (self.flat_db, self.db_per_km);
        let what = match (f != 0.0, k != 0.0) {
            (false, false) => return "none".into(),
            (true, false) => format!("{f} dB flat on every path"),
            (false, true) => format!("{k} dB/km over the path length"),
            (true, true) => format!("{f} dB flat + {k} dB/km over the path length"),
        };
        format!("{what} (user-set sensitivity, not a weather model)")
    }
}

/// Receiver height for a raster (VIEW-009): above the local surface (terrain or roof), or a level
/// slice above mean sea level (the DEM datum, EGM2008 orthometric), masked where the surface is
/// above the level.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RxHeight {
    Agl(f64),
    Amsl(f64),
}

/// The obstacle surface: terrain, plus building tops where buildings are rasterised, and the
/// user's excess loss applied on every path.
#[derive(Clone, Copy)]
pub struct Surface<'a> {
    pub dem: &'a Dem,
    /// Absolute building-top elevation [m] per cell, NaN where there is no building.
    pub buildings: Option<&'a Grid>,
    pub excess: Excess,
}

impl<'a> Surface<'a> {
    pub fn terrain(dem: &'a Dem) -> Surface<'a> {
        Surface { dem, buildings: None, excess: Excess::default() }
    }
    pub fn with_buildings(dem: &'a Dem, buildings: &'a Grid) -> Surface<'a> {
        Surface { dem, buildings: Some(buildings), excess: Excess::default() }
    }
    pub fn with_excess(self, excess: Excess) -> Self {
        Surface { excess, ..self }
    }
    fn ground(&self, p: LonLat) -> f64 {
        f64::from(self.dem.sample_extended(p).unwrap_or(0.0))
    }
    /// Height of the obstacle surface [m AMSL]: terrain, or a roof where a building stands.
    pub fn top(&self, p: LonLat) -> f64 {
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
    path_loss_amsl(surf, tx, tx_h, rx, surf.top(rx) + rx_h, f_mhz)
}

/// Path loss [dB] to a receiver at an absolute height `z_r` [m AMSL]. Includes the surface's
/// excess loss. The caller decides what a receiver below the surface means.
pub fn path_loss_amsl(surf: Surface, tx: LonLat, tx_h: f64, rx: LonLat, z_r: f64, f_mhz: f64) -> f64 {
    let (dx, dy) = enu(tx, rx);
    let d = dx.hypot(dy).max(1.0);
    let zt = surf.ground(tx) + tx_h;
    let lambda = 299.792_458 / f_mhz; // m
    let n = surf.samples(d);
    let mut nu_max = f64::NEG_INFINITY;
    for k in 1..n {
        let t = k as f64 / n as f64;
        let p = LonLat { lon: tx.lon + (rx.lon - tx.lon) * t, lat: tx.lat + (rx.lat - tx.lat) * t };
        let (d1, d2) = (d * t, d * (1.0 - t));
        let bulge = d1 * d2 / (2.0 * K_FACTOR * EARTH_R);
        let los = zt + (z_r - zt) * t;
        let h = surf.top(p) + bulge - los;
        let nu = h * (2.0 * (d1 + d2) / (lambda * d1 * d2)).sqrt();
        nu_max = nu_max.max(nu);
    }
    fspl_db(f_mhz, d / 1000.0) + knife_edge_db(nu_max) + surf.excess.loss_db(d)
}

/// Path loss [dB] from `tx` to the point `rx` at each absolute receiver height in `z_levels`
/// [m AMSL]. The profile is sampled once and reused for every level, so a whole vertical column
/// costs little more than one path. Equal to [`path_loss_amsl`] at each level.
pub fn loss_levels(surf: Surface, tx: LonLat, tx_h: f64, rx: LonLat, z_levels: &[f64], f_mhz: f64) -> Vec<f64> {
    let (dx, dy) = enu(tx, rx);
    let d = dx.hypot(dy).max(1.0);
    let zt = surf.ground(tx) + tx_h;
    let lambda = 299.792_458 / f_mhz;
    let n = surf.samples(d);
    // Per sample: t, obstacle height (surface + Earth bulge) and the Fresnel scale of ν.
    let samples: Vec<(f64, f64, f64)> = (1..n)
        .map(|k| {
            let t = k as f64 / n as f64;
            let p = LonLat { lon: tx.lon + (rx.lon - tx.lon) * t, lat: tx.lat + (rx.lat - tx.lat) * t };
            let (d1, d2) = (d * t, d * (1.0 - t));
            let bulge = d1 * d2 / (2.0 * K_FACTOR * EARTH_R);
            (t, surf.top(p) + bulge, (2.0 * (d1 + d2) / (lambda * d1 * d2)).sqrt())
        })
        .collect();
    let base = fspl_db(f_mhz, d / 1000.0) + surf.excess.loss_db(d);
    z_levels
        .iter()
        .map(|&z_r| {
            let nu_max = samples.iter().map(|&(t, obs, k)| (obs - (zt + (z_r - zt) * t)) * k).fold(f64::NEG_INFINITY, f64::max);
            base + knife_edge_db(nu_max)
        })
        .collect()
}

/// Horizontal distance [m] between two points, with the same local metric as the path loss.
pub fn distance_m(a: LonLat, b: LonLat) -> f64 {
    let (dx, dy) = enu(a, b);
    dx.hypot(dy)
}

/// Bearing from `from` to `to`, degrees clockwise from north (local flat approximation).
pub fn bearing_deg(from: LonLat, to: LonLat) -> f64 {
    let (dx, dy) = enu(from, to);
    dx.atan2(dy).to_degrees().rem_euclid(360.0)
}

/// Received power [dBm] per raster cell from one emitter, 0 dBi receiver at height `rx`. With
/// [`RxHeight::Amsl`], cells where the surface stands above the level are NaN (masked).
pub fn received(surf: Surface, raster: &Raster, rx: RxHeight, e: &Emitter) -> Vec<f32> {
    (0..raster.nx * raster.ny)
        .into_par_iter()
        .map(|c| {
            let p = raster.centre(c % raster.nx, c / raster.nx);
            let top = surf.top(p);
            let z_r = match rx {
                RxHeight::Agl(h) => top + h,
                RxHeight::Amsl(z) if z < top => return f32::NAN,
                RxHeight::Amsl(z) => z,
            };
            let loss = path_loss_amsl(surf, e.at, e.height_agl_m, p, z_r, e.freq_mhz) + pattern_loss_db(e.beam, bearing_deg(e.at, p));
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
        let blocked = path_loss_db(Surface::with_buildings(&dem, &b), tx, 10.0, rx, 10.0, 900.0);
        let clear = path_loss_db(Surface::terrain(&dem), tx, 10.0, rx, 10.0, 900.0);
        assert!(blocked - clear > 20.0, "building adds only {:.1} dB", blocked - clear);

        // A transmitter inside a footprint stands at terrain + its own height: the building
        // raster does not lift it, so a node on that 40 m roof needs the roof in its height.
        let surf = Surface::with_buildings(&dem, &b);
        let on_roof = path_loss_db(surf, mid, 40.0 + 2.0, rx, 1.5, 900.0);
        let at_ground = path_loss_db(surf, mid, 2.0, rx, 1.5, 900.0);
        assert!(at_ground - on_roof > 10.0, "roof gains only {:.1} dB", at_ground - on_roof);
    }

    fn constant_dem(h: f32) -> Dem {
        let g = Grid { west: -0.1, north: 51.1, dlon: 0.01, dlat: 0.01, nx: 20, ny: 20, data: vec![h; 400] };
        Dem { source: "test".into(), grids: vec![g] }
    }

    /// A DEM over the meridian 0 from 51.0 to 51.0 + `span` degrees whose cell centres fall on the
    /// 64 profile samples of a path along it; a single ridge of `h` metres at the mid sample.
    fn ridge_dem(span: f64, h: f32) -> Dem {
        let dlat = span / 64.0;
        let margin = 4;
        let ny = 65 + 2 * margin;
        let mut data = vec![0.0f32; 20 * ny];
        let j_mid = 32 + margin; // row whose centre is the sample t = 0.5
        data[j_mid * 20..(j_mid + 1) * 20].fill(h);
        let north = 51.0 + span + dlat / 2.0 + margin as f64 * dlat;
        Dem { source: "ridge".into(), grids: vec![Grid { west: -0.01, north, dlon: 0.001, dlat, nx: 20, ny, data }] }
    }

    #[test]
    fn v45_excess_loss() {
        let dem = Dem::default();
        let flat = Surface::terrain(&dem);
        let bbox = BBox { west: -0.02, south: 50.98, east: 0.02, north: 51.02 };
        let raster = Raster::over(bbox, 200.0, 50);
        let e = Emitter { at: LonLat { lon: 0.0, lat: 51.0 }, height_agl_m: 10.0, freq_mhz: 900.0, eirp_dbm: 40.0, beam: Beam::Omni };
        let base = received(flat, &raster, RxHeight::Agl(1.5), &e);
        let lossy = received(flat.with_excess(Excess { flat_db: 20.0, db_per_km: 0.0 }), &raster, RxHeight::Agl(1.5), &e);
        for (a, b) in base.iter().zip(&lossy) {
            assert!((a - b - 20.0).abs() < 1e-3, "flat 20 dB gave {}", a - b);
        }
        // 2 dB/km: the cell 3 km from the transmitter is 6 dB lower.
        let rx = LonLat { lon: 0.0, lat: 51.0 + 3000.0 / 111_250.0 };
        let (dx, dy) = enu(e.at, rx);
        assert!((dx.hypot(dy) - 3000.0).abs() < 5.0);
        let per_km = flat.with_excess(Excess { flat_db: 0.0, db_per_km: 2.0 });
        let extra = path_loss_db(per_km, e.at, 10.0, rx, 1.5, 900.0) - path_loss_db(flat, e.at, 10.0, rx, 1.5, 900.0);
        assert!((extra - 2.0 * dx.hypot(dy) / 1000.0).abs() < 1e-9 && (extra - 6.0).abs() < 0.01, "{extra}");
        assert!(Excess { flat_db: 41.0, db_per_km: 0.0 }.problem().is_some());
        assert!(Excess { flat_db: 0.0, db_per_km: 10.5 }.problem().is_some());
        assert!(Excess::default().problem().is_none() && Excess::default().is_zero());
    }

    #[test]
    fn v46_receiver_clears_ridge_at_predicted_height() {
        // A 100 m ridge half-way along a ~2 km path, transmitter 10 m above flat ground.
        let span = 0.018;
        let dem = ridge_dem(span, 100.0);
        let surf = Surface::terrain(&dem);
        let tx = LonLat { lon: 0.0, lat: 51.0 };
        let rx = LonLat { lon: 0.0, lat: 51.0 + span };
        let (dx, dy) = enu(tx, rx);
        let d = dx.hypot(dy);
        assert_eq!(surf.samples(d), 64);
        let lambda = 299.792_458 / 900.0;
        let half = d / 2.0;
        let bulge = half * half / (2.0 * K_FACTOR * EARTH_R);
        let k = (2.0 * d / (lambda * half * half)).sqrt();
        // Knife-edge loss vanishes at ν = −0.78: (H + bulge − (zt + zr)/2)·k = −0.78.
        let zt = 10.0;
        let zr_clear = 2.0 * (100.0 + bulge + 0.78 / k) - zt;
        let free = fspl_db(900.0, d / 1000.0);
        let above = path_loss_db(surf, tx, zt, rx, zr_clear + 0.5, 900.0);
        let below = path_loss_db(surf, tx, zt, rx, zr_clear - 0.5, 900.0);
        assert!((above - free).abs() < 1e-9, "still {:.3} dB of diffraction above the clearance height", above - free);
        assert!(below - free > 0.05, "no diffraction just below the clearance height");
        // Well below, the ridge costs a lot.
        assert!(path_loss_db(surf, tx, zt, rx, 1.5, 900.0) - free > 20.0);

        // AMSL slices: below the surface masked; above it equal to the AGL receiver.
        let hill = constant_dem(100.0);
        let s = Surface::terrain(&hill);
        let bbox = BBox { west: -0.02, south: 50.98, east: 0.02, north: 51.02 };
        let raster = Raster::over(bbox, 400.0, 20);
        let e = Emitter { at: LonLat { lon: 0.0, lat: 51.0 }, height_agl_m: 10.0, freq_mhz: 900.0, eirp_dbm: 40.0, beam: Beam::Omni };
        assert!(received(s, &raster, RxHeight::Amsl(50.0), &e).iter().all(|v| v.is_nan()));
        let amsl = received(s, &raster, RxHeight::Amsl(150.0), &e);
        let agl = received(s, &raster, RxHeight::Agl(50.0), &e);
        assert_eq!(amsl, agl);
    }

    #[test]
    fn loss_levels_match_single_paths() {
        let dem = ridge_dem(0.018, 100.0);
        let surf = Surface::terrain(&dem).with_excess(Excess { flat_db: 3.0, db_per_km: 1.0 });
        let tx = LonLat { lon: 0.0, lat: 51.0 };
        let rx = LonLat { lon: 0.0, lat: 51.018 };
        let levels: Vec<f64> = (0..40).map(|i| i as f64 * 10.0).collect();
        let column = loss_levels(surf, tx, 10.0, rx, &levels, 900.0);
        for (z, l) in levels.iter().zip(&column) {
            assert!((l - path_loss_amsl(surf, tx, 10.0, rx, *z, 900.0)).abs() < 1e-9, "level {z} m");
        }
    }

    /// VIEW-009 budget: one Z level over 5 km × 5 km at 20 m cells (250 × 250) with 4 emitters,
    /// terrain only and with a 5 m building raster. Run with
    /// `cargo test -p bp-rf --release -- --ignored --nocapture timing`.
    #[test]
    #[ignore]
    fn timing_one_level_5km() {
        let bbox = BBox { west: 0.0, south: 51.0, east: 0.0715, north: 51.045 };
        let (nx, ny) = (240, 165); // ~30 m cells
        let (dlon, dlat) = ((bbox.east - bbox.west) / nx as f64, (bbox.north - bbox.south) / ny as f64);
        let data = (0..nx * ny).map(|c| 50.0 + 40.0 * ((c % nx) as f32 / 17.0).sin() * ((c / nx) as f32 / 23.0).cos()).collect();
        let dem = Dem { source: "hills".into(), grids: vec![Grid { west: bbox.west, north: bbox.north, dlon, dlat, nx, ny, data }] };
        let fp: Vec<_> = (0..400)
            .map(|k| {
                let c = LonLat { lon: bbox.west + 0.0715 * ((k * 37) % 100) as f64 / 100.0, lat: bbox.south + 0.045 * ((k * 61) % 100) as f64 / 100.0 };
                let d = 0.0001;
                (vec![vec![
                    LonLat { lon: c.lon - d, lat: c.lat - d }, LonLat { lon: c.lon + d, lat: c.lat - d },
                    LonLat { lon: c.lon + d, lat: c.lat + d }, LonLat { lon: c.lon - d, lat: c.lat + d },
                ]], 12.0)
            })
            .collect();
        let b = rasterize_buildings(&dem, bbox, 5.0, &fp);
        let raster = Raster::over(bbox, 20.0, 400);
        let emitters: Vec<Emitter> = (0..4)
            .map(|k| Emitter {
                at: LonLat { lon: bbox.west + 0.015 + 0.012 * k as f64, lat: bbox.south + 0.01 + 0.008 * k as f64 },
                height_agl_m: 10.0, freq_mhz: 900.0, eirp_dbm: 40.0, beam: Beam::Omni,
            })
            .collect();
        for (name, surf) in [("terrain", Surface::terrain(&dem)), ("terrain + buildings", Surface::with_buildings(&dem, &b))] {
            let t0 = std::time::Instant::now();
            for e in &emitters {
                std::hint::black_box(received(surf, &raster, RxHeight::Agl(100.0), e));
            }
            println!("{name}: {} × {} cells, 4 emitters: {:.3} s per level", raster.nx, raster.ny, t0.elapsed().as_secs_f64());
        }
    }
}
