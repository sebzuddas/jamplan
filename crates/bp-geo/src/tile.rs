//! WebMercator (EPSG:3857) XYZ tile maths, as used by MapLibre and OSM tiles.

use crate::{BBox, LonLat};
use std::f64::consts::PI;

/// Latitude limit of the WebMercator projection.
pub const MAX_LAT: f64 = 85.051_128_779_806_59;

/// Tile containing `p` at zoom `z`.
pub fn tile_for(p: LonLat, z: u8) -> (u32, u32) {
    let n = f64::from(1u32 << z);
    let lat = p.lat.clamp(-MAX_LAT, MAX_LAT).to_radians();
    let x = ((p.lon + 180.0) / 360.0 * n).floor();
    let y = ((1.0 - lat.tan().asinh() / PI) / 2.0 * n).floor();
    let max = n - 1.0;
    (x.clamp(0.0, max) as u32, y.clamp(0.0, max) as u32)
}

/// North-west corner of tile (x, y) at zoom z.
pub fn tile_origin(x: u32, y: u32, z: u8) -> LonLat {
    let n = f64::from(1u32 << z);
    let lon = f64::from(x) / n * 360.0 - 180.0;
    let lat = (PI * (1.0 - 2.0 * f64::from(y) / n)).sinh().atan().to_degrees();
    LonLat { lon, lat }
}

/// Geographic bounds of tile (x, y) at zoom z.
pub fn tile_bbox(x: u32, y: u32, z: u8) -> BBox {
    let nw = tile_origin(x, y, z);
    let se = tile_origin(x + 1, y + 1, z);
    BBox { west: nw.lon, south: se.lat, east: se.lon, north: nw.lat }
}

/// Position of a fractional pixel (`px`, `py` in 0..size) inside tile (x, y, z).
pub fn pixel_lonlat(x: u32, y: u32, z: u8, px: f64, py: f64, size: u32) -> LonLat {
    let n = f64::from(1u32 << z);
    let gx = (f64::from(x) + px / f64::from(size)) / n;
    let gy = (f64::from(y) + py / f64::from(size)) / n;
    LonLat { lon: gx * 360.0 - 180.0, lat: (PI * (1.0 - 2.0 * gy)).sinh().atan().to_degrees() }
}

/// Tiles at zoom `z` that intersect `b`, as (x, y) pairs.
pub fn tiles_covering(b: BBox, z: u8) -> Vec<(u32, u32)> {
    let (x0, y0) = tile_for(LonLat { lon: b.west, lat: b.north }, z);
    let (x1, y1) = tile_for(LonLat { lon: b.east, lat: b.south }, z);
    (y0..=y1).flat_map(|y| (x0..=x1).map(move |x| (x, y))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_tiles_and_round_trip() {
        assert_eq!(tile_for(LonLat { lon: 0.0, lat: 0.0 }, 0), (0, 0));
        assert_eq!(tile_for(LonLat { lon: 0.0, lat: 0.0 }, 1), (1, 1));
        // Central London at z10: x = 511, y = 340 (standard slippy-map formula).
        let london = LonLat { lon: -0.1278, lat: 51.5074 };
        assert_eq!(tile_for(london, 10), (511, 340));
        // The tile's bounds must contain the point it was computed from.
        let b = tile_bbox(511, 340, 10);
        assert!(b.west <= london.lon && london.lon < b.east);
        assert!(b.south < london.lat && london.lat <= b.north);
    }
}
