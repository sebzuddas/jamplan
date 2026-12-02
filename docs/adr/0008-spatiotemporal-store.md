# ADR-0008: Spatiotemporal store is PostgreSQL with PostGIS and TimescaleDB, bundled and shipped empty

**Status:** Accepted, 1 Dec 2026 (Seb). Extends ADR-0002 (PostGIS geodata cache). Requirements: STO-001 to STO-011, SIM-013, INT-012. Decision D14.

## Context

Bullet Proof simulates scenarios headless and visualises the stored results afterwards (D20). Runs produce time-stamped positions, attitudes, link samples (received power, SINR, J/S, packet error), events and weather, and these must be queried by run, time window, entity and area, and aggregated across the runs of a design of experiments or an optimiser job. Many worker processes write at once (ADR-0013). The store must ship with the application, run offline on Windows (primary) and Linux, need no Docker and no administrator rights (ADR-0010), and start with no data. `bp-store` already uses PostgreSQL with PostGIS through `sqlx`.

## Options considered

1. **PostgreSQL + PostGIS + TimescaleDB, bundled.** One database, both extensions; hypertables for time series, PostGIS for geometry; concurrent writers; job queue in the same database (`SELECT … FOR UPDATE SKIP LOCKED`). Cost: a server process to bundle and start per OS.
2. **DuckDB with GeoParquet.** Embedded, columnar, strong for analytics; each run writes its own GeoParquet file, so no write contention; Rust crate available. Cost: one writer per database file, no server-side job queue, spatial extension must be bundled.
3. **SQLite with GeoPackage or SpatiaLite.** Embedded and portable; weak for large time series and concurrent writers.

## Decision

Option 1. PostgreSQL with PostGIS and TimescaleDB is bundled in the installer and started by the application as a per-user child process: data directory under `%LOCALAPPDATA%` on Windows or the XDG data directory on Linux, no Windows service, no administrator rights, listening on 127.0.0.1 (a Unix socket on Linux) with credentials generated per install. On first start it creates the schema through versioned migrations and holds no rows. Option 2 is the recorded fallback if the platform list changes or the bundle fails (kill criterion in the feasibility assessment).

## Design notes

- All geometry in EPSG:4326 with ellipsoidal heights (A37).
- Simulation time is not wall-clock time: every run starts at zero. Hypertables use an integer time column (`t_ms bigint`, simulation milliseconds) and compress with `segmentby = run_id, entity_id`, `orderby = t_ms`, because almost every query is per run.
- Tables (sketch): `experiment`, `run`, `job` (plain); `entity_state`, `link_sample`, `event`, `weather_sample` (hypertables). Large time-varying rasters (radio maps over time) are stored as files referenced from the database, not as rows.
- Recording levels per run (score only or full trace at a set rate) keep volume in check (STO-005, open item S2). Example: 50 entities at 10 Hz for 600 s is 300,000 rows per run; 1,000 samples x 30 trials is about 9 billion.
- The scenario document stays the exchange format; nothing needed to rerun a scenario exists only in the store (STO-010).
- Only `bp-store` and `bp-app` touch the database.

## Consequences

- Concurrent writes, spatial queries and the job queue come from one component.
- Bundling is the largest packaging task in the project; prove it in a P1 spike on Windows and Linux, including on a managed corporate laptop (V-36).
- Development can keep Docker Compose until the bundled store exists; then development runs the same bundle (ENV-006). The image in `docker/compose.yml` changes to one that includes both extensions.

## Implementation notes

- 1 Dec 2026: the development store in `docker/compose.yml` now uses `timescale/timescaledb-ha:pg17.12-ts2.32.1` (PostgreSQL 17.12, PostGIS 3.7.0, TimescaleDB 2.32.1). Its data lives in the `bp_tsdata` volume, at `/home/postgres/pgdata` inside the container. Migration `0009_timescale.sql` enables the extension. It listens on host port 55432, not 5432, so it does not clash with a local PostgreSQL; `BP_DB_PORT` overrides it and the app reads the same variable. This changes development only; the bundled store (STO-001) is still a separate spike.

## Licence, maintenance, offline (not re-checked)

- PostgreSQL: PostgreSQL Licence (permissive). PostGIS: GPL-2.0, used as a separate extension.
- TimescaleDB: core under Apache 2.0; compression and continuous aggregates under the Timescale License, which is understood to allow use inside a distributed application but not offering the database as a hosted service. Confirm before relying on those features.
- All three are actively maintained and run fully offline. Official Windows builds are understood to exist for PostgreSQL, PostGIS and TimescaleDB; confirm in the spike.

## Revisit if

The supported platform list changes (open item P6), the bundle cannot start without administrator rights on Windows, or corporate security policy blocks a local database.
