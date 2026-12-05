//! Simulation traces: drone samples (TimescaleDB hypertable) and events, per recorded trial
//! (ADR-0008, ADR-0014, SIM-005, SIM-013). Pure storage: the simulation types live in `bp-sim`.

use crate::Store;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// One drone's state at one RF step of a recorded trial.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SimSample {
    pub trial: i32,
    pub drone: i32,
    pub t_ms: i64,
    pub lon: f64,
    pub lat: f64,
    pub alt_m: f64,
    pub heading_deg: f64,
    pub speed_m_s: f64,
    pub mode: String,
    pub inertial: bool,
    /// Per-link state: role, quality, J/S, SINR, up.
    pub links: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SimEvent {
    pub trial: i32,
    pub t_ms: i64,
    pub drone: i32,
    pub kind: String,
    pub detail: String,
}

/// Rows per insert statement.
const CHUNK: usize = 5000;

type SampleRow = (i32, i32, i64, f64, f64, f64, f64, f64, String, bool, Value);

impl Store {
    /// Append samples of a run in bulk.
    pub async fn append_sim_samples(&self, run: &str, samples: &[SimSample]) -> anyhow::Result<()> {
        for c in samples.chunks(CHUNK) {
            let col = |f: fn(&SimSample) -> f64| c.iter().map(f).collect::<Vec<f64>>();
            sqlx::query(
                "INSERT INTO sim_sample (run_id, trial, drone, t_ms, lon, lat, alt_m, heading_deg, speed_m_s, mode, inertial, links)
                 SELECT $1::uuid, t.trial, t.drone, t.t_ms, t.lon, t.lat, t.alt, t.heading, t.speed, t.mode, t.inertial, t.links::jsonb
                 FROM unnest($2::int[], $3::int[], $4::bigint[], $5::float8[], $6::float8[], $7::float8[], $8::float8[], $9::float8[],
                             $10::text[], $11::bool[], $12::text[])
                   AS t(trial, drone, t_ms, lon, lat, alt, heading, speed, mode, inertial, links)
                 ON CONFLICT DO NOTHING",
            )
            .bind(run)
            .bind(c.iter().map(|s| s.trial).collect::<Vec<_>>())
            .bind(c.iter().map(|s| s.drone).collect::<Vec<_>>())
            .bind(c.iter().map(|s| s.t_ms).collect::<Vec<_>>())
            .bind(col(|s| s.lon))
            .bind(col(|s| s.lat))
            .bind(col(|s| s.alt_m))
            .bind(col(|s| s.heading_deg))
            .bind(col(|s| s.speed_m_s))
            .bind(c.iter().map(|s| s.mode.clone()).collect::<Vec<_>>())
            .bind(c.iter().map(|s| s.inertial).collect::<Vec<_>>())
            .bind(c.iter().map(|s| s.links.to_string()).collect::<Vec<_>>())
            .execute(self.pool())
            .await?;
        }
        Ok(())
    }

    /// Append a trial's events, keeping their order.
    pub async fn append_sim_events(&self, run: &str, events: &[SimEvent]) -> anyhow::Result<()> {
        for (n, c) in events.chunks(CHUNK).enumerate() {
            let base = (n * CHUNK) as i32;
            sqlx::query(
                "INSERT INTO sim_event (run_id, trial, seq, t_ms, drone, kind, detail)
                 SELECT $1::uuid, t.trial, $2 + t.ord::int - 1, t.t_ms, t.drone, t.kind, t.detail
                 FROM unnest($3::int[], $4::bigint[], $5::int[], $6::text[], $7::text[]) WITH ORDINALITY
                   AS t(trial, t_ms, drone, kind, detail, ord)",
            )
            .bind(run)
            .bind(base)
            .bind(c.iter().map(|e| e.trial).collect::<Vec<_>>())
            .bind(c.iter().map(|e| e.t_ms).collect::<Vec<_>>())
            .bind(c.iter().map(|e| e.drone).collect::<Vec<_>>())
            .bind(c.iter().map(|e| e.kind.clone()).collect::<Vec<_>>())
            .bind(c.iter().map(|e| e.detail.clone()).collect::<Vec<_>>())
            .execute(self.pool())
            .await?;
        }
        Ok(())
    }

    /// A recorded trial's samples in time order (then drone).
    pub async fn sim_samples(&self, run: &str, trial: i32) -> anyhow::Result<Vec<SimSample>> {
        let rows: Vec<SampleRow> = sqlx::query_as(
            "SELECT trial, drone, t_ms, lon, lat, alt_m, heading_deg, speed_m_s, mode, inertial, links
             FROM sim_sample WHERE run_id::text = $1 AND trial = $2 ORDER BY t_ms, drone",
        )
        .bind(run)
        .bind(trial)
        .fetch_all(self.pool())
        .await?;
        Ok(rows
            .into_iter()
            .map(|(trial, drone, t_ms, lon, lat, alt_m, heading_deg, speed_m_s, mode, inertial, links)| SimSample {
                trial, drone, t_ms, lon, lat, alt_m, heading_deg, speed_m_s, mode, inertial, links,
            })
            .collect())
    }

    /// A recorded trial's events in the order they happened.
    pub async fn sim_events(&self, run: &str, trial: i32) -> anyhow::Result<Vec<SimEvent>> {
        let rows: Vec<(i32, i64, i32, String, String)> =
            sqlx::query_as("SELECT trial, t_ms, drone, kind, detail FROM sim_event WHERE run_id::text = $1 AND trial = $2 ORDER BY seq")
                .bind(run)
                .bind(trial)
                .fetch_all(self.pool())
                .await?;
        Ok(rows.into_iter().map(|(trial, t_ms, drone, kind, detail)| SimEvent { trial, t_ms, drone, kind, detail }).collect())
    }
}
