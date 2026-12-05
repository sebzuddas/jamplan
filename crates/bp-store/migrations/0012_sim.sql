-- Simulation traces (ADR-0008, ADR-0014, STO-004, SIM-005, SIM-013). A simulation run is a `run`
-- of an experiment of kind 'simulation'; its Monte Carlo summary and per-drone outcomes sit in
-- run.result. Full traces are kept only for the recorded trials (S2): one row per drone per RF
-- step in a hypertable partitioned on simulated time, plus the event log.
CREATE TABLE sim_sample (
    run_id       uuid NOT NULL REFERENCES run(id) ON DELETE CASCADE,
    trial        integer NOT NULL,
    drone        integer NOT NULL,
    t_ms         bigint NOT NULL,
    lon          double precision NOT NULL,
    lat          double precision NOT NULL,
    alt_m        double precision NOT NULL,
    heading_deg  double precision NOT NULL,
    speed_m_s    double precision NOT NULL,
    mode         text NOT NULL,
    inertial     boolean NOT NULL,
    links        jsonb NOT NULL,
    PRIMARY KEY (run_id, trial, drone, t_ms)
);
SELECT create_hypertable('sim_sample', by_range('t_ms', 3600000));

CREATE TABLE sim_event (
    run_id  uuid NOT NULL REFERENCES run(id) ON DELETE CASCADE,
    trial   integer NOT NULL,
    seq     integer NOT NULL,
    t_ms    bigint NOT NULL,
    drone   integer NOT NULL,
    kind    text NOT NULL,
    detail  text NOT NULL,
    PRIMARY KEY (run_id, trial, seq)
);
