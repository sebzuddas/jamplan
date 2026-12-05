//! Headless core shared by the desktop app and the `bp` CLI, so both give identical results:
//! building a simulation from the store or from a scenario document, running and recording it,
//! exporting a project as a scenario document and importing one, and manifest batches.
//!
//! Like bp-app, this crate reads and writes the store (A35 as amended by ADR-0016).

pub mod batch;
pub mod doc;
pub mod sim;

/// Errors as one line of text, with the anyhow context chain.
pub fn err(e: impl std::fmt::Display) -> String {
    format!("{e:#}")
}

/// Software name and version written into documents (INT-008).
pub fn software() -> String {
    format!("Bullet Proof {}", env!("CARGO_PKG_VERSION"))
}
