//! Mission layers (areas of interest, important assets), their keep-out buffers, and user-defined
//! RF analysis bands.

use crate::Store;
use bp_geo::LonLat;
use serde::Serialize;
use serde_json::Value;

/// The keep-out zone generated for a mission feature `f` of layer `l`: the feature grown by the
/// layer's buffer on the ellipsoid, or NULL when the layer has no role or no buffer.
pub(crate) const GENERATED_KEEPOUT: &str =
    "CASE WHEN l.kind IN ('aoi', 'asset') AND l.buffer_m > 0 THEN ST_Multi(ST_Buffer(f.geom::geography, l.buffer_m)::geometry) END";

/// A stored keep-out zone: where RF nodes cannot be placed.
#[derive(Debug, Clone, Serialize)]
pub struct KeepOut {
    pub layer_id: String,
    pub feature_id: String,
    /// True when the user has edited the zone; it is then no longer regenerated automatically.
    pub edited: bool,
    /// GeoJSON MultiPolygon (WGS84).
    pub geometry: Value,
}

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
    pub feature_id: String,
    pub layer: String,
    /// `aoi` or `asset`.
    pub kind: String,
    pub name: String,
    pub geometry: Value,
    pub buffer_m: f64,
}

impl Store {
    /// Make a user layer an area of interest or an important asset (or back to drawn), with a
    /// keep-out buffer distance [m]. Each feature's keep-out zone is regenerated. If any zone of
    /// the layer was edited by hand, the change is refused unless `force` is set (the edits are
    /// then discarded). Setting the same role and buffer again changes nothing.
    pub async fn set_layer_role(&self, id: &str, kind: &str, buffer_m: f64, force: bool) -> anyhow::Result<()> {
        anyhow::ensure!(matches!(kind, "drawn" | "imported" | "aoi" | "asset" | "launch"), "unknown layer kind {kind}");
        anyhow::ensure!(kind != "launch" || buffer_m == 0.0, "a launch site has no keep-out buffer");
        anyhow::ensure!(buffer_m.is_finite() && (0.0..=10_000.0).contains(&buffer_m), "buffer {buffer_m} m must be between 0 and 10 000 m");
        let mut tx = self.pool().begin().await?;
        let current: Option<(String, f64)> = sqlx::query_as("SELECT kind, buffer_m FROM user_layer WHERE id::text = $1 FOR UPDATE")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
        let Some((old_kind, old_buffer)) = current else { anyhow::bail!("no layer {id}") };
        if old_kind == kind && old_buffer == buffer_m {
            return Ok(());
        }
        let edited: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM user_feature WHERE layer_id::text = $1 AND keepout_edited)")
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
        anyhow::ensure!(
            !edited || force,
            "the keep-out zone of this layer was edited by hand; changing the role or buffer replaces it with a generated one"
        );
        sqlx::query("UPDATE user_layer SET kind = $2, buffer_m = $3 WHERE id::text = $1")
            .bind(id)
            .bind(kind)
            .bind(buffer_m)
            .execute(&mut *tx)
            .await?;
        sqlx::query(&format!(
            "UPDATE user_feature f SET keepout = {GENERATED_KEEPOUT}, keepout_edited = false
             FROM user_layer l WHERE l.id = f.layer_id AND l.id::text = $1"
        ))
        .bind(id)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Replace a feature's keep-out zone with a shape drawn by the user (Polygon or MultiPolygon).
    /// The feature must already have a keep-out zone; the zone is then marked as edited.
    pub async fn update_keepout(&self, feature: &str, geometry: &Value) -> anyhow::Result<()> {
        anyhow::ensure!(
            matches!(geometry["type"].as_str(), Some("Polygon" | "MultiPolygon")),
            "a keep-out zone must be a Polygon or MultiPolygon"
        );
        let g = geometry.to_string();
        let valid: bool = sqlx::query_scalar("SELECT ST_IsValid(ST_GeomFromGeoJSON($1))").bind(&g).fetch_one(self.pool()).await?;
        anyhow::ensure!(valid, "the keep-out zone is invalid (it must not cross itself)");
        let n = sqlx::query(
            "UPDATE user_feature SET keepout = ST_Multi(ST_Force2D(ST_SetSRID(ST_GeomFromGeoJSON($2), 4326))),
                    keepout_edited = true, updated_at = now()
             WHERE id::text = $1 AND keepout IS NOT NULL",
        )
        .bind(feature)
        .bind(&g)
        .execute(self.pool())
        .await?
        .rows_affected();
        anyhow::ensure!(n == 1, "this feature has no keep-out zone to edit (set a buffer first)");
        Ok(())
    }

    /// Discard any hand edits and regenerate a feature's keep-out zone from its layer's buffer.
    pub async fn regenerate_keepout(&self, feature: &str) -> anyhow::Result<()> {
        let n = sqlx::query(&format!(
            "UPDATE user_feature f SET keepout = {GENERATED_KEEPOUT}, keepout_edited = false, updated_at = now()
             FROM user_layer l WHERE l.id = f.layer_id AND f.id::text = $1"
        ))
        .bind(feature)
        .execute(self.pool())
        .await?
        .rows_affected();
        anyhow::ensure!(n == 1, "no feature {feature}");
        Ok(())
    }

    pub async fn mission_features(&self, project: &str) -> anyhow::Result<Vec<MissionFeature>> {
        let rows: Vec<(String, String, String, String, String, String, f64)> = sqlx::query_as(
            "SELECT l.id::text, f.id::text, l.name, l.kind, coalesce(nullif(f.name, ''), l.name), ST_AsGeoJSON(f.geom, 7), l.buffer_m
             FROM user_layer l JOIN user_feature f ON f.layer_id = l.id
             WHERE l.project_id::text = $1 AND l.kind IN ('aoi', 'asset', 'launch') ORDER BY l.sort, f.created_at",
        )
        .bind(project)
        .fetch_all(self.pool())
        .await?;
        rows.into_iter()
            .map(|(layer_id, feature_id, layer, kind, name, g, buffer_m)| Ok(MissionFeature { layer_id, feature_id, layer, kind, name, geometry: serde_json::from_str(&g)?, buffer_m }))
            .collect()
    }

    /// Stored keep-out zones of the project's mission features.
    pub async fn keepout_zones(&self, project: &str) -> anyhow::Result<Vec<KeepOut>> {
        let rows: Vec<(String, String, bool, String)> = sqlx::query_as(
            "SELECT l.id::text, f.id::text, f.keepout_edited, ST_AsGeoJSON(f.keepout, 9)
             FROM user_layer l JOIN user_feature f ON f.layer_id = l.id
             WHERE l.project_id::text = $1 AND l.kind IN ('aoi', 'asset') AND f.keepout IS NOT NULL
             ORDER BY l.sort, f.created_at",
        )
        .bind(project)
        .fetch_all(self.pool())
        .await?;
        rows.into_iter()
            .map(|(layer_id, feature_id, edited, g)| Ok(KeepOut { layer_id, feature_id, edited, geometry: serde_json::from_str(&g)? }))
            .collect()
    }

    /// The name and buffer [m] of the mission layer whose keep-out zone contains `at`, if any.
    pub async fn keepout_violation(&self, project: &str, at: LonLat) -> anyhow::Result<Option<(String, f64)>> {
        Ok(sqlx::query_as(
            "SELECT l.name, l.buffer_m FROM user_layer l JOIN user_feature f ON f.layer_id = l.id
             WHERE l.project_id::text = $1 AND l.kind IN ('aoi', 'asset') AND f.keepout IS NOT NULL
               AND ST_Intersects(f.keepout, ST_SetSRID(ST_MakePoint($2, $3), 4326))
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
