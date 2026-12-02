# ADR-0009: Native Rust propagation is the baseline; Sionna RT is an optional future reference

**Status:** Accepted, 1 Dec 2026 (Seb). Supersedes ADR-0006 (Sionna RT as the RF propagation engine). Requirements: RF-024, RF-016, RF-010, RF-021, RF-022, SIM-009. Decision D15.

## Context

ADR-0006 made Sionna RT the propagation engine. Since then: target machines are Windows laptops with CPU and integrated GPU only (no NVIDIA, ADR-0012); no container runtime may be used in any delivered path (ADR-0010); everything should be in Rust where possible for speed and security (NFR-007); and particle swarm placement needs thousands of cheap evaluations, with strong candidates re-simulated at higher fidelity (SIM-009). Sionna RT on a CPU is slow and needs a bundled Python runtime.

## Options considered

1. **Keep Sionna RT as the engine,** bundled as a Python sidecar. Ray tracing quality; too slow on CPU for optimisation; Python and LLVM runtime to ship on Windows.
2. **Native Rust terrain-aware model as the baseline,** Sionna RT optional for validation. Fast enough for search; no external runtime; realism must be shown by calibration.
3. **Native free space plus single knife-edge only.** Fastest; not realistic enough for the product's value claim.

## Decision

Option 2. Implement in Rust a terrain-aware point-to-area model with terrain diffraction, ITU-R P.1812 or Longley-Rice (ITM); the choice between them is made at implementation with oracle tests against published reference values. It is the baseline for Planning, Operational and Batch modes. Free space plus diffraction (RF-001) remains until it lands. Sionna RT becomes a future, optional add-on used to validate the native model on selected links (RF-016, tier F). Development of the Sionna add-on is deferred; `engines/sionna` stays in the repository for development only.

## Consequences

- No Python, CUDA or container in the RF path; the RF engine runs in every worker.
- Realism depends on the model and its calibration: RF-022 (measured samples and model selection) gains importance.
- The engine stays behind the same propagation interface, so Sionna or another engine can be added without core changes.
- Grid propagation may later run on integrated GPUs through `wgpu` (ADR-0012).

## Licence, maintenance, offline

Implementation is ours. ITU-R Recommendations are freely downloadable; ITM has public-domain reference code (not re-checked). Fully offline.
