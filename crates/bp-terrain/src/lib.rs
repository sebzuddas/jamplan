//! Elevation grids and encodings. Pure: no I/O (A1). Readers live in I/O crates and hand grids in.

mod grid;
pub mod terrarium;

pub use grid::{Dem, Grid};
