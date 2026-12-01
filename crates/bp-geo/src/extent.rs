//! Site extents: a square of side `km` centred on a point (MAP-001), resizable to a rectangle.

use crate::{BBox, LonLat};

/// WGS84 semi-major axis [m] and first eccentricity squared.
const A: f64 = 6_378_137.0;
const E2: f64 = 6.694_379_990_141_316e-3;

/// Largest site side the system accepts. MAP-001 says 20 km; raised to 25 km by Seb (30 Nov 2026).
pub const MAX_EXTENT_KM: f64 = 25.0;
/// Smallest site side.
pub const MIN_EXTENT_KM: f64 = 0.5;
/// Default site extent (MAP-001).
pub const DEFAULT_EXTENT_KM: f64 = 5.0;

/// Meridional and prime-vertical radii of curvature [m] at latitude `lat_deg`.
fn radii(lat_deg: f64) -> (f64, f64) {
    let phi = lat_deg.to_radians();
    let w = (1.0 - E2 * phi.sin().powi(2)).sqrt();
    (A * (1.0 - E2) / w.powi(3), A / w)
}

/// Width (east-west, at the centre latitude) and height (north-south) of `b` in km.
pub fn bbox_size_km(b: BBox) -> (f64, f64) {
    let lat = (b.north + b.south) / 2.0;
    let (m, n) = radii(lat);
    let w = (b.east - b.west).to_radians() * n * lat.to_radians().cos() / 1000.0;
    let h = (b.north - b.south).to_radians() * m / 1000.0;
    (w, h)
}

/// `b` grown by `km` on every side.
pub fn expand_km(b: BBox, km: f64) -> BBox {
    let lat = (b.north + b.south) / 2.0;
    let (m, n) = radii(lat);
    let dlat = (km * 1000.0 / m).to_degrees();
    let dlon = (km * 1000.0 / (n * lat.to_radians().cos())).to_degrees();
    BBox { west: b.west - dlon, south: (b.south - dlat).max(-85.0), east: b.east + dlon, north: (b.north + dlat).min(85.0) }
}

/// The parts of `new` not covered by `old`, as up to four rectangles (west, east, south, north
/// strips). Empty if `old` covers `new`; `[new]` if they do not overlap.
pub fn strips(new: BBox, old: BBox) -> Vec<BBox> {
    let (x0, x1) = (new.west.max(old.west), new.east.min(old.east));
    let (y0, y1) = (new.south.max(old.south), new.north.min(old.north));
    if x0 >= x1 || y0 >= y1 {
        return vec![new];
    }
    let mut out = Vec::new();
    if new.west < old.west {
        out.push(BBox { west: new.west, south: new.south, east: old.west, north: new.north });
    }
    if new.east > old.east {
        out.push(BBox { west: old.east, south: new.south, east: new.east, north: new.north });
    }
    if new.south < old.south {
        out.push(BBox { west: x0, south: new.south, east: x1, north: old.south });
    }
    if new.north > old.north {
        out.push(BBox { west: x0, south: old.north, east: x1, north: new.north });
    }
    out
}

/// Reasons an edited extent is rejected.
pub fn validate_bbox(b: BBox) -> Result<(f64, f64), String> {
    if !(b.west < b.east && b.south < b.north) {
        return Err("extent corners are in the wrong order".into());
    }
    let c = LonLat { lon: (b.west + b.east) / 2.0, lat: (b.south + b.north) / 2.0 };
    validate_site(c, MIN_EXTENT_KM)?;
    let (w, h) = bbox_size_km(b);
    for (name, v) in [("width", w), ("height", h)] {
        if !(MIN_EXTENT_KM - 1e-6..=MAX_EXTENT_KM + 1e-6).contains(&v) {
            return Err(format!("{name} {v:.2} km must be between {MIN_EXTENT_KM} and {MAX_EXTENT_KM} km"));
        }
    }
    Ok((w, h))
}

/// Bounding box of a square of side `km` centred on `c`.
///
/// Uses the ellipsoid's meridional and prime-vertical radii of curvature at the centre latitude.
/// Over 20 km the edge-length error of this local approximation stays well under 0.1 %.
pub fn square_bbox(c: LonLat, km: f64) -> BBox {
    let half = km * 500.0;
    let (m, n) = radii(c.lat);
    let dlat = (half / m).to_degrees();
    let dlon = (half / (n * c.lat.to_radians().cos())).to_degrees();
    BBox { west: c.lon - dlon, south: c.lat - dlat, east: c.lon + dlon, north: c.lat + dlat }
}

/// Reasons a requested site is rejected (rejected, never clamped: DRM-0640).
pub fn validate_site(c: LonLat, km: f64) -> Result<(), String> {
    if !(-180.0..=180.0).contains(&c.lon) {
        return Err(format!("longitude {} is outside -180..180", c.lon));
    }
    if !(-80.0..=80.0).contains(&c.lat) {
        return Err(format!("latitude {} is outside -80..80 (map projection and DEM limits)", c.lat));
    }
    if !(km > 0.0 && km <= MAX_EXTENT_KM) {
        return Err(format!("extent {km} km must be greater than 0 and at most {MAX_EXTENT_KM} km"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Haversine on the mean Earth radius: within ~0.6 % of the ellipsoid, enough to catch a wrong formula.
    fn dist_m(a: LonLat, b: LonLat) -> f64 {
        let (p1, p2) = (a.lat.to_radians(), b.lat.to_radians());
        let dp = p2 - p1;
        let dl = (b.lon - a.lon).to_radians();
        let h = (dp / 2.0).sin().powi(2) + p1.cos() * p2.cos() * (dl / 2.0).sin().powi(2);
        2.0 * 6_371_008.8 * h.sqrt().asin()
    }

    #[test]
    fn square_sides_match_requested_km() {
        for lat in [0.0, 51.5, 70.0] {
            let c = LonLat { lon: 10.0, lat };
            let b = square_bbox(c, 5.0);
            let ew = dist_m(LonLat { lon: b.west, lat }, LonLat { lon: b.east, lat });
            let ns = dist_m(LonLat { lon: c.lon, lat: b.south }, LonLat { lon: c.lon, lat: b.north });
            assert!((ew - 5000.0).abs() < 40.0, "lat {lat}: E-W {ew}");
            assert!((ns - 5000.0).abs() < 40.0, "lat {lat}: N-S {ns}");
            // Growing a box west and north yields exactly two strips that, with the old box, tile it.
            let grown = BBox { west: b.west - 0.01, north: b.north + 0.01, ..b };
            let s = strips(grown, b);
            assert_eq!(s.len(), 2);
            let area = |x: &BBox| (x.east - x.west) * (x.north - x.south);
            assert!((s.iter().map(area).sum::<f64>() + area(&b) - area(&grown)).abs() < 1e-12);
            assert!(strips(b, grown).is_empty());
            let (w, h) = bbox_size_km(b); // exact inverse of square_bbox
            assert!((w - 5.0).abs() < 1e-9 && (h - 5.0).abs() < 1e-9);
        }
    }
}
