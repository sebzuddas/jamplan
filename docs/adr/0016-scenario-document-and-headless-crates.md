# ADR-0016: Scenario document, headless crates and their dependencies

**Status:** Accepted, 4 Dec 2026 (Seb). Requirements: SCN-009, SCN-010, SCN-013, INT-007 to INT-014, SIM-014 to SIM-018. Architecture: A30, A35 (amended here), D11; crate table rows `bp-doc`, `bp-exp`, `bp-cli`.

## Context

Seb asked for three things on 4 Dec 2026:
- export node positions and configurations as compliant GeoJSON;
- import a config that sets up a simulation;
- run thousands of simulations headless and in parallel.

The architecture already plans one scenario document for import and export (A30, D11), a `bp-doc` crate for it, a `bp-exp` crate for manifests and batches, and a `bp-cli` binary. INT-006 requires an ADR before new dependencies are adopted. A35 says that only `bp-store` and `bp-app` touch the database.

## Decision

**1. `bp-doc` (pure).** It holds the scenario document:
- An RFC 7946 FeatureCollection with the foreign members `bullet_proof` (configuration), `properties` (datum, versions, time, fidelity, LEG-003 statement, scenario hash), and `results` and `provenance`. The last two are written on output and dropped on load.
- Features carry `properties.kind`: `rf_node`, `aoi`, `asset` or `launch_site`.
- Node properties use the INT-013 unit-suffixed names.
- A node's Z is the antenna's height above the WGS84 ellipsoid, using the geoid from ADR-0015. `height_agl_m` is mount plus mast, and `height_amsl_m` is relative to EGM2008.
- On import, Z is ignored: mount and mast are authoritative, and heights are recomputed from the project's terrain.
- Canonical form: keys sorted, features ordered by kind then id, positions rounded to 1e-7° and heights to 1 mm. The hash is SHA-256 of the canonical text without results, provenance, generation time and software.
- Documents of another major schema version are rejected with the reason; there is no migration yet (INT-010).
- The JSON Schema is generated from the types and published as `docs/schema/scenario-0.1.0.schema.json`. A test fails if the file is stale; `BP_WRITE_SCHEMA=1` regenerates it.

**2. `bp-exp` (store-backed headless core), shared by the app and the CLI.** It holds:
- the simulation set-up from the store (`load_inputs`) or from a document (`inputs_from_doc`);
- the run and record pipeline (moved out of `bp-app/src/sim.rs`);
- export (`project_doc`, `node_features`) and import (`import_doc`);
- manifest batches (`batch`).

`bp-app` keeps only the Tauri commands, so the app and the CLI give identical results. The opt-in test `doc_roundtrip_e2e` checks this: the same P(protect) and per-profile counts from the store and from the exported document.

**3. `bp-cli` (binary `bp`).** Commands:
- `simulate <doc>` and `batch <manifest>`;
- `export <project>` and `import <project> <doc>`;
- `schema`.

The terrain comes from a project in the local store: the document's `terrain.project_id`, or `--project`. Trials and samples run on rayon, with `--threads` as the CPU budget (SIM-018). Output depends only on seeds and indices: `summary.csv` is byte-identical at 1 and 8 threads (SIM-016). `--store` records a run in the project, so the app lists it.

**4. A35 amended.** `bp-exp`, and through it `bp-cli`, also read and write the database through `bp-store`. They do so only for terrain, project, nodes, mission layers and runs. `bp-exp`'s pure parts (`inputs_from_doc`, `compute`, `batch::run`) take no store, so a later worker (ADR-0013) can run documents with terrain passed in.

**5. Dependencies** (all MIT or Apache-2.0, widely used, maintained):

| Crate | Used for | Note |
| --- | --- | --- |
| `schemars` 0.8 | JSON Schema (draft-07) from the document types | already in the lock file through other crates |
| `sha2` 0.10 | scenario hash | already in the lock file |
| `chrono` 0.4 (clock, std) | RFC 3339 times in documents | already in the lock file |
| `clap` 4 (derive) | CLI arguments | new |

**Not adopted:**
- **`jsonschema` validator.** `Document::problems` states every problem in terms the user can act on (INT-010), and serde rejects malformed documents. An exported document is checked against the types, and the schema is generated from those same types, so the two cannot drift. Revisit this if third parties start writing documents.
- **`tauri-plugin-dialog`.** Exports are saved to the user's Downloads folder through Tauri's core path API (`save_download`), because a Blob download does not work in every webview. Imports use a file input. Add the plugin if a Save As dialog is wanted.

## Consequences

- One export path serves the app, the CLI and the optimised layout (INT-009, INT-014).
- `bp simulate` on 200 trials of the Dnipro project runs at about 1,400 trials per second on Seb's machine (release build). A 3-sample, 800-trial batch takes 0.5 s on 8 threads and 2.2 s on 1.
- The document holds simulation settings but not yet optimiser settings (typed in a later slice). `bullet_proof.optimiser` is carried as opaque JSON.
- Manifests support only `method: "list"`. Sampling methods (SCN-013) and the worker pool (ADR-0013) come later and will use the same `batch::run`.
