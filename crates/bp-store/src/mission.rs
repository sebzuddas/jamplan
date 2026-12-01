//! Mission layers (areas of interest, important assets), their keep-out buffers, and user-defined
//! RF analysis bands.

use crate::Store;
use bp_geo::LonLat;
use serde::Serialize;
use serde_json::Value;

#[derive(Debug, Clone, Serialize)]
pub struct Band {
    pub id: String,
    pub name: String,
    pub lo_mhz: f64,
    pub hi_mhz: f64,
}

/// A mission feature: an area of interest or important asset (GeoJSON, WGS84).
#[derive(Debug, Clone, Serialize)]
pub struct MissionFeature {
    pub layer_id: String,
    pub layer: String,
    /// `aoi` or `asset`.
    pub kind: String,
    pub name: String,
    pub geometry: Value,
    pub buffer_m: f64,
}

impl Store {
    /// Make a user layer an area of interest or an important asset (or back to drawn), with a
    /// keep-out buffer distance [m].
    pub async fn set_layer_role(&self, id: &str, kind: &str, buffer_m: f64) -> anyhow::Result<()> {
        anyhow::ensure!(matches!(kind, "drawn" | "imported" | "aoi" | "asset"), "unknown layer kind {kind}");
        anyhow::ensure!(buffer_m.is_finite() && (0.0..=10_000.0).contains(&buffer_m), "buffer {buffer_m} m must be between 0 and 10 000 m");
        let n = sqlx::query("UPDATE user_layer SET kind = $2, buffer_m = $3 WHERE id::text = $1")
            .bind(id)
            .bind(kind)
            .bind(buffer_m)
            .execute(self.pool())
            .await?
            .rows_affected();
        anyhow::ensure!(n == 1, "no layer {id}");
        Ok(())
    }

    pub async fn mission_features(&self, project: &str) -> anyhow::Result<Vec<MissionFeature>> {
        let rows: Vec<(String, String, String, String, String, f64)> = sqlx::query_as(
            "SELECT l.id::text, l.name, l.kind, coalesce(nullif(f.name, ''), l.name), ST_AsGeoJSON(f.geom, 7), l.buffer_m
             FROM user_layer l JOIN user_feature f ON f.layer_id = l.id
             WHERE l.project_id::text = $1 AND l.kind IN ('aoi', 'asset') ORDER BY l.sort, f.created_at",
        )
        .bind(project)
        .fetch_all(self.pool())
        .await?;
        rows.into_iter()
            .map(|(layer_id, layer, kind, name, g, buffer_m)| Ok(MissionFeature { layer_id, layer, kind, name, geometry: serde_json::from_str(&g)?, buffer_m }))
            .collect()
    }

    /// Keep-out zones: each mission feature grown by its buffer (geodesic), as one GeoJSON
    /// geometry per feature.
    pub async fn keepout_zones(&self, project: &str) -> anyhow::Result<Vec<(String, Value)>> {
        let rows: Vec<(String, String)> = sqlx::query_as(
            "SELECT l.id::text, ST_AsGeoJSON(ST_Buffer(f.geom::geography, l.buffer_m)::geometry, 7)
             FROM user_layer l JOIN user_feature f ON f.layer_id = l.id
             WHERE l.project_id::text = $1 AND l.kind IN ('aoi', 'asset') AND l.buffer_m > 0",
        )
        .bind(project)
        .fetch_all(self.pool())
        .await?;
        rows.into_iter().map(|(id, g)| Ok((id, serde_json::from_str(&g)?))).collect()
    }

    /// The name of the mission layer whose keep-out zone contains `at`, if any.
    pub async fn keepout_violation(&self, project: &str, at: LonLat) -> anyhow::Result<Option<(String, f64)>> {
        Ok(sqlx::query_as(
            "SELECT l.name, l.buffer_m FROM user_layer l JOIN user_feature f ON f.layer_id = l.id
             WHERE l.project_id::text = $1 AND l.kind IN ('aoi', 'asset') AND l.buffer_m > 0
               AND ST_DWithin(f.geom::geography, ST_SetSRID(ST_MakePoint($2, $3), 4326)::geography, l.buffer_m)
             LIMIT 1",
        )
        .bind(project)
        .bind(at.lon)
        .bind(at.lat)
        .fetch_optional(self.pool())
        .await?)
    }

    pub async fn list_bands(&self, project: &str) -> anyhow::Result<Vec<Band>> {
        let rows: Vec<(String, String, f64, f64)> =
            sqlx::query_as("SELECT id::text, name, lo_mhz, hi_mhz FROM rf_band WHERE project_id::text = $1 ORDER BY lo_mhz")
                .bind(project)
                .fetch_all(self.pool())
                .await?;
        Ok(rows.into_iter().map(|(id, name, lo_mhz, hi_mhz)| Band { id, name, lo_mhz, hi_mhz }).collect())
    }

    pub async fn create_band(&self, project: &str, name: &str, lo: f64, hi: f64) -> anyhow::Result<Band> {
        anyhow::ensure!(lo > 0.0 && hi > lo, "band must have 0 < low < high (got {lo}–{hi} MHz)");
        anyhow::ensure!(hi <= 100_000.0, "band above 100 GHz is outside the model");
        let id: String = sqlx::query_scalar("INSERT INTO rf_band (project_id, name, lo_mhz, hi_mhz) VALUES ($1::uuid, $2, $3, $4) RETURNING id::text")
            .bind(project)
            .bind(name)
            .bind(lo)
            .bind(hi)
            .fetch_one(self.pool())
            .await?;
        Ok(Band { id, name: name.into(), lo_mhz: lo, hi_mhz: hi })
    }

    pub async fn delete_band(&self, id: &str) -> anyhow::Result<()> {
        sqlx::query("DELETE FROM rf_band WHERE id::text = $1").bind(id).execute(self.pool()).await?;
        Ok(())
    }
}
