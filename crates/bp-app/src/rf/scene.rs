//! Build a Sionna RT scene (Mitsuba XML + binary PLY meshes) from the project's data:
//! GLO-30 terrain, OSM buildings and a terrain-following measurement surface.
//!
//! Frame: local ENU metres centred on the project centre (x east, y north, z up). The lon/lat to
//! ENU conversion uses the ellipsoid radii at the centre; over 25 km its error is below 0.1 %
//! (stated on the model card).

use bp_geo::{BBox, LonLat};
use bp_terrain::Dem;
use serde_json::Value;
use std::io::Write;
use std::path::Path;

const A: f64 = 6_378_137.0;
const E2: f64 = 6.694_379_990_141_316e-3;

/// Local ENU frame at an origin.
#[derive(Debug, Clone, Copy)]
pub struct Frame {
    pub origin: LonLat,
    m: f64,
    n_cos: f64,
}

impl Frame {
    pub fn new(origin: LonLat) -> Self {
        let phi = origin.lat.to_radians();
        let w = (1.0 - E2 * phi.sin().powi(2)).sqrt();
        Self { origin, m: A * (1.0 - E2) / w.powi(3), n_cos: A / w * phi.cos() }
    }
    pub fn enu(&self, p: LonLat) -> (f64, f64) {
        ((p.lon - self.origin.lon).to_radians() * self.n_cos, (p.lat - self.origin.lat).to_radians() * self.m)
    }
}

/// A regular lon/lat grid of vertices over a box: (nx+1) x (ny+1) vertices, nx x ny cells.
#[derive(Debug, Clone, Copy)]
pub struct Grid {
    pub bbox: BBox,
    pub nx: usize,
    pub ny: usize,
}

impl Grid {
    /// Cells of about `cell_m` metres, at most `max_cells` along a side.
    pub fn over(bbox: BBox, cell_m: f64, max_cells: usize) -> Self {
        let (w, h) = bp_geo::extent::bbox_size_km(bbox);
        let n = |km: f64| ((km * 1000.0 / cell_m).round() as usize).clamp(2, max_cells);
        Self { bbox, nx: n(w), ny: n(h) }
    }
    /// Vertex (i, j), j counted from the north edge.
    pub fn vertex(&self, i: usize, j: usize) -> LonLat {
        let b = self.bbox;
        LonLat {
            lon: b.west + (b.east - b.west) * i as f64 / self.nx as f64,
            lat: b.north - (b.north - b.south) * j as f64 / self.ny as f64,
        }
    }
    pub fn cell_size_m(&self) -> (f64, f64) {
        let (w, h) = bp_geo::extent::bbox_size_km(self.bbox);
        (w * 1000.0 / self.nx as f64, h * 1000.0 / self.ny as f64)
    }
}

/// Mesh in ENU metres.
#[derive(Default)]
pub struct Mesh {
    pub v: Vec<[f32; 3]>,
    pub f: Vec<[u32; 3]>,
}

impl Mesh {
    /// Binary little-endian PLY, the format Mitsuba loads fastest.
    pub fn write_ply(&self, path: &Path) -> std::io::Result<()> {
        let mut w = std::io::BufWriter::new(std::fs::File::create(path)?);
        write!(
            w,
            "ply\nformat binary_little_endian 1.0\nelement vertex {}\nproperty float x\nproperty float y\nproperty float z\n\
             element face {}\nproperty list uchar int vertex_indices\nend_header\n",
            self.v.len(),
            self.f.len()
        )?;
        for p in &self.v {
            for c in p {
                w.write_all(&c.to_le_bytes())?;
            }
        }
        for t in &self.f {
            w.write_all(&[3u8])?;
            for i in t {
                w.write_all(&(*i as i32).to_le_bytes())?;
            }
        }
        w.flush()
    }
}

/// Terrain height for display and geometry (edge-extended, 0 m where unknown).
fn h(dem: &Dem, p: LonLat) -> f64 {
    f64::from(dem.sample_extended(p).unwrap_or(0.0))
}

/// A height-field mesh over `grid`, `lift` metres above the terrain. Triangles face up (+z) and
/// come in pairs per cell: cell (i, j) owns triangles 2(j·nx+i) and 2(j·nx+i)+1.
pub fn surface(dem: &Dem, frame: &Frame, grid: &Grid, lift: f64) -> Mesh {
    let mut m = Mesh::default();
    for j in 0..=grid.ny {
        for i in 0..=grid.nx {
            let p = grid.vertex(i, j);
            let (x, y) = frame.enu(p);
            m.v.push([x as f32, y as f32, (h(dem, p) + lift) as f32]);
        }
    }
    let row = grid.nx + 1;
    for j in 0..grid.ny {
        for i in 0..grid.nx {
            let a = (j * row + i) as u32; // north-west
            let b = a + 1; // north-east
            let c = a + row as u32; // south-west
            let d = c + 1; // south-east
            // Counter-clockwise seen from above (normals +z).
            m.f.push([a, c, d]);
            m.f.push([a, d, b]);
        }
    }
    m
}

/// Buildings: footprints triangulated (with holes) and extruded from just below the lowest
/// terrain under the footprint to the terrain at the footprint plus the building height.
pub fn buildings(dem: &Dem, frame: &Frame, footprints: &[(Value, f64)]) -> (Mesh, usize) {
    let mut m = Mesh::default();
    let mut used = 0;
    for (geom, height) in footprints {
        let Some(rings) = geom["coordinates"].as_array() else { continue };
        let rings: Vec<Vec<LonLat>> = rings
            .iter()
            .filter_map(|r| r.as_array())
            .map(|r| {
                let mut pts: Vec<LonLat> = r
                    .iter()
                    .filter_map(|c| Some(LonLat { lon: c[0].as_f64()?, lat: c[1].as_f64()? }))
                    .collect();
                if pts.len() > 1 && pts.first() == pts.last() {
                    pts.pop(); // drop the closing vertex
                }
                pts
            })
            .filter(|r| r.len() >= 3)
            .collect();
        if rings.is_empty() || height.is_nan() || *height <= 0.0 {
            continue;
        }
        let ground: Vec<f64> = rings[0].iter().map(|p| h(dem, *p)).collect();
        let base = ground.iter().copied().fold(f64::INFINITY, f64::min) - 1.0; // sink 1 m: no gaps on slopes
        let mean = ground.iter().sum::<f64>() / ground.len() as f64;
        let top = mean + height;

        // Roof: ear-clip the rings in ENU.
        let mut flat = Vec::new();
        let mut holes = Vec::new();
        let mut all = Vec::new();
        for (k, r) in rings.iter().enumerate() {
            if k > 0 {
                holes.push(all.len());
            }
            for p in r {
                let (x, y) = frame.enu(*p);
                flat.extend([x, y]);
                all.push((x, y));
            }
        }
        let Ok(tris) = earcutr::earcut(&flat, &holes, 2) else { continue };
        if tris.is_empty() {
            continue;
        }
        let v0 = m.v.len() as u32;
        for &(x, y) in &all {
            m.v.push([x as f32, y as f32, top as f32]);
        }
        for t in tris.as_chunks::<3>().0 {
            let (a, b, c) = (t[0] as u32 + v0, t[1] as u32 + v0, t[2] as u32 + v0);
            // Orient roofs up regardless of ring winding.
            let p = |i: u32| m.v[i as usize];
            let (pa, pb, pc) = (p(a), p(b), p(c));
            let cross = (pb[0] - pa[0]) * (pc[1] - pa[1]) - (pb[1] - pa[1]) * (pc[0] - pa[0]);
            m.f.push(if cross >= 0.0 { [a, b, c] } else { [a, c, b] });
        }
        // Walls: a quad per ring edge (two-sided materials, so winding does not matter for RF).
        let mut start = 0usize;
        for r in &rings {
            let n = r.len();
            for e in 0..n {
                let (x1, y1) = all[start + e];
                let (x2, y2) = all[start + (e + 1) % n];
                let w0 = m.v.len() as u32;
                m.v.push([x1 as f32, y1 as f32, base as f32]);
                m.v.push([x2 as f32, y2 as f32, base as f32]);
                m.v.push([x2 as f32, y2 as f32, top as f32]);
                m.v.push([x1 as f32, y1 as f32, top as f32]);
                m.f.push([w0, w0 + 1, w0 + 2]);
                m.f.push([w0, w0 + 2, w0 + 3]);
            }
            start += n;
        }
        used += 1;
    }
    (m, used)
}

/// Materials. ITU-R P.2040 (Sionna's ITU materials) defines ground and concrete only from 1 GHz;
/// below that, ITU-R P.527 ground constants and generic concrete are used. Sionna reserves ITU
/// names for ITU materials, so custom materials get their own ids.
pub fn scene_xml(below_1ghz: bool, has_buildings: bool) -> String {
    let (ground_id, concrete_id, materials) = if below_1ghz {
        (
            "mat-p527_medium_dry_ground",
            "mat-generic_concrete",
            r#"<bsdf type="radio-material" id="mat-p527_medium_dry_ground">
    <float name="relative_permittivity" value="15.0"/>
    <float name="conductivity" value="0.001"/>
    <float name="thickness" value="0.1"/>
  </bsdf>
  <bsdf type="radio-material" id="mat-generic_concrete">
    <float name="relative_permittivity" value="5.3"/>
    <float name="conductivity" value="0.02"/>
    <float name="thickness" value="0.2"/>
  </bsdf>"#,
        )
    } else {
        (
            "mat-itu_medium_dry_ground",
            "mat-itu_concrete",
            r#"<bsdf type="itu-radio-material" id="mat-itu_medium_dry_ground">
    <string name="type" value="medium_dry_ground"/>
    <float name="thickness" value="0.1"/>
  </bsdf>
  <bsdf type="itu-radio-material" id="mat-itu_concrete">
    <string name="type" value="concrete"/>
    <float name="thickness" value="0.2"/>
  </bsdf>"#,
        )
    };
    let buildings = if has_buildings {
        format!(
            r#"
  <shape type="ply" id="buildings">
    <string name="filename" value="buildings.ply"/>
    <ref id="{concrete_id}" name="bsdf"/>
  </shape>"#
        )
    } else {
        String::new()
    };
    format!(
        r#"<scene version="2.1.0">
  {materials}
  <shape type="ply" id="terrain">
    <string name="filename" value="terrain.ply"/>
    <ref id="{ground_id}" name="bsdf"/>
  </shape>{buildings}
</scene>
"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn surface_cells_map_to_triangle_pairs_facing_up() {
        let dem = Dem::default();
        let b = BBox { west: 0.0, south: 50.0, east: 0.01, north: 50.01 };
        let frame = Frame::new(LonLat { lon: 0.005, lat: 50.005 });
        let g = Grid { bbox: b, nx: 3, ny: 2 };
        let m = surface(&dem, &frame, &g, 1.5);
        assert_eq!((m.v.len(), m.f.len()), (12, 12));
        for t in &m.f {
            let [a, b, c] = t.map(|i| m.v[i as usize]);
            let z = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
            assert!(z > 0.0, "triangle faces down");
        }
        // Frame origin maps to (0, 0); 0.01° of latitude is ~1.11 km.
        let (x, y) = frame.enu(LonLat { lon: 0.005, lat: 50.015 });
        assert!(x.abs() < 1e-6 && (y - 1112.0).abs() < 5.0, "{x} {y}");
    }
}
