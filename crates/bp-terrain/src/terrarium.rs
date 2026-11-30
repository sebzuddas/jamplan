//! Terrarium elevation encoding, read by MapLibre `raster-dem` sources with `encoding: "terrarium"`.
//!
//! height = (R * 256 + G + B / 256) - 32768   [m]

/// Encode a height in metres as an RGB triple. The resolution is 1/256 m.
pub fn encode(h: f32) -> [u8; 3] {
    let v = (f64::from(h) + 32768.0).clamp(0.0, 65535.996);
    let i = v.floor();
    let r = (i / 256.0).floor();
    let g = i - r * 256.0;
    let b = ((v - i) * 256.0).floor();
    [r as u8, g as u8, b as u8]
}

/// Decode an RGB triple to a height in metres.
pub fn decode([r, g, b]: [u8; 3]) -> f32 {
    (f64::from(r) * 256.0 + f64::from(g) + f64::from(b) / 256.0 - 32768.0) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_within_resolution() {
        for h in [-432.7_f32, -0.5, 0.0, 0.004, 23.25, 1234.567, 8848.86] {
            let back = decode(encode(h));
            assert!((back - h).abs() <= 1.0 / 256.0 + 1e-3, "{h} -> {back}");
        }
        assert_eq!(encode(0.0), [128, 0, 0]);
    }
}

/// Render one XYZ tile of `dem` as a terrarium-encoded RGB PNG for display. Outside the data the
/// nearest edge height is extended; remaining gaps (no-data inside) are 0 m.
pub fn render_tile(dem: &crate::Dem, z: u8, x: u32, y: u32, size: u32) -> Vec<u8> {
    let mut rgb = Vec::with_capacity((size * size * 3) as usize);
    for py in 0..size {
        for px in 0..size {
            let p = bp_geo::tile::pixel_lonlat(x, y, z, f64::from(px) + 0.5, f64::from(py) + 0.5, size);
            rgb.extend_from_slice(&encode(dem.sample_extended(p).unwrap_or(0.0)));
        }
    }
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, size, size);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    enc.set_compression(png::Compression::Fast);
    let mut w = enc.write_header().expect("PNG header to a Vec cannot fail");
    w.write_image_data(&rgb).expect("PNG data to a Vec cannot fail");
    w.finish().expect("PNG finish to a Vec cannot fail");
    out
}


/// Render one XYZ tile of hillshade (grey RGBA, transparent on flat ground) from the full DEM.
/// Slopes come from the DEM itself, sampled one pixel apart in metres, so there are no tile seams
/// (client-side hillshade from raster-dem tiles showed dark lines at tile borders).
pub fn render_hillshade(dem: &crate::Dem, z: u8, x: u32, y: u32, size: u32) -> Vec<u8> {
    use std::f64::consts::PI;
    let (az, alt) = (315f64.to_radians(), 45f64.to_radians()); // light from the north-west, 45° up
    let tile_deg = 360.0 / f64::from(1u32 << z);
    let mut rgba = Vec::with_capacity((size * size * 4) as usize);
    for py in 0..size {
        for px in 0..size {
            let c = bp_geo::tile::pixel_lonlat(x, y, z, f64::from(px) + 0.5, f64::from(py) + 0.5, size);
            // One output pixel in metres (WebMercator ground resolution), at least the DEM cell.
            let m_per_px = (tile_deg / f64::from(size)) * 111_320.0 * c.lat.to_radians().cos();
            let step = m_per_px.max(15.0);
            let dlat = step / 110_574.0;
            let dlon = step / (111_320.0 * c.lat.to_radians().cos());
            let s = |dx: f64, dy: f64| f64::from(dem.sample_extended(bp_geo::LonLat { lon: c.lon + dx * dlon, lat: c.lat + dy * dlat }).unwrap_or(0.0));
            let dzdx = (s(1.0, 0.0) - s(-1.0, 0.0)) / (2.0 * step);
            let dzdy = (s(0.0, 1.0) - s(0.0, -1.0)) / (2.0 * step);
            let slope = (dzdx.hypot(dzdy)).atan();
            let aspect = dzdy.atan2(-dzdx);
            let shade = (alt.sin() * slope.cos() + alt.cos() * slope.sin() * (az - PI / 2.0 - aspect).cos()).clamp(0.0, 1.0);
            let flat = alt.sin(); // shade of level ground
            // Darker than level: black with alpha; brighter: white with alpha.
            let d = shade - flat;
            let (v, a) = if d < 0.0 { (0u8, (-d / flat * 255.0 * 0.9).min(200.0) as u8) } else { (255u8, (d / (1.0 - flat) * 255.0 * 0.5).min(110.0) as u8) };
            rgba.extend([v, v, v, a]);
        }
    }
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, size, size);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.set_compression(png::Compression::Fast);
    let mut w = enc.write_header().expect("PNG header to a Vec cannot fail");
    w.write_image_data(&rgba).expect("PNG data to a Vec cannot fail");
    w.finish().expect("PNG finish to a Vec cannot fail");
    out
}
