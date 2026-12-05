//! Site quality for placement (OPT-020): where a node can get power, how high it can go, and
//! whether trees surround it.
//!
//! The features are rasterised once over the region (about 10 m cells) into three fields:
//! - **roof height** [m]: the tallest building under the cell. A node there stands on the roof,
//!   so its antenna height is the radio height plus the roof (this raises coverage physically).
//! - **power** in [0, 1]: credit of the best power source nearby. Full credit within `near_m`
//!   (inside a feature counts as 0 m), falling linearly to 0 at `reach_m`. Buildings are assumed
//!   to have mains (`building_power`) and only reach `near_m` + 20 m.
//! - **trees** in [0, 1]: the weight of the densest tree cover under the cell.
//!
//! Credits and weights are generic defaults, labelled as such on the model card.

use crate::problem::{Polygon, polygon_contains};
use bp_geo::{BBox, LonLat};
use serde::Serialize;

const R: f64 = 6_371_000.0;
const MAX_CELLS: usize = 600;

/// Shape of a power feature.
#[derive(Debug, Clone)]
pub enum Geom {
    Point(LonLat),
    Line(Vec<LonLat>),
    Area(Polygon),
}

/// A power source: a feature and its credit in [0, 1].
#[derive(Debug, Clone)]
pub struct PowerSource {
    pub geom: Geom,
    pub credit: f64,
}

/// Generic credit of an OSM `power` tag value for powering a node.
pub fn power_credit(tag: &str) -> f64 {
    match tag {
        "substation" | "plant" | "generator" => 1.0,
        "transformer" | "switch" => 0.9,
        "minor_line" | "pole" => 0.6,
        "cable" => 0.5,
        "line" => 0.3,
        "tower" | "portal" => 0.2,
        _ => 0.4,
    }
}

/// Generic weight of a vegetation class as an obstruction around a node.
pub fn tree_weight(class: &str) -> f64 {
    match class {
        "wood" | "forest" => 1.0,
        "tree_row" | "tree" => 0.6,
        "scrub" | "heath" => 0.3,
        _ => 0.0,
    }
}

/// Siting features and settings.
#[derive(Debug, Clone)]
pub struct Siting {
    /// Building footprints with their height [m].
    pub roofs: Vec<(Polygon, f64)>,
    pub power: Vec<PowerSource>,
    /// Tree areas with their weight in [0, 1].
    pub trees: Vec<(Polygon, f64)>,
    /// Power credit of a building (mains inferred).
    pub building_power: f64,
    /// Full power credit within this distance [m].
    pub near_m: f64,
    /// No power credit beyond this distance [m].
    pub reach_m: f64,
    /// A node on a building stands on its roof.
    pub use_roofs: bool,
    /// Field cell size [m] (coarsened to at most 600 cells a side).
    pub cell_m: f64,
}

impl Default for Siting {
    fn default() -> Self {
        Self { roofs: vec![], power: vec![], trees: vec![], building_power: 0.7, near_m: 30.0, reach_m: 300.0, use_roofs: true, cell_m: 10.0 }
    }
}

/// What a site offers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
pub struct SiteInfo {
    /// Roof height under the site [m]; 0 off buildings or when roofs are not used.
    pub roof_m: f64,
    pub power: f64,
    pub trees: f64,
}

/// The rasterised fields over the region.
pub struct SiteField {
    origin: LonLat,
    cos: f64,
    cell: f64,
    nx: usize,
    ny: usize,
    roof: Vec<f32>,
    power: Vec<f32>,
    trees: Vec<f32>,
    use_roofs: bool,
}

impl SiteField {
    pub fn new(region: BBox, s: &Siting) -> Self {
        let origin = LonLat { lon: region.west, lat: region.south };
        let cos = ((region.south + region.north) / 2.0).to_radians().cos();
        let (w, h) = ((region.east - region.west).to_radians() * R * cos, (region.north - region.south).to_radians() * R);
        let cell = s.cell_m.max(1.0).max(w.max(h) / MAX_CELLS as f64);
        let (nx, ny) = (((w / cell).ceil() as usize).max(1), ((h / cell).ceil() as usize).max(1));
        let mut f = Self { origin, cos, cell, nx, ny, roof: vec![0.0; nx * ny], power: vec![0.0; nx * ny], trees: vec![0.0; nx * ny], use_roofs: s.use_roofs };

        for (poly, height) in &s.roofs {
            f.paint_area(poly, 0.0, |_| *height, Layer::Roof);
            if s.building_power > 0.0 {
                let reach = s.near_m + 20.0;
                f.paint_area(poly, reach, |d| s.building_power * ramp(d, s.near_m, reach), Layer::Power);
            }
        }
        for p in &s.power {
            let credit = |d: f64| p.credit * ramp(d, s.near_m, s.reach_m);
            match &p.geom {
                Geom::Area(poly) => f.paint_area(poly, s.reach_m, credit, Layer::Power),
                Geom::Line(line) => f.paint_line(line, s.reach_m, credit),
                Geom::Point(at) => f.paint_line(std::slice::from_ref(at), s.reach_m, credit),
            }
        }
        for (poly, weight) in &s.trees {
            f.paint_area(poly, 0.0, |_| *weight, Layer::Trees);
        }
        f
    }

    fn xy(&self, p: LonLat) -> (f64, f64) {
        ((p.lon - self.origin.lon).to_radians() * R * self.cos, (p.lat - self.origin.lat).to_radians() * R)
    }
    fn centre(&self, i: usize, j: usize) -> (f64, f64) {
        ((i as f64 + 0.5) * self.cell, (j as f64 + 0.5) * self.cell)
    }
    fn lonlat(&self, (x, y): (f64, f64)) -> LonLat {
        LonLat { lon: self.origin.lon + (x / (R * self.cos)).to_degrees(), lat: self.origin.lat + (y / R).to_degrees() }
    }
    /// Cells whose centres fall in a metric box.
    fn cells(&self, (x0, y0): (f64, f64), (x1, y1): (f64, f64)) -> Vec<(usize, usize)> {
        let to = |v: f64, n: usize| ((v / self.cell - 0.5).max(0.0) as usize).min(n);
        let (i0, i1) = (to(x0, self.nx), (to(x1, self.nx) + 1).min(self.nx));
        let (j0, j1) = (to(y0, self.ny), (to(y1, self.ny) + 1).min(self.ny));
        (j0..j1).flat_map(|j| (i0..i1).map(move |i| (i, j))).collect()
    }
    fn bounds(&self, pts: impl Iterator<Item = LonLat>, pad: f64) -> ((f64, f64), (f64, f64)) {
        let (mut lo, mut hi) = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
        for p in pts {
            let (x, y) = self.xy(p);
            lo = (lo.0.min(x), lo.1.min(y));
            hi = (hi.0.max(x), hi.1.max(y));
        }
        ((lo.0 - pad, lo.1 - pad), (hi.0 + pad, hi.1 + pad))
    }
    fn raise(&mut self, layer: Layer, k: usize, v: f64) {
        let cell = match layer {
            Layer::Roof => &mut self.roof[k],
            Layer::Power => &mut self.power[k],
            Layer::Trees => &mut self.trees[k],
        };
        *cell = cell.max(v as f32);
    }

    /// Raise cells within `pad` metres of a polygon (inside counts as 0 m) to `value(distance)`.
    fn paint_area(&mut self, poly: &Polygon, pad: f64, value: impl Fn(f64) -> f64, layer: Layer) {
        let Some(outer) = poly.first().filter(|r| r.len() >= 3) else { return };
        let (lo, hi) = self.bounds(outer.iter().copied(), pad);
        let rings: Vec<Vec<(f64, f64)>> = poly.iter().map(|r| r.iter().map(|&p| self.xy(p)).collect()).collect();
        for (i, j) in self.cells(lo, hi) {
            let c = self.centre(i, j);
            let d = if polygon_contains(poly, self.lonlat(c)) { 0.0 } else if pad > 0.0 { rings.iter().map(|r| dist_closed(r, c)).fold(f64::MAX, f64::min) } else { continue };
            if d <= pad {
                self.raise(layer, j * self.nx + i, value(d));
            }
        }
    }

    /// Raise power cells within `pad` metres of a polyline (or a single point).
    fn paint_line(&mut self, line: &[LonLat], pad: f64, value: impl Fn(f64) -> f64) {
        if line.is_empty() {
            return;
        }
        let (lo, hi) = self.bounds(line.iter().copied(), pad);
        let pts: Vec<(f64, f64)> = line.iter().map(|&p| self.xy(p)).collect();
        for (i, j) in self.cells(lo, hi) {
            let c = self.centre(i, j);
            let d = if pts.len() == 1 { dist(pts[0], c) } else { pts.windows(2).map(|w| dist_seg(w[0], w[1], c)).fold(f64::MAX, f64::min) };
            if d <= pad {
                self.raise(Layer::Power, j * self.nx + i, value(d));
            }
        }
    }

    /// What the site at `p` offers (the cell containing it; outside the region, nothing).
    pub fn at(&self, p: LonLat) -> SiteInfo {
        let (x, y) = self.xy(p);
        if x < 0.0 || y < 0.0 {
            return SiteInfo::default();
        }
        let (i, j) = ((x / self.cell) as usize, (y / self.cell) as usize);
        if i >= self.nx || j >= self.ny {
            return SiteInfo::default();
        }
        let k = j * self.nx + i;
        SiteInfo { roof_m: if self.use_roofs { self.roof[k] as f64 } else { 0.0 }, power: self.power[k] as f64, trees: self.trees[k] as f64 }
    }
}

#[derive(Clone, Copy)]
enum Layer {
    Roof,
    Power,
    Trees,
}

/// 1 within `near`, falling linearly to 0 at `reach`.
fn ramp(d: f64, near: f64, reach: f64) -> f64 {
    if d <= near { 1.0 } else if d >= reach { 0.0 } else { (reach - d) / (reach - near) }
}
fn dist(a: (f64, f64), b: (f64, f64)) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}
fn dist_seg(a: (f64, f64), b: (f64, f64), p: (f64, f64)) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    let t = if len2 == 0.0 { 0.0 } else { (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0) };
    dist((a.0 + t * dx, a.1 + t * dy), p)
}
/// Distance to a closed ring's edges.
fn dist_closed(ring: &[(f64, f64)], p: (f64, f64)) -> f64 {
    (0..ring.len()).map(|k| dist_seg(ring[k], ring[(k + 1) % ring.len()], p)).fold(f64::MAX, f64::min)
}
