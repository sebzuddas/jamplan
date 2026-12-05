# Architecture decision records

An ADR records one significant technical decision: the context, the options considered, the decision, its consequences, and (for a dependency) its licence, maintenance status and offline compatibility (requirement INT-006, architecture A27). ADRs are not edited once accepted; a later ADR supersedes an earlier one, so the history stays readable.

File name: `NNNN-short-title.md`. Status is one of Proposed, Accepted, Superseded by NNNN, Deprecated.

## Index

| ADR | Title | Status |
| --- | --- | --- |
| 0002 | PostGIS geodata cache | Cited in code (`crates/bp-store`, `docker/compose.yml`); file not in this repository |
| 0006 | Sionna RT as the RF propagation engine | Cited in the architecture page (D12); file not in this repository; superseded by 0009 |
| 0007 | One container per simulator | Cited in the architecture page (D13); file not in this repository; superseded by 0010 |
| [0008](0008-spatiotemporal-store.md) | Spatiotemporal store: PostgreSQL with PostGIS and TimescaleDB, bundled and empty | Accepted, 1 Dec 2026 |
| [0009](0009-native-rust-propagation.md) | Native Rust propagation baseline; Sionna RT optional and future | Accepted, 1 Dec 2026 |
| [0010](0010-no-container-runtime.md) | No container runtime in any delivered path | Accepted, 1 Dec 2026 |
| [0011](0011-vehicle-dynamics.md) | Native Rust vehicle models; JSBSim and MuJoCo deferred | Accepted, 1 Dec 2026 |
| [0012](0012-compute-cpu-first-wgpu.md) | CPU first, `wgpu` for integrated GPUs, no CUDA | Accepted, 1 Dec 2026 |
| [0013](0013-worker-process-pool.md) | Pool of long-lived worker processes for runs | Accepted, 1 Dec 2026 |
| [0014](0014-simulation-core.md) | Simulation core: in-process engines on one fixed-step, multi-rate clock | Accepted, 2 Dec 2026 |
| [0015](0015-geoid-grid.md) | EGM2008 geoid grid fetched once, cached and clipped per project | Accepted, 4 Dec 2026 |
| [0016](0016-scenario-document-and-headless-crates.md) | Scenario document, headless crates (`bp-doc`, `bp-exp`, `bp-cli`) and their dependencies; amends A35 | Accepted, 4 Dec 2026 |

ADRs 0001, 0003 to 0005 are not referenced in the docs or code. If 0002, 0006 and 0007 exist elsewhere (for example in Notion), copy them here so the chain of supersession is complete.

Facts marked "not re-checked" were stated from general knowledge on 1 Dec 2026 and must be verified before the decision is relied on.
