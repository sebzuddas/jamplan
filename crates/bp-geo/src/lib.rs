//! Geodesy and tile maths. Pure functions only: no I/O, no network, no database (A1, A12).

pub mod extent;
pub mod osm;
pub mod tile;

use serde::{Deserialize, Serialize};

/// A WGS84 position in degrees. Longitude first, matching GeoJSON (RFC 7946).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct LonLat {
    pub lon: f64,
    pub lat: f64,
}

/// An axis-aligned WGS84 bounding box in degrees.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BBox {
    pub west: f64,
    pub south: f64,
    pub east: f64,
    pub north: f64,
}
