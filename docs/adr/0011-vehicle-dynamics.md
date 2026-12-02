# ADR-0011: Native Rust vehicle models by default; JSBSim for fixed-wing and MuJoCo for ground, both deferred

**Status:** Accepted, 1 Dec 2026 (Seb). Revises decision D1 (MuJoCo as default full-tier backend). Requirements: VEH-002, VEH-007 to VEH-011, SIM-003, FLT-004, RF-030. Decision D17.

## Context

The vehicles that matter first are multirotors and fixed-wing aircraft; UGVs are lower priority. For the RF picture, flight dynamics matter mainly because the vehicle's attitude turns its body-mounted antennas (RF-030) and because wind and manoeuvres drive energy use. MuJoCo is a contact and rigid-body engine with no aerodynamics, and its viewer is no longer needed: the 3D view is in the Tauri front end (D10) and runs are replayed from the store (D20). Everything should be Rust where possible (NFR-007), with no container runtime (ADR-0010).

## Options considered

1. **MuJoCo for all vehicles** (status quo). Contact physics; no aerodynamics; thrust and drag written by hand anyway.
2. **JSBSim for air vehicles.** Six-degree-of-freedom flight dynamics from XML aircraft files, WGS84 earth model, standard atmosphere, wind and turbulence inputs, existing PX4 and ArduPilot SITL bridges. C++, LGPL-2.1, no mature Rust binding; multirotor models less established than fixed-wing (not re-checked).
3. **Native Rust models.** A multirotor model (mass, thrust limit, drag, attitude and rate limits, wind) and a fixed-wing model (cruise and stall speeds, bank-to-turn, climb limits, wind). Fast enough for Batch and Operational; parameterised by users; no external dependency.

## Decision

Option 3 is the default in every fidelity mode. Option 2 is the Engineering-fidelity backend for fixed-wing aircraft (and multirotors only where validated models exist, open item J1). MuJoCo stays an optional backend for ground vehicles. Development of JSBSim and MuJoCo backends is deferred; their requirements stay (VEH-009, FLT-004).

## JSBSim integration plan (when undeferred)

A thin C++ shim bound to Rust with the `cxx` crate; JSBSim linked dynamically to keep LGPL obligations simple; built with MSVC on Windows; terrain height supplied through JSBSim's ground callback from the scenario DEM; wind from the weather timeline; stepped by the multi-rate scheduler at its own rate (A21). It also opens the PX4 SITL route (FLT-005).

## Consequences

- MuJoCo is no longer a default dependency of the installer (ENV-004).
- Native model fidelity must be stated on the model card; JSBSim provides the higher-fidelity check later.
- The physics backend interface stays simulator-agnostic.

## Licence, maintenance, offline (not re-checked)

JSBSim: LGPL-2.1, actively maintained, offline. MuJoCo: Apache 2.0, offline.
