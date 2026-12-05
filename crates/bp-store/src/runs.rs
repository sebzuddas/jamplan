//! Experiments, runs and optimiser iterations (ADR-0008, STO-004, STO-006).

use crate::Store;
use serde::Serialize;
use serde_json::Value;

/// A run with its experiment, as listed for a project.
#[derive(Debug, Clone, Serialize)]
pub struct RunSummary {
    pub id: String,
    pub experiment_id: String,
    pub kind: String,
    pub name: String,
    pub settings: Value,
    pub seed: i64,
    /// `running`, `done`, `cancelled` or `failed`.
    pub status: String,
    /// Seconds since the Unix epoch.
    pub started_at: f64,
    pub finished_at: Option<f64>,
    pub result: Option<Value>,
    pub error: Option<String>,
    /// Iterations recorded so far.
    pub iterations: i64,
}

/// One optimiser iteration: the best layout found so far and its scores.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct OptIteration {
    pub iter: i64,
    pub best_fitness: f64,
    pub coverage: f64,
    pub nodes_on: i32,
    pub best_layout: Value,
}

type RunRow = (String, String, String, String, Value, i64, String, f64, Option<f64>, Option<Value>, Option<String>, i64);

const SELECT_RUN: &str = "SELECT r.id::text, e.id::text, e.kind, e.name, e.settings, r.seed, r.status,
        extract(epoch FROM r.started_at)::float8, extract(epoch FROM r.finished_at)::float8, r.result, r.error,
        (SELECT count(*) FROM opt_iteration i WHERE i.run_id = r.id)
    FROM run r JOIN experiment e ON e.id = r.experiment_id";

fn from_row((id, experiment_id, kind, name, settings, seed, status, started_at, finished_at, result, error, iterations): RunRow) -> RunSummary {
    RunSummary { id, experiment_id, kind, name, settings, seed, status, started_at, finished_at, result, error, iterations }
}

impl Store {
    pub async fn create_experiment(&self, project: &str, kind: &str, name: &str, settings: &Value) -> anyhow::Result<String> {
        Ok(sqlx::query_scalar(
            "INSERT INTO experiment (project_id, kind, name, settings) VALUES ($1::uuid, $2, $3, $4::jsonb) RETURNING id::text",
        )
        .bind(project)
        .bind(kind)
        .bind(name)
        .bind(settings.to_string())
        .fetch_one(self.pool())
        .await?)
    }

    /// Start a run of an experiment (status `running`).
    pub async fn create_run(&self, experiment: &str, seed: i64) -> anyhow::Result<String> {
        Ok(sqlx::query_scalar("INSERT INTO run (experiment_id, seed) VALUES ($1::uuid, $2) RETURNING id::text")
            .bind(experiment)
            .bind(seed)
            .fetch_one(self.pool())
            .await?)
    }

    pub async fn append_iteration(&self, run: &str, it: &OptIteration) -> anyhow::Result<()> {
        sqlx::query(
            "INSERT INTO opt_iteration (run_id, iter, best_fitness, coverage, nodes_on, best_layout)
             VALUES ($1::uuid, $2, $3, $4, $5, $6::jsonb)",
        )
        .bind(run)
        .bind(it.iter)
        .bind(it.best_fitness)
        .bind(it.coverage)
        .bind(it.nodes_on)
        .bind(it.best_layout.to_string())
        .execute(self.pool())
        .await?;
        Ok(())
    }

    /// End a run: `done`, `cancelled` or `failed`, with its result or error.
    pub async fn finish_run(&self, run: &str, status: &str, result: Option<&Value>, error: Option<&str>) -> anyhow::Result<()> {
        anyhow::ensure!(matches!(status, "done" | "cancelled" | "failed"), "unknown final status {status}");
        let n = sqlx::query("UPDATE run SET status = $2, result = $3::jsonb, error = $4, finished_at = now() WHERE id::text = $1")
            .bind(run)
            .bind(status)
            .bind(result.map(Value::to_string))
            .bind(error)
            .execute(self.pool())
            .await?
            .rows_affected();
        anyhow::ensure!(n == 1, "no run {run}");
        Ok(())
    }

    /// Runs of one kind that are still `running` (for example after a crash) become `failed`.
    pub async fn fail_unfinished_runs(&self, project: &str, kind: &str) -> anyhow::Result<()> {
        sqlx::query(
            "UPDATE run r SET status = 'failed', error = 'interrupted', finished_at = now()
             FROM experiment e WHERE e.id = r.experiment_id AND e.project_id::text = $1 AND e.kind = $2 AND r.status = 'running'",
        )
        .bind(project)
        .bind(kind)
        .execute(self.pool())
        .await?;
        Ok(())
    }

    /// The project's runs of one experiment kind (`placement`, `simulation`), newest first.
    pub async fn list_runs(&self, project: &str, kind: &str) -> anyhow::Result<Vec<RunSummary>> {
        let rows: Vec<RunRow> = sqlx::query_as(&format!("{SELECT_RUN} WHERE e.project_id::text = $1 AND e.kind = $2 ORDER BY r.started_at DESC"))
            .bind(project)
            .bind(kind)
            .fetch_all(self.pool())
            .await?;
        Ok(rows.into_iter().map(from_row).collect())
    }

    pub async fn get_run(&self, run: &str) -> anyhow::Result<RunSummary> {
        let row: RunRow = sqlx::query_as(&format!("{SELECT_RUN} WHERE r.id::text = $1")).bind(run).fetch_one(self.pool()).await?;
        Ok(from_row(row))
    }

    /// A run's iterations in order.
    pub async fn iterations(&self, run: &str) -> anyhow::Result<Vec<OptIteration>> {
        let rows: Vec<(i64, f64, f64, i32, Value)> = sqlx::query_as(
            "SELECT iter, best_fitness, coverage, nodes_on, best_layout FROM opt_iteration WHERE run_id::text = $1 ORDER BY iter",
        )
        .bind(run)
        .fetch_all(self.pool())
        .await?;
        Ok(rows
            .into_iter()
            .map(|(iter, best_fitness, coverage, nodes_on, best_layout)| OptIteration { iter, best_fitness, coverage, nodes_on, best_layout })
            .collect())
    }

    /// Delete a run with its experiment (one run per experiment for now) and its iterations.
    pub async fn delete_run(&self, run: &str) -> anyhow::Result<()> {
        sqlx::query("DELETE FROM experiment WHERE id = (SELECT experiment_id FROM run WHERE id::text = $1)")
            .bind(run)
            .execute(self.pool())
            .await?;
        Ok(())
    }
}
