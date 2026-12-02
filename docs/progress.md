# Build progress

**Last updated:** 1 Dec 2026

How to use this page: work one step at a time. When a step is done, tick it, update the "Built so far" table if a requirement moved, and add a dated line to the log at the bottom. When the current component is finished, move it into "Built so far" and promote the next item from "Queued next".

Requirement IDs refer to [System requirements](System%20requirements%20426956904cb68111b8d4fdba1e468dac.md). ADRs are in [adr/](adr/).

## Built so far (state of the repository on 1 Dec 2026)

| Area | Requirements | Code | Status |
| --- | --- | --- | --- |
| Terrain: GLO-30 download and cache, site extent, terrarium tiles | MAP-001 to MAP-005 | `crates/bp-terrain`, `crates/bp-geo`, `crates/bp-net`, `crates/bp-app/src/layers.rs`, `tiles.rs` | done |
| OSM layers, buildings and imagery | MAP-009, MAP-011 (partial) | `crates/bp-geo/src/osm.rs`, `crates/bp-store/src/layers.rs` | partial |
| Vector import (GeoJSON natively; GeoPackage, Shapefile, KML and GPX through ogr2ogr) | INT-001 (import half), MAP-009 | `crates/bp-app/src/import.rs`, `crates/bp-store/src/features.rs` | done |
| Mission layers: areas of interest and assets with stored, hand-editable keep-out zones; Add AoI overlay; vertex editor | AST, MIS | `crates/bp-store/src/mission.rs`, migrations 0007 and 0010, `app/src/lib/panels/MissionOverlay.svelte`, `app/src/lib/map/vertexEdit.ts` | done (UI checked by type-check and build only) |
| RF nodes with N radios (comms or jam), archetypes, validation, power draw | JAM items | `crates/bp-world`, `crates/bp-store/src/nodes.rs`, migration 0006 | done |
| Quick propagation: free space, single knife-edge and buildings, k = 4/3 | RF-001 | `crates/bp-rf` | done |
| Live coverage maps: RSS, total, SINR, jamming; user bands; node preview | RF-013, JAM-013 | `crates/bp-app/src/rf/mod.rs` | partial (no per-link receivers or link parameters yet) |
| Store: PostgreSQL 17 with PostGIS 3.7 and TimescaleDB 2.32 in Docker Compose, 11 sqlx migrations; experiment, run and job tables and the `opt_iteration` hypertable | ADR-0002, ADR-0008, STO-002, STO-004 (optimiser runs only) | `docker/compose.yml`, `crates/bp-store` (`runs.rs`, migration 0011) | partial (not bundled; job table not used yet) |
| Placement optimiser: coverage problem over AoI reception points, weighted fitness with keep-out penalty, seeded PSO behind `Objective` and `Optimiser`; run panel with live progress, convergence plot, per-AoI table, past runs and Save as nodes | OPT-014, OPT-015, OPT-016, OPT-021 (coverage part), SIM-013, SIM-016 | `crates/bp-opt`, `crates/bp-app/src/opt.rs`, `app/src/lib/panels/OptimisePanel.svelte`, `app/src/lib/stores/opt.svelte.ts` | done (UI checked by type-check and build only) |
| Sionna RT adapter and container | RF-016 | `crates/bp-adapt-sionna`, `engines/sionna` | deferred (ADR-0009) |
| Svelte front end: 2D and 3D map, toolbar, panels | VIEW | `app/src` | partial |

**Not built yet:** NSGA; the bundled store (STO-001); the worker pool (ADR-0013); any export (INT-007, INT-012 to INT-014); the scenario document and JSON Schema (INT-010); native P.1812 or ITM propagation (RF-024); vehicles, simulation and replay.

The architecture page's "Status at 30 Nov 2026" lists an NSGA-II optimiser, MuJoCo backends, Monte Carlo and a learning environment. None of these are in this repository, so treat that list as out of date.

## Current component: areas of interest + PSO placement optimiser on PostGIS + TimescaleDB (all steps built; hand checks in the app outstanding)

**Goal:** the user adds several areas of interest (AoIs), each with its own keep-out buffer, and edits the generated keep-out shapes if needed. They then set up and run the placement optimiser from a panel at the bottom left of the map, and get back the best placement. Every iteration is recorded in a TimescaleDB hypertable, and the result can be saved as real RF nodes. This is the first slice of OPT-014 to OPT-016 and the first use of the run store in ADR-0008.

**Decisions (Seb, 1 Dec 2026):**
- An AoI is a polygon with a buffer in metres, which can be 0. The buffer is a **keep-out**: nodes may not be placed inside it. Coverage is measured over the AoI itself.
- The keep-out polygon is generated from the buffer, then stored and **editable**: vertices can be moved, added and removed. Any number of AoIs is allowed, each with its own buffer.
- The **Add AoI** button and the **setup and run panel** float over the bottom-left corner of the map.
- The PSO as specified (OPT-014, OPT-015) is enough for now. It will be extended or replaced later, so it sits behind an `Optimiser` trait, and the fitness sits behind an `Objective` trait.

Do one step per session.

- [x] **1. Add TimescaleDB to the dev store.** *(done 1 Dec 2026)*
  - Change the image in `docker/compose.yml` to one that ships PostGIS and TimescaleDB.
  - Add `0009_timescale.sql` (new) with `CREATE EXTENSION IF NOT EXISTS timescaledb`.
  - Add a note to the ADR-0008 design notes.

  *Done when:* a fresh volume applies every migration, `cargo test -p bp-store` passes, and `pg_extension` lists `postgis` and `timescaledb`. (STO-002)
- [x] **2. Store AoI keep-outs so they can be edited (back end).** *(done 1 Dec 2026)*
  - `0010_aoi_keepout.sql` (new) adds `keepout geometry(MultiPolygon, 4326)` and `keepout_edited boolean` to `user_feature`, and backfills them from `ST_Buffer`.
  - `crates/bp-store/src/mission.rs` gets three behaviours:
    - Setting the buffer regenerates the keep-out. If the keep-out was edited by hand, it refuses unless forced.
    - A buffer of 0 means no keep-out.
    - New `update_keepout` validates the geometry and marks the keep-out as edited.
  - `keepout_zones` and `keepout_violation` read the stored column instead of buffering on the fly.
  - Tauri commands: `set_layer_role` (gains `force`; used instead of a separate `set_aoi_buffer`), `update_keepout` and `regenerate_keepout`.

  *Done when:* store tests cover buffer 0, buffer 100 m (the zone contains the AoI), a hand edit surviving, and a refused regeneration without force.
- [x] **3. Add the bottom-left overlay with the Add AoI button and the AoI list.** *(built 1 Dec 2026; check by hand in the app)*
  - New `app/src/lib/panels/MissionOverlay.svelte`, placed bottom left inside the map canvas.
  - **Add AoI** starts the area sketch in `draw.ts` and saves the result as a new user layer with role `aoi`, buffer 0 and the name "AoI n".
  - Each AoI row shows its name, a buffer (m) input, show or hide, select and delete. If the keep-out was edited, the row asks before overwriting it.

  *Done when:* two AoIs with different buffers survive a project reload.
- [x] **4. Edit the vertices of AoI and keep-out polygons.** *(built 1 Dec 2026; check by hand in the app)*
  - New `app/src/lib/map/vertexEdit.ts`, following the handle pattern in `siteEdit.ts`:
    - drag a vertex to move it
    - drag a midpoint handle to add a vertex
    - Alt-click or Delete removes a vertex (at least 3 must remain)
    - Enter commits and Esc cancels
  - Committing calls `update_feature` for the AoI and `update_keepout` for the keep-out. Works in 2D only.

  *Done when:* edits to both polygons persist after a reload, the row shows "edited", and "Regenerate from buffer" restores the generated shape.
- [x] **5. Add the run schema in TimescaleDB.** *(done 1 Dec 2026)*
  - `0011_runs.sql` (new) adds plain `experiment`, `run` and `job` tables, and an `opt_iteration` hypertable with the columns `run_id`, `iter bigint`, `best_fitness`, `coverage`, `nodes_on` and `best_layout jsonb`.
  - `crates/bp-store/src/runs.rs` (new) holds the matching functions to create, append, list and read.

  *Done when:* a round-trip test writes 100 iterations and reads them back in order. (STO-004, STO-006)
- [x] **6. Build the problem and the coverage objective.** *(done 1 Dec 2026)* New pure crate `crates/bp-opt` with no I/O.
  - `Problem` holds:
    - reception points on a `bp_rf::Raster` grid inside each AoI, each tagged with its AoI
    - the threshold and receiver height
    - the site bounding box
    - the keep-out polygons
    - K and the radio archetype
  - `evaluate(layout)` returns total and per-AoI coverage, plus coverage at ±10 dB. It reuses `bp_rf::path_loss_db`.
  - Defines the `Objective` and `Optimiser` traits.

  *Done when:* on a flat DEM, one omni node gives the expected coverage radius to within one cell. (OPT-016)
- [x] **7. Write the particle swarm optimiser behind `Optimiser`.** *(done 1 Dec 2026)*
  - Each particle holds K × (lon, lat, on/off), and fitness is f = a1·coverage + a2·(K − M)/K.
  - Inertia falls from 0.9 to 0.4, and c1 = c2 = 1.05; all can be configured (O1).
  - Positions are clamped to the site, and keep-outs are enforced.
  - The random generator is seeded, so the same seed gives the same result.
  - A callback runs on every iteration.

  *Done when:* test V-28 passes, and the same seed gives an identical result. (OPT-014, OPT-015, SIM-016)
- [x] **8. Add the setup and run panel in the bottom-left overlay.** *(built 1 Dec 2026; back end checked on a real site, panel checked by type-check and build only)*
  - Fields: archetype, K, a1, a2, threshold, iterations, swarm size and seed, with **Run** and **Cancel** buttons.
  - New `crates/bp-app/src/opt.rs` provides `optimise_placement`. It loads the DEM, the AoIs and the keep-outs, and creates the experiment and the run. It runs the PSO on a blocking thread, writes every iteration to `opt_iteration` and emits progress events.
  - The best layout appears as ghost nodes with a per-AoI coverage table. **Save as nodes** creates them through `create_node`.

  *Done when:* a real site with two AoIs finishes in a few minutes, and no node lies inside a keep-out.
- [x] **9. Show results from the store.** *(built 1 Dec 2026; check by hand in the app)* The panel lists past runs. Choosing one draws its convergence plot and best layout from `opt_iteration` (SIM-013).

  *Done when:* reopening the project shows the same plot and layout.

Keep the reception grid coarse at first, around 50 × 50 points per AoI. Each evaluation runs one terrain profile per point per node, so the grid size drives the runtime.

## Deferred or waiting on a decision

- **O6, from Seb:** area-of-interest priority weights (OPT-019), the power and supply cost term (OPT-020) and per-area reporting (OPT-021). They wait until the formulation is supplied; step 6 tags each reception point with its AoI, so weights can be added there.
- **O1:** default PSO parameters. Start with the defaults above, then compare at P3.
- **S2:** default recording level per run type. For now an optimiser run records one row per iteration (best so far), not every particle.
- Later optimiser work: NSGA-II and NSGA-III (OPT-003), the exact max-coverage seed (OPT-011), the scenario ensemble (OPT-012), PSO against NSGA (OPT-017), and the worker pool (ADR-0013).

## Queued next

1. **Export the RF placement as GeoJSON (INT-014),** applied to the optimised layout, with INT-013 units and EGM2008 ellipsoidal heights (INT-012; the geoid grid needs an ADR first under INT-006).
2. **Bundled store spike (STO-001, ADR-0008 kill criterion):** PostgreSQL with PostGIS and TimescaleDB started per user on Windows and Linux without administrator rights.
3. **Native P.1812 or ITM propagation (RF-024)** behind the same interface as `bp-rf`, so the optimiser gains realism without changing its code.

## Log

- **1 Dec 2026:** Surveyed the requirements and the code, and wrote this page. Seb chose the PSO placement optimiser on PostGIS + TimescaleDB as the next component, with export after it.
- **1 Dec 2026:** Seb added the AoI requirements: several AoIs, a keep-out buffer in metres that is generated and then editable, and an Add AoI button with a setup and run panel at the bottom left of the map. The PSO stays as specified, behind a trait so it can change later. The steps were revised to the nine above.
- **1 Dec 2026, step 1 done:**
  - The dev store image is now `timescale/timescaledb-ha:pg17.12-ts2.32.1`, in a new volume `bp_tsdata`.
  - `0009_timescale.sql` enables TimescaleDB.
  - `BP_DB_PORT` overrides the host port. A Homebrew PostgreSQL 16 was already on 5432 on Seb's Mac, so it was verified on 5433 with `BP_DATABASE_URL=postgres://bp:bp@127.0.0.1:5433/bulletproof`.
  - Migrations 1–9 apply on a fresh volume, `cargo test -p bp-store` passes (2 tests, connected, not skipped), and `pg_extension` lists postgis 3.7.0 and timescaledb 2.32.1.
  - Next: step 2, stored and editable AoI keep-outs.
- **1 Dec 2026, steps 2 to 4 done:**
  - **Back end.**
    - `0010_aoi_keepout.sql` stores each mission feature's keep-out zone (`user_feature.keepout`, MultiPolygon) and `keepout_edited`.
    - `set_layer_role(…, force)` regenerates the zones. It refuses to replace a hand-edited zone unless forced, and does nothing when the role and buffer are unchanged.
    - `update_keepout` stores a hand-drawn zone. `regenerate_keepout` discards edits.
    - Reshaping a feature regenerates its zone unless the zone was edited.
    - The node placement check (`keepout_violation`) and the map both read the stored zones.
    - Asset layers use the same mechanism.
  - **Front end.**
    - `MissionOverlay.svelte` sits at the bottom left of the map. It has **+ Add AoI** (draws an area that becomes "AoI n" with buffer 0), and one row per AoI with show or hide, select, a keep-out buffer in metres, delete, **Edit area**, **Edit keep-out**, and **Regenerate** when the zone is edited.
    - Changing the buffer over an edited zone asks first, in both the overlay and the Properties panel.
    - `vertexEdit.ts` works in 2D with the Select tool: drag a vertex; drag a midpoint to add one; Alt-click, or select and press Delete, to remove one (each ring keeps 3 or more); Enter or **Save** saves; Esc or **Cancel** cancels.
    - Double-clicking an AoI or asset area, or a keep-out zone, also starts editing it.
  - **Verified.**
    - `cargo +stable test --workspace` passes with the database connected. The new `aoi_keepout` test covers buffer 0, a 100 m zone (90 m inside, 110 m outside), a hand edit surviving an AoI reshape, refusal without `force`, and regeneration with it.
    - `npm run check` reports 0 errors and `npm run build` succeeds.
    - The UI has **not** yet been exercised in the running app. Do that first next session: draw two AoIs, set buffers, edit both polygons, reload.
  - **Environment notes** (superseded by the cross-platform fix below).
    - The store tests skip silently when the database is unreachable; `--nocapture` shows "skipping".
  - Next: step 5, the run schema.
- **1 Dec 2026, dev setup made cross-platform:**
  - `just db-up` failed on Seb's Mac because a Homebrew PostgreSQL holds 5432. The dev store now publishes **127.0.0.1:55432** by default, so it does not clash with a local PostgreSQL on any OS.
  - `BP_DB_PORT` is the one override: compose publishes on it and `bp_store::database_url()` builds the URL from it. `BP_DATABASE_URL` still wins when set.
  - `rust-toolchain.toml` pins stable, because Tauri needs rustc 1.92 or later and a nightly or older default toolchain fails. Plain `cargo` now works; `cargo +stable` is no longer needed.
  - `justfile`: recipes run in PowerShell on Windows. `dev` has a Windows variant, and its display fallback (GNU `find -printf`, X11 and Wayland sockets) now runs only on Linux. Before, it exited with "no display found" on macOS.
  - Verified on macOS: plain `just db-up` starts on 55432 with the existing data, and plain `cargo test --workspace` passes with the store connected. Windows and Linux are not yet run.
- **1 Dec 2026, steps 5 to 9 done:**
  - **Step 5, run schema.** `0011_runs.sql` adds `experiment`, `run` (status `running`, `done`, `cancelled` or `failed`, with `result` and `error`), `job` (for the worker pool; not used yet) and the `opt_iteration` hypertable, partitioned on `iter`. `bp-store/src/runs.rs` creates, appends, finishes, lists, reads and deletes. A run left `running` after a crash is marked `failed` ("interrupted") the next time runs are listed or started.
  - **Step 6, problem and objective.** New pure crate `bp-opt`.
    - `Problem` lays out reception points on a regular grid over each AoI's bounding box (points per side is a setting), keeps those inside the AoI and tags each with its AoI.
    - A point is covered when the strongest switched-on node reaches it at or above the threshold. Received power is EIRP minus the Quick model's path loss (`bp_rf::path_loss_db`) minus the sector pattern loss. Terrain only: buildings are left out to keep evaluations fast.
    - `evaluate` reports coverage at the threshold and at ±10 dB, overall and per AoI, the nodes on, and how many sit in a keep-out zone.
    - `Objective` and `Optimiser` are traits. `WeightedCoverage` is f = a1·coverage + a2·(K − M)/K, minus 2 per switched-on node inside a keep-out zone. Any feasible layout scores 0 to 2, so a single violation ranks below every feasible layout. This is the "penalised" option from the architecture page.
  - **Step 7, PSO.** `bp_opt::Pso`: each particle holds 3 values in [0, 1] per node (across, up, on at 0.5 or above). Inertia falls from 0.9 to 0.4 and c1 = c2 = 1.05 (O1 defaults), with velocity capped at 0.2 of the region per step. Particles are evaluated in parallel, but all random numbers come serially from one SplitMix64 generator. The result is therefore identical for any thread count (SIM-016). The generator is written in the crate, so no new dependency was needed (no `rand_chacha`, no INT-006 ADR).
  - **Step 8, run panel.** `OptimisePanel.svelte` sits in the bottom-left overlay under the AoI list.
    - **Settings:** node archetype and radio, max nodes K, threshold, the two weights, iterations, swarm size, points per side, seed and receiver height.
    - **Run and Cancel.** Progress shows on a bar and a live plot, and the best layout so far appears as amber markers on the map.
    - `opt.rs` (`optimise_placement`, with the headless core `run_placement`) loads the DEM, the AoIs and every stored keep-out zone, then records the experiment and run. It runs the PSO on a blocking thread and writes every iteration to `opt_iteration` through a channel. It emits `opt_progress` and stores the result with its model card. Only one run at a time.
    - **Save as nodes** checks every site first (inside the site, outside keep-outs), then creates the archetype's nodes: all or none.
  - **Step 9, results from the store.** The panel lists past runs. Choosing one reads its iterations from the hypertable for the convergence plot (fitness and coverage), shows the per-AoI table and draws its best layout. Hide and Delete are on the result card.
  - **Verified.**
    - `cargo test --workspace` passes with the database connected (no skips): `run_round_trip` (100 iterations written out of order come back in order), `coverage_radius` (flat-ground disc radius within one cell), `keepout_is_penalised`, and `v28_pso_sanity`. V-28 covers the optimum within one point spacing of the centre, M = 1 of K = 3, and the same seed giving the identical result.
    - The opt-in end-to-end test `placement_e2e` ran on Seb's real site with two AoIs (338 reception points). At −90 dBm one node covers both AoIs. At −50 dBm the swarm improves fitness from 0.908 to 0.953 (coverage 98.5 %, 1 node). A full 100-iteration run takes 0.3 s, and no node lands in a keep-out zone (checked against PostGIS).
    - Run it with: `BP_OPT_PROJECT=<id> [BP_OPT_THRESHOLD=-50] cargo test -p bp-app -- --ignored --nocapture placement_e2e`
    - `npm run check` reports 0 errors and `npm run build` succeeds. `cargo clippy` is clean on the new code.
    - **Not yet exercised in the running app:** the panel, the live progress, the amber markers and Save as nodes. Do that first next session, together with the step 3 and 4 checks.
  - **Environment note.** Docker Desktop hung (its API returned 500) after the Sionna build and had to be restarted. Sionna is set aside for now: its image points Dr.Jit at the x86-64 `libLLVM` path, so it fails on Apple Silicon.
  - **Next:** the queued INT-014 GeoJSON export of the optimised layout, or O6 (AoI weights, power term) once Seb supplies the formulation.

