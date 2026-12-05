# ADR-0014: Simulation core: in-process engines on one fixed-step, multi-rate clock

**Status:** Accepted, 2 Dec 2026 (Seb approved the plan). Closes open item C1 for the first slice. Requirements: SIM-001, SIM-002, SIM-005 to SIM-007, SIM-013, SIM-016, RF-005, RF-006, RF-015, THR-003, FLT-010.

## Context

The first simulation is red drone waves against a layout of jammers: FPV multirotors and fixed-wing aircraft whose RF links (command, video, GNSS) are jammed, and who react to losing them. It must run headless (SIM-001), give identical results for the same seed on any number of threads (RF-009, SIM-016), run hundreds of trials in seconds for Monte Carlo (SIM-004), and keep propagation, link model and autonomy response separate (RF-015). Open item C1 asked for the simulation contract (state, time, events and environment exchanged between engines) to be written down first.

## Options considered

1. **Separate engine processes over IPC from the start** (the full SIM-006/SIM-010 picture). Needed for external engines (JSBSim, ns-3, autonomy stacks), but none is in scope yet; IPC per RF step would dominate run time.
2. **Discrete-event scheduler with per-engine event queues.** Flexible rates and events, more machinery than one vehicle class and one link engine need.
3. **In-process engines on one fixed-step clock.** Physics at `physics_hz`, the RF and link engine at `rf_hz`, an integer divisor; launches and responses are events applied at step boundaries.

## Decision

Option 3, in a pure crate `bp-sim` (no I/O). Each step runs in a fixed order: launches; then, on RF steps, every active drone in index order (path loss, J/S, link quality, the up or down draw, failsafe timers, responses); then physics and end conditions. All random draws come from one SplitMix64 generator per trial in that order. Trial i of a run uses seed `trial_seed(seed, i)`; trials run in parallel with Rayon and are aggregated in index order.

**The contract between engines** (in-process for now; the boundary an adapter will implement later):

| From | To | Quantities |
| --- | --- | --- |
| Physics | RF | position (local east/north frame, height above ground), heading, speed |
| RF | Link model | wanted power S, summed in-band jamming J and noise N at each victim receiver [dBm] |
| Link model | Autonomy | link quality in [0, 1] and J/S, SINR, rate, throughput, latency; up or down drawn from quality (RF-006) |
| Autonomy | Physics | guidance command: target point, height, speed |
| Engine | Store | per recorded trial: samples at the RF rate and the event log; per run: the Monte Carlo summary |

## Consequences

- One run is a pure function of inputs and seed; the V-6 and SIM-016 checks are unit tests.
- Moving an engine out of process later means putting an adapter on one row of the contract table, not changing the clock.
- Deferred and stated on the model card: attitude-dependent antenna gain (RF-030), weather, energy, follower jammers, adaptive drones, swarms and mesh (A6), terrain-masked routes, levels and campaign, JSBSim, and the worker-process pool (trials run on Rayon threads in the app process until ADR-0013 is built).
- A link loss is credited to jamming only if the link would have held without jamming at that moment; otherwise it is reported as range or terrain, so P(protect) and the per-drone tables do not flatter the layout.
