-- Runs (ADR-0008, STO-004, STO-006). An experiment holds one set of settings; a run is one
-- seeded execution of it; a job is a unit of work for the worker pool (ADR-0013; not used yet).
-- Optimiser progress, one row per iteration (best so far, S2), goes to a TimescaleDB hypertable
-- partitioned on the iteration number.
CREATE TABLE experiment (
    id          uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    project_id  uuid NOT NULL REFERENCES project(id) ON DELETE CASCADE,
    kind        text NOT NULL,
    name        text NOT NULL,
    settings    jsonb NOT NULL,
    created_at  timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX experiment_project ON experiment (project_id, created_at);

CREATE TABLE run (
    id             uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    experiment_id  uuid NOT NULL REFERENCES experiment(id) ON DELETE CASCADE,
    seed           bigint NOT NULL,
    status         text NOT NULL DEFAULT 'running' CHECK (status IN ('running', 'done', 'cancelled', 'failed')),
    started_at     timestamptz NOT NULL DEFAULT now(),
    finished_at    timestamptz,
    result         jsonb,
    error          text
);
CREATE INDEX run_experiment ON run (experiment_id);

CREATE TABLE job (
    id          uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    run_id      uuid NOT NULL REFERENCES run(id) ON DELETE CASCADE,
    status      text NOT NULL DEFAULT 'queued' CHECK (status IN ('queued', 'claimed', 'done', 'failed')),
    worker      text,
    created_at  timestamptz NOT NULL DEFAULT now(),
    claimed_at  timestamptz
);
CREATE INDEX job_queued ON job (created_at) WHERE status = 'queued';

CREATE TABLE opt_iteration (
    run_id        uuid NOT NULL REFERENCES run(id) ON DELETE CASCADE,
    iter          bigint NOT NULL,
    best_fitness  double precision NOT NULL,
    coverage      double precision NOT NULL,
    nodes_on      integer NOT NULL,
    best_layout   jsonb NOT NULL,
    PRIMARY KEY (run_id, iter)
);
SELECT create_hypertable('opt_iteration', by_range('iter', 100000));
