# ADR-0012: CPU first, `wgpu` for integrated GPUs, no CUDA

**Status:** Accepted, 1 Dec 2026 (Seb). Requirements: NFR-001, NFR-008, RF-025, RF-026, V-41. Decision D18; closes open item S1.

## Context

Target machines have CPUs and integrated GPUs only (Intel Iris Xe or Arc, AMD Radeon integrated); there is no NVIDIA GPU, so CUDA is out for now. Seb asked for as much as possible in Rust. Grid propagation (coverage and J/S over thousands of cells) is the main candidate for GPU acceleration.

## Options considered

1. **CUDA** (via `cudarc` or Rust-CUDA). NVIDIA only; excluded by the hardware.
2. **`wgpu` compute.** Rust, cross-vendor: DirectX 12 on Windows, Vulkan on Linux (Metal on macOS). Reaches integrated GPUs.
3. **CPU only.** Simplest; Rayon parallelism across cores.

## Decision

The CPU path (Rayon) is the reference implementation and every fidelity mode runs on it. Grid propagation may additionally run on an integrated GPU through `wgpu`; its results must match the CPU within a stated tolerance (V-41). At start the system detects compute devices, reports which each engine uses, and falls back to the CPU if GPU initialisation fails (RF-026). No CUDA or vendor-specific compute dependency (NFR-008).

## Consequences

- The integrated GPU is shared with the 3D view in the webview; batch runs can disable GPU compute so the two do not compete.
- Numerical differences between GPU and CPU (single-precision float on GPU) must be bounded and tested.
- GPU work is an optimisation in P3, not a dependency.

## Licence, maintenance, offline (not re-checked)

`wgpu`: MIT or Apache 2.0, actively maintained, offline.
