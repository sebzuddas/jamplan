# ADR-0013: Pool of long-lived worker processes for runs; threads inside a run

**Status:** Accepted, 1 Dec 2026 (Seb). Requirements: SIM-011, SIM-014 to SIM-018, STO-007. Decision D19.

## Context

Scenarios are simulated headless and scored, often hundreds or thousands at a time (designs of experiments, Monte Carlo, optimiser candidates). Seb's preference was processes over threads. The main platform is Windows, where starting a process is far more expensive than on Linux. Engines may crash (native code, future external backends), and results must stay reproducible.

## Options considered

1. **Threads only, one process.** Cheapest; a crash in any run kills the batch; memory is shared.
2. **One new process per run.** Isolated; slow to start on Windows.
3. **Pool of long-lived worker processes, each running many runs; threads inside a run.** Isolated runs, cheap per run, crash costs one run.

## Decision

Option 3. A supervisor (in the app or the CLI) keeps N worker processes alive; N is configurable, default physical cores minus 2, refined by benchmark. Each worker is the CLI binary in worker mode. Workers take runs from a job queue held in the store (`SELECT … FOR UPDATE SKIP LOCKED`, ADR-0008), write traces and scores to the store, and take the next job. If a worker dies, the supervisor marks its run failed, restarts the worker and continues (SIM-015); resuming an interrupted batch means rerunning unfinished jobs (SIM-011). Inside a run, Rayon threads parallelise grid work. A CPU budget caps threads across workers so the desktop stays responsive (SIM-018).

## Determinism

Every run takes its seed and config from the manifest or optimiser job, never from worker identity or timing. Scores are aggregated in a fixed order. Results and summary tables are identical for any N and any completion order (SIM-016, V-38).

## Consequences

- Laptops throttle when hot or on battery; benchmarks record power state and throttling (NFR-009).
- Modern Intel laptop CPUs mix performance and efficiency cores; the default N comes from measurement, not a formula.
- The same pool serves batch runs, Monte Carlo and optimiser evaluations that need full runs.
