# Build progress

**Last updated:** 5 Dec 2026

How to use this page: work one step at a time. When a step is done, tick it, update the "Built so far" table if a requirement moved, and add a dated line to the log at the bottom. When the current component is finished, move it into "Built so far" and promote the next item from "Queued next".

Requirement IDs refer to [System requirements](System%20requirements%20426956904cb68111b8d4fdba1e468dac.md). ADRs are in [adr/](adr/).

## Built so far (state of the repository on 5 Dec 2026)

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
| Drone-wave simulation with jamming: FPV and fixed-wing drones (A0 to A5), link model with FM capture and digital rate steps, link-loss responses, seeded Monte Carlo with P(protect), traces in a hypertable, Simulate panel and replay bar | THR-001 to THR-004, THR-006, THR-008, THR-013, THR-015, VEH-007, VEH-008, RF-002 to RF-006, RF-027 to RF-029, SIM-002, SIM-004, SIM-005, SIM-007, SIM-013, SIM-016, MIS-001, VIEW-005, VIEW-007 (first slices) | `crates/bp-sim`, `crates/bp-app/src/sim.rs`, `crates/bp-store/src/sim.rs`, migration 0012, `app/src/lib/panels/SimulatePanel.svelte`, `ReplayBar.svelte`, `app/src/lib/stores/sim.svelte.ts`, ADR-0014 | done (UI checked by type-check and build only) |
| Reactive drone routing: seeded weave waypoints, detour on sensed J/N with side probing and memory of hot areas; no prior knowledge of jammers | THR-012 (partial); THR-017 and THR-018 not modelled | `crates/bp-sim/src/drone.rs` (`Nav`, `Avoid`), `engine.rs` | done |
| EGM2008 geoid: 2.5′ grid fetched once, cached, clipped per project with the terrain | INT-012, ADR-0015 | `crates/bp-store/src/layers.rs`, migration 0014, `crates/bp-app/src/layers.rs` | done (V-40 independent check outstanding) |
| Scenario document: GeoJSON FeatureCollection + `bullet_proof`, INT-013 names, Z ellipsoidal, canonical form and hash, JSON Schema; export of the scenario, the placement and an optimised layout; import | SCN-009, SCN-010, INT-007 to INT-010, INT-012 to INT-014, ADR-0016 | `crates/bp-doc`, `crates/bp-exp/src/doc.rs`, `crates/bp-app/src/doc.rs`, `docs/schema/` | done (UI checked by type-check and build only) |
| Headless runs: `bp` CLI (simulate, batch, export, import, schema); manifest batches on a bounded thread pool, identical output at any thread count | SIM-014 (CLI part), SIM-016, SIM-018, SCN-013 (`list` only) | `crates/bp-exp`, `crates/bp-cli` | done (worker pool, ADR-0013, not yet) |
| Attenuation slider: flat dB or dB/km excess loss on every path, on the map, the legend and the model card; recorded with optimiser and simulation runs and in the scenario document (schema 0.2.0) | VIEW-008, V-45 | `bp_rf::Excess` on `Surface`, `CoverageSettings.attenuation`, `OptSettings`, `bp_sim::Scenario`, `RfAnalysisPanel.svelte` | done (UI checked by type-check and build only) |
| Z slider: receiver height above ground or an AMSL level slice (masked below the surface), `[` and `]` stepping at a user-set spacing, per-level cache; 0.07 s per level on terrain and 0.40 s with buildings at 5 × 5 km, 250 × 250 cells, 4 emitters (release) | VIEW-009, V-46 | `bp_rf::RxHeight`, `received`, `assets.svelte.ts` (`stepZ`, level cache) | done (UI checked by type-check and build only) |
| J/S map against a red drone link: jammers in the link's channel over the wanted signal from the operator at a launch site, for a drone at the Z height; command and GNSS links; contour at the link's breaking J/S | RF-002, RF-007 (map part) | `product: "js"` in `crates/bp-app/src/rf/mod.rs` (`JsMap`, `prepare`), RF panel | done (UI checked by type-check and build only) |
| Vertical cross-section ("curtain") along a drawn line: every height from the lowest ground to 500 m above the highest, one profile sampling per column (`bp_rf::loss_levels`); height slider linked to the map's AMSL slice, readout along the level, hover values | VIEW-002 (partial) | `cross_section` command, `app/src/lib/panels/CrossSection.svelte`, `stores/section.svelte.ts` | done (UI checked by type-check and build only) |
| Sionna RT adapter and container | RF-016 | `crates/bp-adapt-sionna`, `engines/sionna` | deferred (ADR-0009) |
| Svelte front end: 2D and 3D map, toolbar, panels | VIEW | `app/src` | partial |

**Not built yet:** NSGA; the bundled store (STO-001); power supply (PWR-002 to PWR-006, PWR-010, PWR-016); the physics library (PHY-001 to PHY-008); node and slot designs (JAM-017 to JAM-022); the worker pool (ADR-0013); schema migration between major versions (INT-010); optimiser settings typed in the document; native P.1812 or ITM propagation (RF-024); blue vehicles, convoys and weather; campaign levels (THR-009 to THR-016); A6 swarms.

The architecture page's "Status at 30 Nov 2026" lists an NSGA-II optimiser, MuJoCo backends, Monte Carlo and a learning environment. None of these are in this repository, so treat that list as out of date.

## Current component: drone-wave simulation with jamming (all steps built; hand checks in the app outstanding)

**Goal:** red FPV (multirotor) and fixed-wing drones fly at the protected asset in waves. The jam radios on the map act on the links each drone depends on, and each drone reacts to losing a link as its autonomy level dictates. Many seeded trials give P(protect) with an interval. One or more trials are recorded in TimescaleDB and replayed on the map.

**Decisions (Seb, 2 Dec 2026):**
- Scope: a single run, replay and Monte Carlo P(protect). Levels and campaign come later.
- Target: layers with the `asset` role, with a standoff radius set in the simulation settings. With no asset layer, the areas of interest are used.
- Link model: the full analog and digital curves (RF-027, RF-028): FM capture, packet error per rate step with a sharp threshold, rate steps, throughput and latency. All are user-settable data labelled generic (RF-029).

- [x] **0. ADR-0014, the simulation core** *(done 2 Dec 2026)*. In-process engines run on one fixed-step, multi-rate clock, and the ADR writes down the quantities each engine exchanges. Closes C1 for this slice.
- [x] **1. Link model** (`bp-sim/src/link.rs`) *(done 2 Dec 2026)*. Tests: V-1 (4.24 km), V-2 (+7.5 dB), V-5 (−3 dB; 0.1 time in band), V-11 (+3 dB), FM capture, and digital rate steps with processing gain.
- [x] **2. Vehicle models** (`vehicle.rs`) *(done 2 Dec 2026)*. Point-mass multirotor and bank-to-turn fixed-wing, behind `Physics`. Tests: turn radius V²/(g·tan φ) within 5 %, never below stall, a multirotor stops on its waypoint, and it holds station in wind.
- [x] **3. Drones and engine** (`drone.rs`, `engine.rs`) *(done 2 Dec 2026)*. Six generic profiles: FPV A0, A1, A4 and A5 (fibre); fixed-wing A2 (GNSS) and A3 (inertial fallback). Tests:
  - V-4: burn-through on the way home, at the analytic distance within one RF step.
  - V-7: the A5 drone is unaffected by jamming.
  - A0 is stopped by jamming, while A4 switches to terminal homing and leaks.
  - V-6: the same seed gives an identical trial.
- [x] **4. Monte Carlo** (`montecarlo.rs`) *(done 2 Dec 2026)*. Tests: the Wilson interval against a hand value, and identical trials and summary on 1 and 4 threads (SIM-016).
- [x] **5. Store** (migration `0012_sim.sql`, `bp-store/src/sim.rs`) *(done 2 Dec 2026)*.
  - New `sim_sample` hypertable on simulated time, and a `sim_event` table.
  - `list_runs` and `fail_unfinished_runs` now take the experiment kind, so a running simulation is not marked failed when optimiser runs are listed.
- [x] **6. App command** (`bp-app/src/sim.rs`) *(done 2 Dec 2026)*: `simulate`, `cancel_simulation`, `list_sim_runs`, `sim_trace` and `drone_profiles`. Only one simulation runs at a time, and it is independent of the optimiser.
- [x] **7. Simulate panel** *(built 2 Dec 2026; check by hand in the app)*. It sits in the bottom-left overlay under "Optimise placement".
- [x] **8. Replay** *(built 2 Dec 2026; check by hand in the app)*. `ReplayBar.svelte` at the bottom of the map, plus map layers for tracks, operators and drones coloured by state.

## Previous component: areas of interest + PSO placement optimiser (done 1 Dec 2026)

All nine steps are built; the details are in the log below. **Still to check by hand in the app:** the AoI overlay, the vertex editor, the optimiser panel, the amber markers and Save as nodes.

Keep the reception grid coarse at first, around 50 × 50 points per AoI. Each evaluation runs one terrain profile per point per node, so the grid size drives the runtime.

## Deferred or waiting on a decision

- **O6, from Seb:** mostly answered on 5 Dec 2026 (D23, D24, D29). The formulation is in [Optimisation problems](Optimisation%20problems.md) (P4). Still open: default weights between layering, depth, power and diversity, and the layering margin per band (proposals there).
- **Open from 5 Dec 2026** (defaults proposed in [Optimisation gaps and questions](Optimisation%20gaps%20and%20questions.md)):
  - O8: where time-to-effect comes from.
  - O9: whether a slot can change band during a mission.
  - O10: the duty-cycle assumption for endurance.
  - O11: the format for importing measured data.
  - Y1: confirm the reference pattern and isolation constants against ITU-R F.1336-5 and M.2244.
  - O12: default thresholds for distinct alternative layouts, and how many to return.
  - The tier of JAM-011 (S, P3) against OPT-029 (F, later), which overlap.
- **O1:** default PSO parameters. Start with the defaults above, then compare at P3.
- **S2:** default recording level per run type. For now an optimiser run records one row per iteration (best so far), not every particle.
- Later optimiser work: NSGA-II and NSGA-III (OPT-003), the exact max-coverage seed (OPT-011), the scenario ensemble (OPT-012), PSO against NSGA (OPT-017), and the worker pool (ADR-0013).

## Queued next

Proposed order after the 5 Dec 2026 requirements (v2.5); Seb to confirm or reorder. Blue vehicles are deferred (Seb, 5 Dec 2026). VIEW-008 and VIEW-009 were built on 5 Dec 2026 (log below).

0. **Hand-check pass in the running app** of everything marked "UI checked by type-check and build only", fixing what breaks. Needs the dev sites recreated first (the dev database volume was found empty on 5 Dec 2026).
1. **Power supply (PWR-002 to PWR-006, PWR-010, PWR-016):** power stations, generators, batteries, cable runs, unmet draw and endurance; the last P1 acceptance item that needs no new decision.
2. **Physical consistency foundation (PHY-001 to PHY-008):** a pure `bp-phys` crate with unit-typed quantities and the equation register's first equations, each with its oracle test (PHY-008). Then fix the audit findings in [Physics model and governing equations](Physics%20model%20and%20governing%20equations.md), section 2:
   - A1: check derived values on import (V-47).
   - A2: gain against beamwidth (V-48).
   - A4: per-slot efficiency, idle draw and duty cycle (V-51).
   - A5: Shannon bound and derived processing gain (V-53).
   - A7: derived multirotor and fixed-wing limits (V-55).
3. **Node and slot designs (JAM-017 to JAM-022):**
   - A design editor with saved designs and generic templates.
   - Elevation patterns and downtilt (RF-031).
   - Co-site isolation and alerts (V-50).
   - Building power set by hand, singly or by area (PWR-013 to PWR-015).
4. **Layering in the optimiser (OPT-022 to OPT-028):**
   - Band plan and threat-derived band weights (THR-020, THR-021).
   - Summed-power layering over areas (V-49), and depth along approaches (V-54).
   - Power as a weighted trade, diversity penalty, fixed bearings as variables, co-site constraint.
   - Design inventory per run (tickbox, exact or maximum counts, budget type) and joint design-to-site assignment (OPT-031, OPT-032, OPT-035; V-57 to V-59).
   - A user-set number of distinct alternative layouts, each explained, as a decision aid (OPT-030, OPT-033; V-56); per-node alternative sites (OPT-034).
   - Then the exact candidate-site solver (OPT-011) on the same objectives.
5. **Bundled store spike (STO-001, ADR-0008 kill criterion):** PostgreSQL with PostGIS and TimescaleDB started per user on Windows and Linux without administrator rights.
6. **Native P.1812 or ITM propagation (RF-024)** behind the same interface as `bp-rf`, so the optimiser gains realism without changing its code.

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
- **2 Dec 2026, drone-wave simulation (steps 0 to 8) done:**
  - **Seb's decisions:** see the current component above (scope, target, full link curves).
  - **Model** (new pure crate `bp-sim`; ADR-0014):
    - Each RF step (2 Hz by default) evaluates every link of every flying drone from its current position.
    - Receivers: the command link and GNSS are received on the drone, and video at the operator, who stands at the launch point. So jamming near the asset hits the command link hardest, and burn-through falls out of the geometry.
    - J/S per RF-002. Barrage power is spread over its band, and a sweep counts its time in band (RF-003). Jammers are summed in linear power.
    - Analog links use FM capture and a quality curve. Digital links use processing gain (hopping, GNSS), sharp packet-error curves per rate step, throughput and latency.
    - A link is up with probability equal to its quality (RF-006). After its failsafe timer the profile's response applies (THR-003, FLT-010): hover or loiter, return to launch, land, crash, inertial navigation with drift, or autonomous terminal homing.
    - Wind is constant. Height is held above ground.
  - **Generic profiles**, labelled generic (LEG-002, T10):
    - A0: FPV with analog video and a fixed 868 MHz command channel. Crashes on link loss.
    - A1: FPV with a hopping command link and digital video. Lands or crashes on link loss.
    - A4: FPV with the same links as A1, but switches to terminal homing on link loss.
    - A5: fibre-optic FPV with no RF links.
    - A2: fixed-wing on GNSS waypoints. Loiters while GNSS is lost.
    - A3: fixed-wing that falls back to inertial navigation, drifting 0.5 m/s.
  - **Scoring:**
    - P(protect) counts trials in which no RF-addressable drone came within the standoff, with a Wilson 95 % interval. RF-immune leakage is reported as a separate residual (THR-015).
    - Every failsafe is attributed to **jamming** only if the link would have held without jamming at that moment; otherwise it is attributed to **range or terrain**. This was added after the real-site run below showed terrain cutting video links with no jammer present.
  - **Store:**
    - Run kind is `simulation`. The summary, the per-trial counts and the per-drone outcomes of the recorded trials go in `run.result`.
    - Samples go to the `sim_sample` hypertable, and the event log to `sim_event`.
    - Only the first *Replayable* trials (default 1) keep traces (S2).
  - **UI:**
    - The Simulate panel holds the drone types and counts, bearings, spread, jitter, launch distance, spacing, optional height and speed overrides, standoff, duration, wind, operator height, trials, seed and the number of replayable trials.
    - It shows P(protect), a per-drone-type table (leaked, stopped by jamming, lost to range, held off), the outcomes of the replayed trial, the model card and past runs.
    - The replay bar has play, pause, step, 1–64× speed, a scrubber and the event log. On the map, drones are coloured green (flying), purple (link down), orange (autonomous), yellow (hover or return), grey (down) and red (leaked), with operators as red-ringed dots.
  - **Verified:**
    - `cargo test --workspace` passes with the database connected and nothing skipped: 15 `bp-sim` tests, and the new `sim_trace_round_trip` store test.
    - Clippy is clean.
    - `npm run check` reports 0 errors and `npm run build` succeeds.
    - The opt-in `sim_e2e` passed on Seb's real site, which has two AoIs, no asset layer and two portable jammers. The wave was 6 drones, one of each profile, from 2.5 km on 3 bearings, 40 trials, in about 0.1 s:
      - With **no jammers**, A1 is lost 40/40 and A0 20/40, all attributed to range or terrain (the operator's 2 m antenna loses video behind terrain). Nothing is credited to jamming.
      - With the **project's jammers**, A0 leaks 7/40.
      - With a **strong generic 4-band jammer** added at the target, A0 leaks 0/40 (40 by jamming) and A2 is held off 40/40 by GNSS denial. A3, A4 and A5 still leak, as the autonomy ladder says they should.
      - P(protect) stays 0 because of the A3 and A4 drones, which is the "honest limit of jamming" (ConOps L6).
    - Rerun it with `BP_SIM_PROJECT=<id> cargo test -p bp-app -- --ignored --nocapture sim_e2e`.
    - **Not yet exercised in the running app:** the Simulate panel, the replay bar and the map layers.
  - **Next:**
    - Check the panel and replay by hand: give a layer the asset role, place a jammer node, run 50 trials, scrub.
    - Then either the queued INT-014 export, or levels L1 to L8 as data files (THR-009, THR-010).
- **4 Dec 2026, launch sites and placement siting:**
  - **Request (Seb):** define launch sites, or attack directions when the launch sites are outside the boundary. In placement, reward sites with power (known or inferred) and height, such as a tall building with power or a substation, and penalise trees; one run had put a node in trees.
  - **Launch sites** (THR-008):
    - New user-layer role `launch` (migration `0013_launch_role.sql`), with no keep-out buffer. Add one with **+ Launch site** in the Simulate panel (click the map), or give any drawn point the role "Drone launch site" in Properties. They appear in the new "Drone launch sites" layer group, in red.
    - Each wave now has an origin: **threat directions** (bearing, spread, distance, as before) or **launch sites**. A launch-site wave uses the ticked sites in turn (none ticked means all) with a random scatter (default 30 m). The operator stands at the launch point, as before. Several waves can be set up, each with its own start time.
    - A launch site outside the site extent is refused with a message to use a threat direction instead. A drawn area launches from the middle of its outline.
    - Test: `launch_sites_are_used_in_turn` (sites used in turn within the scatter, the site filter, and an error when a launch-site wave has no sites).
  - **Placement siting** (OPT-020, `bp-opt/src/siting.rs`):
    - Buildings, power features and tree areas from OSM are rasterised once over the site at about 10 m cells into roof height, a power credit and tree cover.
    - **Height:** a node on a building stands on its roof, so its antenna height is the radio height plus the building height (9 m when OSM has none). This raises coverage through the propagation model rather than through a bonus. It can be switched off ("Nodes on roofs").
    - **Power:** generic credits per OSM `power` tag: substation, plant and generator 1.0; transformer 0.9; building (mains inferred) 0.7; minor line and pole 0.6; cable 0.5; line 0.3; tower 0.2. Full credit within 30 m, falling to none at the reach (default 300 m; buildings reach only 50 m).
    - **Trees:** wood and forest 1.0, tree row 0.6, scrub 0.3.
    - Fitness is now a1·coverage + a2·(K − M)/K + a3·power − a4·trees, with power and trees averaged over the switched-on nodes. Defaults: a3 = 0.1, a4 = 0.2. The keep-out penalty is now a1 + a2 + a3 + a4 + 1 per node, so it still outweighs everything else.
    - The Optimise panel has fields for the power weight, tree penalty, power reach and roofs, and the result lists each node's roof height, power credit and tree cover. The model card states the credits and feature counts.
    - Test: `siting_power_trees_and_roofs` (a substation site gets full credit, which halves at 165 m; trees are penalised; a 30 m roof raises coverage).
  - **Fix found on the way:** the real-site `sim_e2e` credited one A0 loss to jamming with no jammers present. A marginal link (quality around 0.6) can draw several downs in a row on its own, and the old test ("would be up more than half the time without jamming") then blamed jamming. Jamming is now the cause only when it takes away more link quality than range and terrain do, so it is never the cause without jammers in band.
  - **Verified:**
    - `cargo test --workspace` passes with the database connected and nothing skipped (16 `bp-sim`, 4 `bp-opt`, 5 store tests). Migration 13 is applied. Clippy shows only the existing `bp-terrain` warning.
    - `npm run check` reports 0 errors and `npm run build` succeeds.
    - `placement_e2e` on Seb's site: 100 % coverage with 1 node, which landed on a 9 m building with full power credit and no trees (0.7 s).
    - `sim_e2e` on Seb's site: with no jammers, nothing is credited to jamming. A strong 4-band jammer at the target takes A0 from 5/40 leaked to 0/40 and holds A2 off 40/40. A3, A4 and A5 still leak.
    - **Not yet exercised in the running app:** + Launch site, the per-wave origin and site ticks, and the new Optimise fields and site table.
  - **Environment note:** Docker Desktop hung again and `docker desktop restart` hung with it. Quitting the hung `com.docker.backend` and reopening Docker fixed it; PostGIS came back on 55432 and Sionna stays stopped.

- **4 Dec 2026, node height (Z) and moving optimised nodes:**
  - **Request (Seb):** move nodes after the optimiser places them; give nodes a Z, such as a node on top of a building, and check whether the optimiser accounts for it.
  - **Found:** the optimiser already put nodes on roofs (siting, above), but a node stored only its mast height. "Save as nodes" dropped the roof, the drone simulation ignored it, and live coverage lifted a node only because the building raster happened to lie under it. Saved nodes could be dragged (2D, Select); the amber result markers could not.
  - **Decisions (Seb, 4 Dec 2026):**
    - Node height = **mount + mast**. The mount (`mount_m`) is the structure the node stands on, such as a roof; 0 on the ground. JAM-014 limits the mast only. The antenna is `mount_m + height_agl_m` above the terrain (`Node::antenna_agl_m`). INT-012's `height_agl_m` export property will be this sum.
    - Amber markers can be dragged before saving, and the layout is rescored on drop.
  - **Model** (`bp-world`): `mount_m` with a serde default of 0, so stored specifications load unchanged (no migration); validated 0 to 500 m.
  - **Propagation** (`bp-rf::path_loss_db`): the transmitter now stands at terrain + its full antenna height, not on top of the building raster. Coverage, the optimiser and the simulation follow one rule. Receivers still stand on the surface.
  - **Mount source:** for a mast, it is the tallest OSM building under the point (`Store::building_height_at`; 9 m when untagged, as in siting). It is set on create, on move (including while dragging, for live coverage) and on "Save as nodes" (0 when the run had "Nodes on roofs" off). Vehicles and aircraft stay at 0. It can be edited in the node editor ("Mount / roof", with "from building"); moving the node resets it to the building under the new position.
  - **Simulation:** jammers use the antenna height, so a jammer on a roof is simulated on the roof.
  - **Editing a layout:** `score_layout` rescores a hand-edited layout with the run's settings against the project as it is now. Nothing is stored. The panel shows the new coverage and the fitness change, and has Reset. Save as nodes uses the edited positions.
  - **Behaviour change:** a node stored before today has mount 0. Live coverage used to lift such a node onto a roof under it, and now leaves it on the ground until it is moved or "from building" is pressed.
  - **Verified:**
    - `cargo test --workspace` passes with the database connected (new: the mount limit and old specs loading; a roof transmitter in a building raster).
    - `placement_e2e` passes on both dev projects: rescoring the best layout reproduces its fitness exactly, and moving the nodes about 220 m north lowers it (1.067 to 1.022 and 1.067 to 1.037).
    - `npm run check` reports 0 errors and `npm run build` succeeds. Clippy reports nothing new.
    - **Not yet exercised in the running app:** dragging amber markers, the rescored panel line, the Mount field and "from building".
- **4 Dec 2026, launch-site default, reactive routing, geoid, scenario document and headless batch** (Seb's decisions today: routing reactive only; config = a first slice of the scenario document; batch = CLI and manifest first, worker pool later; geoid cached per project; launch sites the default origin):
  - **Requirements:** VIEW-008 (attenuation slider as a weather proxy) and VIEW-009 (height slider, stepped level by level) added with V-45 and V-46; queued above.
  - **Launch sites:** they were working, but every wave started on "threat directions". Waves now follow the launch sites whenever the project has any, unless the user picked the origin by hand; deleting the last site switches them back.
  - **Routing** (`bp-sim`): each drone weaves through seeded waypoints and knows nothing of the jammers. When J/N on a receiver on the drone reaches the profile threshold, it turns 60° to a random side, switches side if J/N rises faster, goes round the area ahead and remembers it. The A5 fibre drone never evades. Routing draws come from a per-drone stream, so the other draws are unchanged. Tests: corridor, detour (mean closest approach about 310 m against 140 m flying direct) and seeding; V-4 flies direct.
  - **Geoid** (ADR-0015): N = 45.28 m at the Sussex site and 20.34 m at Dnipro. V-40 against an independent reference is still to do.
  - **Scenario document** (`bp-doc`, ADR-0016): schema 0.1.0 in `docs/schema/`.
    - In the app: "Import scenario…" on the toolbar (adds nodes, layers and launch sites, and takes over the simulation settings); "Export placement" in RF nodes; "Export scenario" in Simulate; "Export" on an optimiser result (with hand edits).
    - Files go to Downloads.
  - **Headless** (`bp-exp`, `bp-cli`): the simulation pipeline moved out of `bp-app` into `bp-exp`, and the app calls it. Commands: `bp simulate`, `bp batch` (manifest `list`, `summary.csv`, one output document per sample), `bp export`, `bp import`, `bp schema`. A35 is amended: `bp-exp` and `bp-cli` use the store too.
  - **Verified:**
    - `cargo test --workspace` passes; clippy is clean apart from the existing `terrarium.rs` warning.
    - `npm run check` reports 0 errors and `npm run build` succeeds.
    - `sim_e2e` passes on Dnipro.
    - `doc_roundtrip_e2e` passes on both dev projects: Z = AMSL + N to 2 mm, and the app's inputs and the document's give identical summaries. Export → import into a scratch project → export gives the same features apart from ids.
    - `bp batch` over 3 samples gives a byte-identical `summary.csv` at `--threads 1` and `--threads 8`. 800 trials take 0.5 s on 8 threads (release build).
  - **Not yet exercised in the running app:** the new buttons and the import notice; whether the Downloads save works on Windows and Linux.
  - **Worth a look:** with the current Dnipro nodes and the test waves, P(protect) is 0 (one RF drone leaks in every trial). The app and the CLI agree, so this is the scenario, not the pipeline. Check the nodes' coverage of the approach routes in the app.
- **5 Dec 2026, export fix, Import and Export menus:**
  - **Export bug (Seb):** export did nothing on the Zaporizhzhia site (`0b4794b2…`). That project's terrain was loaded before ADR-0015, so it had a DEM but no geoid raster, and the export stopped with "reload the terrain". The error only showed in the status bar, which hides overflow and styles every notice red.
    - Fix: `layers::ensure_geoid` clips EGM2008 into the project on the first export that needs it (from the cached grid; downloaded once if not cached); `Store::has_geoid`. Ignored test `geoid_backfill` (env `BP_GEOID_PROJECT`) passes on that project, which now has its geoid.
  - **Import ▾ and Export ▾ menus** on the toolbar replace the separate buttons (the Export on an optimiser result stays, as it is per run):
    - Import: map layers; scenario added to the site; scenario replacing the site's nodes, areas, assets and launch sites (second click to confirm); simulation settings only (new command `scenario_settings`, takes a scenario document or a bare settings JSON).
    - Export: RF node placement; optimised layout (the selected run, with hand moves); full scenario; simulation settings as JSON (the form `bp export --settings` and batch `params` take).
    - Outcomes show in a toast over the map: successes fade after 8 s, failures stay until dismissed.
  - **VIEW-008 (attenuation slider) and VIEW-009 (Z slider)** are still queued, not built; Seb looked for the slider in the app.
  - **Discussed:** simulation-in-the-loop placement over a scenario ensemble, and where RL (PufferLib) fits. Followed up in the entries below.
- **5 Dec 2026, optimisation problems, physics audit, requirements v2.5 (docs only, no code changed):**
  - **New pages:**
    - [Optimisation gaps and questions](Optimisation%20gaps%20and%20questions.md): 12 gaps and 18 questions, now holding Seb's answers, what each changed and what is still open.
    - [Optimisation problems](Optimisation%20problems.md): P1 to P10 with notation; P4 is the core problem.
    - [Physics model and governing equations](Physics%20model%20and%20governing%20equations.md): the equation register (EQ-*). It classifies each quantity as an independent input, a derived quantity or a constrained input, and audits the code (A1 to A12).
  - **Seb's decisions (D23 to D29):**
    - D23: layering is the summed in-band jamming power over each area of interest and in depth along the approaches.
    - D24: power against layering is a weighted trade, with a penalty for putting nodes on the same building or power source.
    - D25: directional antennas hold a fixed bearing.
    - D26: configuration is constrained by physics: with V = IR, a user cannot set all of V, I and R.
    - D27: node and slot designs are configurable and saved, starting from generic templates.
    - D28: survivability is an objective later.
    - D29: the band plan is fixed ranges the user supplies, with the bands to deny and their weights derived from the threat mix.
  - **Research for Q7 (which strategy goes with which antenna type):** a convention, not hardware. The limits are the amplifier's instantaneous bandwidth and the antenna's operating band, and a follower needs a receiver on the node (JAM-019).
  - **Requirements v2.5:**
    - New section 14b, PHY-001 to PHY-008.
    - New: JAM-017 to JAM-022, PWR-013 to PWR-017, THR-020, THR-021, RF-031, RF-032, OPT-022 to OPT-029.
    - Amended: JAM-001, JAM-002, JAM-013, PWR-001, VEH-007, VEH-008, OPT-019, OPT-020.
    - Terms added: layering, slot, band plan, time-to-effect, derived quantity.
    - Decisions D23 to D29; open items O8 to O11 and Y1; O6 partly closed; M1 updated.
    - V-47 to V-55 added, each with a hand-checked figure.
  - **Other pages:**
    - Architecture v2.5: function F19 (physics library), principle A38 (physics is code, configuration is input), node and slot designs and the band plan in the data model, the layering, co-site and power models, decisions D23 to D29.
    - ConOps v2.5: node designs, layering, power trade and building power.
    - The overview page links the new pages.
  - **Main audit findings** (the code accepts physically inconsistent configurations):
    - The scenario import ignores `tx_power_dbm`, `eirp_dbm` and the heights even when they contradict the inputs.
    - Antenna gain is independent of beamwidth.
    - Power draw has one efficiency, no idle draw and no duty cycle.
    - Digital rate steps are not bounded by the Shannon limit, and processing gain is a free input.
    - The vehicle speed, tilt and endurance limits are free inputs, although VEH-007 asks for mass, thrust and drag.
  - **Next:** Seb to confirm the order of "Queued next" and the open items O8 to O11.
- **5 Dec 2026, alternatives, design inventory and node design (docs only, no code changed):**
  - **Seb raised:** the optimiser should find several placements, not one. The best site for a node depends on its slot configuration. Node design belongs in the optimisation too.
  - **Checked against the requirements first.** The Pareto set gives trade-offs, not near-equal alternatives; nothing set per-design counts or assigned designs to sites jointly; JAM-011 conflicted with OPT-026.
  - **Seb's answers (D30 to D33):**
    - "N" means any user-set number.
    - Layouts differ in node designs and locations, power draw, and coverage on a band.
    - Per run: tick which designs to use, set exact or maximum counts, and pick the budget type.
    - JAM-011 stays, bounded by section 14b.
    - The optimiser is a decision-assistive tool.
  - **Requirements v2.5 additions:**
    - OPT-030 (decision aid), OPT-031 (design inventory), OPT-032 (budget type), OPT-033 (distinct alternatives), OPT-034 (per-node alternatives, Should), OPT-035 (joint assignment).
    - Amended: JAM-011, JAM-017 (design cost), OPT-001, OPT-014, OPT-021.
    - Terms: alternative layout, design inventory. Open item O12; V-56 to V-59.
  - **Problems page v0.3:**
    - New section 6a: inventory and budget constraints; joint assignment; distinct alternatives and how to find them; three levels of node design, with synthesis as a bilevel search and RL as the outer loop.
    - The layering credit is now linear in power and capped at the requirement, which keeps it submodular. A hard threshold is not, because two weak jammers can cross it together.
  - **Other pages:** the gaps page has G13 to G16; the architecture page has D30 to D33 and new data-model rows; the ConOps DRM-0300 thread is updated.
- **5 Dec 2026, repository, README, attenuation and Z sliders, J/S map, cross-section:**
  - **Repository:** the remote is now `https://github.com/sebzuddas/bullet-proof.git`. The work since 2 Dec is committed: ignore rules, docs v2.5, and one code commit (the simulation, the scenario document and the CLI share `Cargo.toml`, `main.rs` and `types.ts`, so feature-by-feature commits would not build). **Push refused:** the new GitHub repository was created with SHA-256 objects and this repository is SHA-1; recreate it on GitHub with the default format, then `git push -u origin main`.
  - **README** at the root: prerequisites, quick start (`just setup`, `just dev`), environment variables, tests, CLI, repository map, platform status.
  - **Propagation (`bp-rf`):** `Excess` (flat dB + dB/km over the path) on `Surface`, so the optimiser (`Problem::new`) and the simulation (`Sim::new`) apply a run's value with no other change; `RxHeight::{Agl, Amsl}`; `path_loss_amsl`; `loss_levels` samples a profile once for every receiver height. Tests: V-45, V-46 (a ridge cleared at the height the geometry predicts; AMSL below ground masked; AMSL above ground equals AGL), `loss_levels` against single paths.
  - **Map:** `CoverageSettings` gains `rx_datum`, `attenuation` and `js_link`; the model card states the receiver datum, the excess loss and that antennas are isotropic in elevation (power overhead of a node is overstated). Sionna refuses AMSL and J/S and applies the excess per path after the solve. Results carry the site's ground range for the AMSL slider.
  - **J/S:** J sums the jammers in the drone link's own channel (in-band share as in the simulation); S is the operator's EIRP minus the Quick path loss from the launch site, or the fixed GNSS level; the drone's receive gain cancels. The default contour is the link's breaking J/S (processing gain − lowest SINR50): 33 dB GNSS, 10 dB hopping command, −5 dB fixed-channel command. Video is refused (received at the operator). Test against free space.
  - **Cross-section:** up to 300 columns × 400 levels; recomputed only when the line, band, product, nodes, threshold or excess change, never on scrolling. Test: a curtain column equals the map at the same point and level.
  - **Runs:** `OptSettings.attenuation` and `Scenario.attenuation` (serde default 0, so stored runs and documents load unchanged); scenario schema 0.2.0 (0.1.0 documents still import).
  - **Verified:** `cargo test --workspace` passes with the database connected and nothing skipped; clippy clean apart from the existing `terrarium.rs` warning; `npm run check` 0 errors; `npm run build` succeeds. Release timing: 0.073 s per level on terrain, 0.395 s with buildings.
  - **Not verified:** the real-site e2e tests (`placement_e2e`, `sim_e2e`, `doc_roundtrip_e2e`, `coverage_e2e`) and every new UI piece in the running app. The dev database volume was recreated empty (created 5 Dec 2026 18:47 UTC on `just db-up`; the earlier volume was already gone, most likely in one of this week's Docker Desktop resets), so the dev sites must be made again first.
