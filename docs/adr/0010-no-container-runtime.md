# ADR-0010: No container runtime in any delivered path

**Status:** Accepted, 1 Dec 2026 (Seb). Supersedes ADR-0007 (one container per simulator). Requirements: ENV-001, ENV-004 to ENV-007, SIM-010. Decisions D16, D22; closes open item E1; restores T2.

## Context

ADR-0007 ran each simulator in its own container, which conflicted with ENV-004 (no Docker in the field). Seb's direction on 1 Dec 2026: assume Docker is not available on user machines; ship as much as possible as one package; most users run Windows, some Linux; machines are performant Lenovo-class laptops with CPU and integrated GPU.

## Decision

No delivered path (installer, field use, batch runs, optimisation) depends on Docker, Podman, WSL or any other container runtime. Everything ships in one Tauri installer per OS: the app, the worker binary (ADR-0013), the bundled store (ADR-0008), the EGM2008 geoid grid and any enabled native backends. External engines, when added, run as plain local processes over local IPC or loopback. Docker remains a convenience for development and CI only (ENV-001), and development can run without it once the bundled store exists (ENV-006).

Supported platforms: Windows 10 and 11 x64 (primary), Linux x64 (secondary). The list is not final (open item P6).

## Consequences

- Every dependency must build and bundle natively on Windows; that favours Rust crates and rules out Python engines in the default install.
- Sionna RT moves to an optional future add-on (ADR-0009).
- No administrator rights: nothing installs a service or a driver.
- Installer size grows by the database and geoid grid.
