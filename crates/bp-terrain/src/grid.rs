//! Regular lon/lat elevation grids (pixel-is-area) and a multi-tile DEM.

use bp_geo::LonLat;

/// A north-up grid in WGS84 degrees. Cell (i, j) covers
/// lon `west + i*dlon .. west + (i+1)*dlon`, lat `north - (j+1)*dlat .. north - j*dlat`.
/// `data` is row-major from the north edge; `NaN` marks no-data.
#[derive(Debug, Clone)]
pub struct Grid {
    pub west: f64,
    pub north: f64,
    pub dlon: f64,
    pub dlat: f64,
    pub nx: usize,
    pub ny: usize,
    pub data: Vec<f32>,
}

impl Grid {
    pub fn east(&self) -> f64 {
        self.west + self.nx as f64 * self.dlon
    }
    pub fn south(&self) -> f64 {
        self.north - self.ny as f64 * self.dlat
    }

    pub fn contains(&self, p: LonLat) -> bool {
        (self.west..=self.east()).contains(&p.lon) && (self.south()..=self.north).contains(&p.lat)
    }

    fn at(&self, i: usize, j: usize) -> f32 {
        self.data[j * self.nx + i]
    }

    /// Bilinear interpolation between cell centres; `None` outside the grid or on no-data.
    /// Near the edge the nearest centres are used (clamped), so the whole extent is covered.
    pub fn sample(&self, p: LonLat) -> Option<f32> {
        if !self.contains(p) || self.nx == 0 || self.ny == 0 {
            return None;
        }
        let fx = ((p.lon - self.west) / self.dlon - 0.5).clamp(0.0, (self.nx - 1) as f64);
        let fy = ((self.north - p.lat) / self.dlat - 0.5).clamp(0.0, (self.ny - 1) as f64);
        let (i0, j0) = (fx.floor() as usize, fy.floor() as usize);
        let (i1, j1) = ((i0 + 1).min(self.nx - 1), (j0 + 1).min(self.ny - 1));
        let (tx, ty) = ((fx - i0 as f64) as f32, (fy - j0 as f64) as f32);
        let v = [self.at(i0, j0), self.at(i1, j0), self.at(i0, j1), self.at(i1, j1)];
        if v.iter().any(|x| x.is_nan()) {
            // Fall back to the nearest valid corner rather than smearing no-data.
            let nearest = [(i0, j0), (i1, j0), (i0, j1), (i1, j1)][usize::from(tx >= 0.5) + 2 * usize::from(ty >= 0.5)];
            let h = self.at(nearest.0, nearest.1);
            return (!h.is_nan()).then_some(h);
        }
        let top = v[0] + (v[1] - v[0]) * tx;
        let bot = v[2] + (v[3] - v[2]) * tx;
        Some(top + (bot - top) * ty)
    }

    /// Value of the cell containing `p` (no interpolation); `None` outside or on no-data.
    pub fn cell(&self, p: LonLat) -> Option<f32> {
        let i = ((p.lon - self.west) / self.dlon).floor();
        let j = ((self.north - p.lat) / self.dlat).floor();
        if i < 0.0 || j < 0.0 || i as usize >= self.nx || j as usize >= self.ny {
            return None;
        }
        let v = self.at(i as usize, j as usize);
        (!v.is_nan()).then_some(v)
    }

    /// Approximate cell size in metres (east-west, north-south) at the grid centre.
    pub fn resolution_m(&self) -> (f64, f64) {
        let lat = ((self.north + self.south()) / 2.0).to_radians();
        (self.dlon * 111_320.0 * lat.cos(), self.dlat * 110_574.0)
    }
}

/// A DEM made of one or more grids (one per source tile). Grids must not overlap meaningfully;
/// the first grid containing a point answers.
#[derive(Debug, Clone, Default)]
pub struct Dem {
    pub source: String,
    pub grids: Vec<Grid>,
}

impl Dem {
    pub fn sample(&self, p: LonLat) -> Option<f32> {
        self.grids.iter().find(|g| g.contains(p)).and_then(|g| g.sample(p))
    }

    pub fn resolution_m(&self) -> Option<(f64, f64)> {
        self.grids.first().map(Grid::resolution_m)
    }

    /// For display only: like [`Dem::sample`], but outside the data the nearest edge value is
    /// extended, so 3D terrain does not drop to a wall at the edge of the fetched area.
    pub fn sample_extended(&self, p: LonLat) -> Option<f32> {
        if let Some(h) = self.sample(p) {
            return Some(h);
        }
        let dist = |g: &Grid| {
            let dx = (g.west - p.lon).max(p.lon - g.east()).max(0.0);
            let dy = (g.south() - p.lat).max(p.lat - g.north).max(0.0);
            dx * dx + dy * dy
        };
        let g = self.grids.iter().min_by(|a, b| dist(a).total_cmp(&dist(b)))?;
        // Clamp just inside the grid so the edge cell centre is used.
        let eps_x = g.dlon * 0.51;
        let eps_y = g.dlat * 0.51;
        let q = LonLat { lon: p.lon.clamp(g.west + eps_x, g.east() - eps_x), lat: p.lat.clamp(g.south() + eps_y, g.north - eps_y) };
        g.sample(q)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bilinear_hits_centres_and_midpoints() {
        // 2x2 grid of 1-degree cells: NW=0, NE=10, SW=20, SE=30.
        let g = Grid { west: 0.0, north: 2.0, dlon: 1.0, dlat: 1.0, nx: 2, ny: 2, data: vec![0.0, 10.0, 20.0, 30.0] };
        let at = |lon, lat| g.sample(LonLat { lon, lat }).unwrap();
        assert_eq!(at(0.5, 1.5), 0.0); // NW centre
        assert_eq!(at(1.5, 0.5), 30.0); // SE centre
        assert_eq!(at(1.0, 1.0), 15.0); // middle of all four
        assert_eq!(at(1.0, 1.5), 5.0); // between NW and NE
        assert_eq!(g.sample(LonLat { lon: 2.5, lat: 1.0 }), None);
    }
}
