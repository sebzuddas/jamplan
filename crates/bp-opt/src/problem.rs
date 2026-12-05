//! The placement problem and its coverage evaluation (OPT-016).

use crate::Site;
use crate::siting::{SiteField, SiteInfo, Siting};
use bp_geo::{BBox, LonLat};
use bp_rf::{Beam, Raster, Surface};
use rayon::prelude::*;
use serde::Serialize;

/// A polygon as rings of lon/lat: the outer ring first, then holes (even-odd rule).
pub type Polygon = Vec<Vec<LonLat>>;

fn ring_contains(ring: &[LonLat], p: LonLat) -> bool {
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

pub fn polygon_contains(poly: &[Vec<LonLat>], p: LonLat) -> bool {
    poly.iter().filter(|r| ring_contains(r, p)).count() % 2 == 1
}

/// An area of interest: coverage is measured on reception points inside it.
#[derive(Debug, Clone)]
pub struct Area {
    pub id: String,
    pub name: String,
    pub polygons: Vec<Polygon>,
}

/// The radio every candidate node carries (one link class, OPT-016).
#[derive(Debug, Clone, Copy)]
pub struct Radio {
    pub height_agl_m: f64,
    pub freq_mhz: f64,
    /// Transmit power plus antenna gain [dBm].
    pub eirp_dbm: f64,
    pub beam: Beam,
}

/// Everything that defines a placement problem.
#[derive(Debug, Clone)]
pub struct Spec {
    /// Where nodes may go (the site).
    pub region: BBox,
    pub areas: Vec<Area>,
    /// Where nodes may not go.
    pub keepouts: Vec<Polygon>,
    pub radio: Radio,
    pub rx_height_m: f64,
    /// A reception point is covered when the strongest node reaches it at or above this [dBm].
    pub threshold_dbm: f64,
    /// Maximum number of nodes K.
    pub k: usize,
    /// Reception points along the longer side of each area's bounding box.
    pub points_per_side: usize,
    /// Roofs, power and trees (OPT-020).
    pub siting: Siting,
    /// User-set excess loss on every path (VIEW-008); applied to the surface the problem uses.
    pub attenuation: bp_rf::Excess,
}

#[derive(Debug, Clone, Serialize)]
pub struct AreaInfo {
    pub id: String,
    pub name: String,
    pub points: usize,
    /// Reception-point spacing (east, north) [m].
    pub spacing_m: (f64, f64),
}

#[derive(Debug, Clone, Serialize)]
pub struct AreaScore {
    pub id: String,
    pub name: String,
    pub points: usize,
    pub coverage: f64,
    pub coverage_minus10: f64,
    pub coverage_plus10: f64,
}

/// Coverage of a layout: the fraction of reception points at or above the threshold, and at
/// threshold − 10 dB and + 10 dB (OPT-016), over all areas and per area (OPT-021).
#[derive(Debug, Clone, Serialize)]
pub struct Score {
    pub coverage: f64,
    pub coverage_minus10: f64,
    pub coverage_plus10: f64,
    pub per_area: Vec<AreaScore>,
    pub nodes_on: usize,
    /// Switched-on nodes inside a keep-out zone.
    pub in_keepout: usize,
}

pub struct Problem<'a> {
    surface: Surface<'a>,
    spec: Spec,
    points: Vec<LonLat>,
    /// Area index of each point.
    point_area: Vec<usize>,
    areas: Vec<AreaInfo>,
    field: SiteField,
}

impl<'a> Problem<'a> {
    /// Lay out the reception points: a regular grid over each area's bounding box, keeping the
    /// points inside the area.
    pub fn new(surface: Surface<'a>, spec: Spec) -> Result<Self, String> {
        let r = spec.region;
        if !(r.east > r.west && r.north > r.south) {
            return Err("the region is empty".into());
        }
        if spec.k == 0 {
            return Err("K must be at least 1".into());
        }
        if spec.points_per_side < 2 {
            return Err("at least 2 reception points per side are needed".into());
        }
        if spec.areas.is_empty() {
            return Err("no areas of interest: add one to measure coverage".into());
        }
        let (mut points, mut point_area, mut areas) = (Vec::new(), Vec::new(), Vec::new());
        for (a, area) in spec.areas.iter().enumerate() {
            let all = area.polygons.iter().flatten().flatten();
            let (mut w, mut s, mut e, mut n) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
            for p in all {
                (w, s, e, n) = (w.min(p.lon), s.min(p.lat), e.max(p.lon), n.max(p.lat));
            }
            if !(e > w && n > s) {
                return Err(format!("area “{}” has no extent", area.name));
            }
            let bbox = BBox { west: w, south: s, east: e, north: n };
            let (wk, hk) = bp_geo::extent::bbox_size_km(bbox);
            let raster = Raster::over(bbox, wk.max(hk) * 1000.0 / spec.points_per_side as f64, spec.points_per_side);
            let before = points.len();
            for j in 0..raster.ny {
                for i in 0..raster.nx {
                    let c = raster.centre(i, j);
                    if area.polygons.iter().any(|poly| polygon_contains(poly, c)) {
                        points.push(c);
                        point_area.push(a);
                    }
                }
            }
            let count = points.len() - before;
            if count == 0 {
                return Err(format!("area “{}” is too small for the reception grid", area.name));
            }
            areas.push(AreaInfo { id: area.id.clone(), name: area.name.clone(), points: count, spacing_m: raster.cell_size_m() });
        }
        if let Some(e) = spec.attenuation.problem() {
            return Err(e);
        }
        let field = SiteField::new(spec.region, &spec.siting);
        let surface = surface.with_excess(spec.attenuation);
        Ok(Self { surface, spec, points, point_area, areas, field })
    }

    pub fn spec(&self) -> &Spec {
        &self.spec
    }
    pub fn areas(&self) -> &[AreaInfo] {
        &self.areas
    }
    pub fn points(&self) -> &[LonLat] {
        &self.points
    }

    pub fn in_keepout(&self, p: LonLat) -> bool {
        self.spec.keepouts.iter().any(|k| polygon_contains(k, p))
    }

    /// What a site offers: roof height, power and trees.
    pub fn site(&self, p: LonLat) -> SiteInfo {
        self.field.at(p)
    }

    /// Received power [dBm] at `p` from a node at `tx` with its antenna `tx_h` above ground.
    fn rss(&self, tx: LonLat, tx_h: f64, p: LonLat) -> f64 {
        let r = &self.spec.radio;
        let loss = bp_rf::path_loss_db(self.surface, tx, tx_h, p, self.spec.rx_height_m, r.freq_mhz);
        let pattern = match r.beam {
            Beam::Omni => 0.0,
            beam => {
                // Bearing from the node, clockwise from north (local flat approximation).
                let dx = (p.lon - tx.lon) * tx.lat.to_radians().cos();
                let dy = p.lat - tx.lat;
                bp_rf::pattern_loss_db(beam, dx.atan2(dy).to_degrees().rem_euclid(360.0))
            }
        };
        r.eirp_dbm - loss - pattern
    }

    /// Strongest received power [dBm] per reception point from the switched-on nodes.
    fn best_rss(&self, layout: &[Site]) -> Vec<f64> {
        // A node on a building stands on its roof.
        let on: Vec<(LonLat, f64)> = layout
            .iter()
            .filter(|s| s.on)
            .map(|s| LonLat { lon: s.lon, lat: s.lat })
            .map(|tx| (tx, self.spec.radio.height_agl_m + self.field.at(tx).roof_m))
            .collect();
        self.points
            .par_iter()
            .map(|&p| on.iter().map(|&(tx, h)| self.rss(tx, h, p)).fold(f64::NEG_INFINITY, f64::max))
            .collect()
    }

    /// Fraction of reception points covered at the threshold (the fitness term f1).
    pub fn coverage(&self, layout: &[Site]) -> f64 {
        if !layout.iter().any(|s| s.on) {
            return 0.0;
        }
        let t = self.spec.threshold_dbm;
        self.best_rss(layout).iter().filter(|&&v| v >= t).count() as f64 / self.points.len() as f64
    }

    /// Full report for a layout.
    pub fn evaluate(&self, layout: &[Site]) -> Score {
        let rss = self.best_rss(layout);
        let t = self.spec.threshold_dbm;
        let frac = |idx: &mut dyn Iterator<Item = usize>, t: f64| {
            let (mut n, mut hit) = (0usize, 0usize);
            for i in idx {
                n += 1;
                hit += usize::from(rss[i] >= t);
            }
            if n == 0 { 0.0 } else { hit as f64 / n as f64 }
        };
        let all = |t: f64| frac(&mut (0..rss.len()), t);
        let per_area = self
            .areas
            .iter()
            .enumerate()
            .map(|(a, info)| {
                let of = |t: f64| frac(&mut (0..rss.len()).filter(|&i| self.point_area[i] == a), t);
                AreaScore {
                    id: info.id.clone(),
                    name: info.name.clone(),
                    points: info.points,
                    coverage: of(t),
                    coverage_minus10: of(t - 10.0),
                    coverage_plus10: of(t + 10.0),
                }
            })
            .collect();
        Score {
            coverage: all(t),
            coverage_minus10: all(t - 10.0),
            coverage_plus10: all(t + 10.0),
            per_area,
            nodes_on: layout.iter().filter(|s| s.on).count(),
            in_keepout: layout.iter().filter(|s| s.on && self.in_keepout(LonLat { lon: s.lon, lat: s.lat })).count(),
        }
    }
}
