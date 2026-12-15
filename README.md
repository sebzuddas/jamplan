# Bullet Proof

An offline, map-based planning and simulation tool for RF and autonomous systems. Place RF nodes (comms relays and jammers) on real terrain, see predicted coverage and jamming, optimise their placement, and fly simulated drone waves against the layout. Everything runs on one laptop.

> **Indicative results only.** These are simulations, not measurements. They are not validated for operational planning.

It is a Tauri desktop app (Rust back end, Svelte front end) over a local PostgreSQL store with PostGIS and TimescaleDB.

## Prerequisites

| Tool | Why | Install |
| --- | --- | --- |
| Rust (via rustup) | back end and core | <https://rustup.rs>. The toolchain is pinned by `rust-toolchain.toml` (stable, rustc 1.92 or later), so plain `cargo` picks it up. |
| Node.js 20 or later and npm | front end | <https://nodejs.org> |
| `just` | one-line dev commands | `brew install just`, `cargo install just` or `winget install Casey.Just` |
| Docker (Desktop or Engine) | the **development** database only | <https://docs.docker.com/get-docker/> |
| Tauri system dependencies | webview and build tools | <https://v2.tauri.app/start/prerequisites/> (WebView2 on Windows, WebKitGTK on Linux, Xcode CLT on macOS) |

Docker is used only for the development store. No delivered path will need a container (ADR-0010); a bundled per-user store is planned (STO-001).

## Quick start

```sh
git clone https://github.com/sebzuddas/bullet-proof.git
cd bullet-proof
just setup   # npm ci for the front end
just dev     # starts the database, then the app
```

`just dev` starts PostgreSQL 17 + PostGIS + TimescaleDB on **127.0.0.1:55432**, waits until it is healthy, and opens the app. The schema is created by migrations on first start. The first Rust build takes a few minutes.

In the app:

1. Create a site: enter a latitude and longitude and an extent (default 5 km × 5 km). Terrain (Copernicus GLO-30), OSM layers and the geoid download once and are cached.
2. Place RF nodes from the Assets panel (generic comms relays and jammers).
3. Open **RF analysis** to see signal, SINR, total power or jamming per band.
4. Draw an area of interest and run **Optimise placement**, or add launch sites and run **Simulate**.

### Useful environment variables

| Variable | Effect |
| --- | --- |
| `BP_DB_PORT` | Host port for the dev store (default 55432). Used by Docker Compose, the app and the tests. |
| `BP_DATABASE_URL` | Full connection string; overrides `BP_DB_PORT`. |
| `BP_OFFLINE=1` | Disables all network access. Only cached sites work. |

## Everyday commands

```sh
just            # list recipes
just check      # cargo check + front-end type check (no database needed)
just test       # starts the database, then cargo test --workspace and the type check
just db-up      # start the dev store only
just db-down    # stop it (data is kept in the bp_tsdata volume)
just build      # release bundle
```

The store tests print "PostGIS not reachable; skipping" and pass when the database is not running; run `just db-up` first for a real run.

Opt-in end-to-end tests run against one of your own sites. List the ids with `docker compose -f docker/compose.yml exec postgis psql -U bp -d bulletproof -c 'select id, name from project'`, then:

```sh
BP_OPT_PROJECT=<id> cargo test -p bp-app -- --ignored --nocapture placement_e2e
BP_SIM_PROJECT=<id> cargo test -p bp-app -- --ignored --nocapture sim_e2e
BP_DOC_PROJECT=<id> cargo test -p bp-app -- --ignored --nocapture doc_roundtrip_e2e
```

## Headless CLI

The `bp` CLI runs the same core without the app. It uses the store for terrain.

```sh
cargo run --release -p bp-cli -- --help
cargo run --release -p bp-cli -- export <project-id> --out scenario.geojson
cargo run --release -p bp-cli -- simulate scenario.geojson --trials 200 --seed 1 --out result.geojson
cargo run --release -p bp-cli -- batch manifest.json      # one output per sample + summary.csv
cargo run --release -p bp-cli -- schema                   # the scenario document's JSON Schema
```

Batch results are identical at any `--threads` count.

## Repository map

| Path | What |
| --- | --- |
| `crates/bp-app` | Tauri back end: commands the UI calls, hosting the core in-process |
| `crates/bp-rf` | Quick propagation: free space + knife-edge over terrain and buildings |
| `crates/bp-sim` | Drone-wave simulation with jamming, link model, Monte Carlo |
| `crates/bp-opt` | Placement optimiser (PSO) and siting |
| `crates/bp-world` | RF nodes, radios, power, generic archetypes |
| `crates/bp-doc` | Scenario document (GeoJSON) and its JSON Schema |
| `crates/bp-exp` | Headless core shared by the app and the CLI |
| `crates/bp-cli` | The `bp` command-line tool |
| `crates/bp-store` | PostgreSQL / PostGIS / TimescaleDB access and migrations |
| `crates/bp-terrain`, `bp-geo` | Elevation grids, WGS84 geodesy, tiles |
| `crates/bp-net` | The only crate that touches the network |
| `crates/bp-adapt-sionna`, `engines/sionna` | Optional Sionna RT ray-tracing engine (deferred) |
| `app/` | Svelte 5 front end (MapLibre 2D and 3D) |
| `docker/` | Dev store (and optional engine) Compose files |
| `docs/` | Requirements, ConOps, architecture, physics, optimisation, [progress](docs/progress.md), [ADRs](docs/adr/) |

## Optional: Sionna RT engine

`just engines-up` builds and starts a ray-tracing container for "Refine with Sionna RT" in the RF panel. It is optional and currently does not run on Apple Silicon (Dr.Jit's LLVM path is x86-64 only).

## Platform status

Windows 10/11 x64 is the primary target and Linux x64 the secondary. Development and testing so far have been on macOS; Windows and Linux are not yet verified.


# License

This project is licensed under the PolyForm Noncommercial License 1.0.0 — see the LICENSE file for the full legal text.

## What this means for you:

- Free for personal and noncommercial use: You are welcome to use, study, fork, and modify this code for personal projects, education, research, charities, and non-profit initiatives.
- No commercial use: You may not use, host, sell, or distribute this software (or any modified version of it) for commercial purposes or revenue-generating activities.
- Keep the license intact: Any forks or redistributed copies must include this same license and attribution
- If you are interested in using this project commercially, please open an issue or reach out to discuss licensing options.
