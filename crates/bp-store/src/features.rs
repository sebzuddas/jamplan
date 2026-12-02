//! User layers and their features: drawn on the map (one layer per feature) or imported (one
//! layer per file layer). Geometry is validated here and measured on the ellipsoid (geography),
//! so lengths and areas are true, not projected.

use crate::Store;
use crate::mission::GENERATED_KEEPOUT;
use serde::Serialize;
use serde_json::Value;

#[derive(Debug, Clone, Serialize)]
pub struct UserFeature {
    pub id: String,
    pub layer_id: String,
    pub kind: String,
    pub name: String,
    /// GeoJSON geometry (WGS84, lon/lat).
    pub geometry: Value,
    pub properties: Value,
    /// Line length or area perimeter [m].
    pub length_m: Option<f64>,
    /// Area [m²], areas only.
    pub area_m2: Option<f64>,
    /// The feature's keep-out zone was edited by hand (mission layers only).
    pub keepout_edited: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct UserLayer {
    pub id: String,
    pub name: String,
    /// `drawn` or `imported`.
    pub kind: String,
    pub source: Option<String>,
    pub visible: bool,
    pub opacity: f64,
    pub sort: i32,
    pub feature_count: i64,
    /// Keep-out buffer [m] (areas of interest and important assets).
    pub buffer_m: f64,
}

/// Result of importing one file layer.
#[derive(Debug, Clone, Serialize)]
pub struct ImportReport {
    pub layer: UserLayer,
    pub imported: usize,
    /// Features skipped (no geometry, unsupported type, or unrepairable), with reasons.
    pub skipped: Vec<String>,
    /// Features whose geometry was invalid and repaired (`ST_MakeValid`).
    pub repaired: usize,
}

type Row = (String, String, String, String, String, Value, Option<f64>, Option<f64>, bool);

const SELECT: &str = "SELECT id::text, layer_id::text, kind, name, ST_AsGeoJSON(geom, 9), properties,
        CASE WHEN kind = 'line' THEN ST_Length(geom::geography)
             WHEN kind = 'area' THEN ST_Perimeter(geom::geography) END,
        CASE WHEN kind = 'area' THEN ST_Area(geom::geography) END,
        keepout_edited
    FROM user_feature";

const LAYER_SELECT: &str = "SELECT l.id::text, l.name, l.kind, l.source, l.visible, l.opacity, l.sort,
        (SELECT count(*) FROM user_feature f WHERE f.layer_id = l.id), l.buffer_m
    FROM user_layer l";

type LayerRow = (String, String, String, Option<String>, bool, f64, i32, i64, f64);

fn layer_from((id, name, kind, source, visible, opacity, sort, feature_count, buffer_m): LayerRow) -> UserLayer {
    UserLayer { id, name, kind, source, visible, opacity, sort, feature_count, buffer_m }
}

fn from_row((id, layer_id, kind, name, geojson, properties, length_m, area_m2, keepout_edited): Row) -> anyhow::Result<UserFeature> {
    Ok(UserFeature { id, layer_id, kind, name, geometry: serde_json::from_str(&geojson)?, properties, length_m, area_m2, keepout_edited })
}

/// Check a drawn GeoJSON geometry against the feature kind; reasons are user-facing.
pub fn validate_geometry(kind: &str, g: &Value) -> Result<(), String> {
    let t = g["type"].as_str().unwrap_or("");
    let coords = &g["coordinates"];
    let n_pts = |v: &Value| v.as_array().map_or(0, Vec::len);
    match (kind, t) {
        ("point", "Point") if n_pts(coords) == 2 => Ok(()),
        ("line", "LineString") if n_pts(coords) >= 2 => Ok(()),
        // A closed ring needs at least 3 distinct points plus the closing one.
        ("area", "Polygon") if coords[0].as_array().is_some_and(|r| r.len() >= 4 && r.first() == r.last()) => Ok(()),
        ("point" | "line" | "area", _) => Err(format!("a {kind} needs {}", match kind {
            "point" => "one position",
            "line" => "at least 2 vertices",
            _ => "at least 3 vertices",
        })),
        _ => Err(format!("unknown feature kind {kind}")),
    }
}

/// Feature kind of an imported geometry type, if supported.
pub fn kind_of(geometry_type: &str) -> Option<&'static str> {
    match geometry_type {
        "Point" | "MultiPoint" => Some("point"),
        "LineString" | "MultiLineString" => Some("line"),
        "Polygon" | "MultiPolygon" => Some("area"),
        _ => None,
    }
}

impl Store {
    pub async fn list_user_layers(&self, project: &str) -> anyhow::Result<Vec<UserLayer>> {
        let rows: Vec<LayerRow> = sqlx::query_as(&format!("{LAYER_SELECT} WHERE l.project_id::text = $1 ORDER BY l.sort, l.created_at"))
            .bind(project)
            .fetch_all(self.pool())
            .await?;
        Ok(rows.into_iter().map(layer_from).collect())
    }

    async fn get_user_layer(&self, id: &str) -> anyhow::Result<UserLayer> {
        let row: LayerRow = sqlx::query_as(&format!("{LAYER_SELECT} WHERE l.id::text = $1")).bind(id).fetch_one(self.pool()).await?;
        Ok(layer_from(row))
    }

    pub async fn update_user_layer(
        &self,
        id: &str,
        name: Option<&str>,
        visible: Option<bool>,
        opacity: Option<f64>,
        sort: Option<i32>,
    ) -> anyhow::Result<UserLayer> {
        let mut tx = self.pool().begin().await?;
        sqlx::query(
            "UPDATE user_layer SET name = coalesce($2, name), visible = coalesce($3, visible),
                    opacity = coalesce($4, opacity), sort = coalesce($5, sort)
             WHERE id::text = $1",
        )
        .bind(id)
        .bind(name)
        .bind(visible)
        .bind(opacity.map(|o| o.clamp(0.0, 1.0)))
        .bind(sort)
        .execute(&mut *tx)
        .await?;
        // A drawn layer and its single feature share a name.
        if let Some(n) = name {
            sqlx::query("UPDATE user_feature f SET name = $2 FROM user_layer l WHERE l.id = f.layer_id AND l.id::text = $1 AND l.kind = 'drawn'")
                .bind(id)
                .bind(n)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        self.get_user_layer(id).await
    }

    pub async fn delete_user_layer(&self, id: &str) -> anyhow::Result<()> {
        sqlx::query("DELETE FROM user_layer WHERE id::text = $1").bind(id).execute(self.pool()).await?;
        Ok(())
    }

    pub async fn list_features(&self, project: &str) -> anyhow::Result<Vec<UserFeature>> {
        let rows: Vec<Row> = sqlx::query_as(&format!("{SELECT} WHERE project_id::text = $1 ORDER BY created_at"))
            .bind(project)
            .fetch_all(self.pool())
            .await?;
        rows.into_iter().map(from_row).collect()
    }

    async fn get_feature(&self, id: &str) -> anyhow::Result<UserFeature> {
        let row: Row = sqlx::query_as(&format!("{SELECT} WHERE id::text = $1")).bind(id).fetch_one(self.pool()).await?;
        from_row(row)
    }

    /// Draw a feature: creates its own layer (on top of the drawn group) and the feature.
    /// A self-intersecting area is rejected rather than silently repaired.
    pub async fn create_feature(&self, project: &str, kind: &str, name: &str, geometry: &Value) -> anyhow::Result<(UserLayer, UserFeature)> {
        validate_geometry(kind, geometry).map_err(anyhow::Error::msg)?;
        let mut tx = self.pool().begin().await?;
        let valid: bool = sqlx::query_scalar("SELECT ST_IsValid(ST_SetSRID(ST_GeomFromGeoJSON($1), 4326))")
            .bind(geometry.to_string())
            .fetch_one(&mut *tx)
            .await?;
        anyhow::ensure!(valid, "the {kind} is invalid (an area must not cross itself)");
        let layer_id: String = sqlx::query_scalar(
            "INSERT INTO user_layer (project_id, name, kind, sort)
             VALUES ($1::uuid, $2, 'drawn', (SELECT coalesce(min(sort), 0) - 1 FROM user_layer WHERE project_id::text = $1))
             RETURNING id::text",
        )
        .bind(project)
        .bind(name)
        .fetch_one(&mut *tx)
        .await?;
        let id: String = sqlx::query_scalar(
            "INSERT INTO user_feature (project_id, layer_id, kind, name, geom)
             VALUES ($1::uuid, $2::uuid, $3, $4, ST_SetSRID(ST_GeomFromGeoJSON($5), 4326))
             RETURNING id::text",
        )
        .bind(project)
        .bind(&layer_id)
        .bind(kind)
        .bind(name)
        .bind(geometry.to_string())
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok((self.get_user_layer(&layer_id).await?, self.get_feature(&id).await?))
    }

    /// Import features into a new layer. Invalid geometry is repaired (`ST_MakeValid`) and
    /// reduced to the feature's dimension; anything unusable is skipped and reported.
    pub async fn import_features(
        &self,
        project: &str,
        name: &str,
        source: &str,
        features: &[(Value, Value)],
    ) -> anyhow::Result<ImportReport> {
        let mut tx = self.pool().begin().await?;
        let layer_id: String = sqlx::query_scalar(
            "INSERT INTO user_layer (project_id, name, kind, source, sort)
             VALUES ($1::uuid, $2, 'imported', $3, (SELECT coalesce(min(sort), 0) - 1 FROM user_layer WHERE project_id::text = $1))
             RETURNING id::text",
        )
        .bind(project)
        .bind(name)
        .bind(source)
        .fetch_one(&mut *tx)
        .await?;

        let (mut imported, mut repaired, mut skipped) = (0, 0, Vec::new());
        for (i, (geometry, properties)) in features.iter().enumerate() {
            let gtype = geometry["type"].as_str().unwrap_or("none");
            let Some(kind) = kind_of(gtype) else {
                skipped.push(format!("feature {i}: unsupported geometry {gtype}"));
                continue;
            };
            let dim = match kind { "point" => 1, "line" => 2, _ => 3 };
            let fname = ["name", "Name", "NAME", "title", "id"]
                .iter()
                .find_map(|k| properties.get(*k).and_then(|v| v.as_str().map(str::to_owned).or_else(|| v.as_i64().map(|n| n.to_string()))))
                .unwrap_or_default();
            // Repair, keep only parts of the feature's dimension, and record whether it was invalid.
            let row: Option<(bool,)> = sqlx::query_as(
                "WITH g AS (SELECT ST_Force2D(ST_SetSRID(ST_GeomFromGeoJSON($4), 4326)) AS raw),
                      v AS (SELECT raw, ST_IsValid(raw) AS ok,
                                   CASE WHEN ST_IsValid(raw) THEN raw ELSE ST_CollectionExtract(ST_MakeValid(raw), $6) END AS geom FROM g),
                      n AS (SELECT ok, CASE WHEN GeometryType(geom) LIKE 'GEOMETRYCOLLECTION' THEN NULL
                                            WHEN ST_NumGeometries(geom) = 1 THEN ST_GeometryN(geom, 1) ELSE geom END AS geom FROM v)
                 INSERT INTO user_feature (project_id, layer_id, kind, name, geom, properties)
                 SELECT $1::uuid, $2::uuid, $3, $5, geom, $7::jsonb FROM n
                 WHERE geom IS NOT NULL AND NOT ST_IsEmpty(geom)
                 RETURNING (SELECT ok FROM n)",
            )
            .bind(project)
            .bind(&layer_id)
            .bind(kind)
            .bind(geometry.to_string())
            .bind(&fname)
            .bind(dim)
            .bind(properties.to_string())
            .fetch_optional(&mut *tx)
            .await?;
            match row {
                Some((ok,)) => {
                    imported += 1;
                    if !ok {
                        repaired += 1;
                    }
                }
                None => skipped.push(format!("feature {i}: geometry empty after repair")),
            }
        }
        tx.commit().await?;
        Ok(ImportReport { layer: self.get_user_layer(&layer_id).await?, imported, skipped, repaired })
    }

    /// Update any of name, geometry and properties.
    pub async fn update_feature(
        &self,
        id: &str,
        name: Option<&str>,
        geometry: Option<&Value>,
        properties: Option<&Value>,
    ) -> anyhow::Result<UserFeature> {
        if let Some(g) = geometry {
            let kind: String = sqlx::query_scalar("SELECT kind FROM user_feature WHERE id::text = $1").bind(id).fetch_one(self.pool()).await?;
            validate_geometry(&kind, g).map_err(anyhow::Error::msg)?;
        }
        let mut tx = self.pool().begin().await?;
        let n = sqlx::query(
            "UPDATE user_feature SET
               name = coalesce($2, name),
               geom = coalesce(ST_SetSRID(ST_GeomFromGeoJSON($3), 4326), geom),
               properties = coalesce($4::jsonb, properties),
               updated_at = now()
             WHERE id::text = $1 AND ($3 IS NULL OR ST_IsValid(ST_GeomFromGeoJSON($3)))",
        )
        .bind(id)
        .bind(name)
        .bind(geometry.map(Value::to_string))
        .bind(properties.map(Value::to_string))
        .execute(&mut *tx)
        .await?
        .rows_affected();
        anyhow::ensure!(n == 1, "feature not updated (missing, or the new geometry is invalid)");
        // A reshaped mission feature gets a new keep-out zone, unless the user edited the zone.
        if geometry.is_some() {
            sqlx::query(&format!(
                "UPDATE user_feature f SET keepout = {GENERATED_KEEPOUT}
                 FROM user_layer l WHERE l.id = f.layer_id AND f.id::text = $1 AND NOT f.keepout_edited"
            ))
            .bind(id)
            .execute(&mut *tx)
            .await?;
        }
        if let Some(n) = name {
            sqlx::query("UPDATE user_layer l SET name = $2 FROM user_feature f WHERE f.layer_id = l.id AND f.id::text = $1 AND l.kind = 'drawn'")
                .bind(id)
                .bind(n)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        self.get_feature(id).await
    }

    /// Delete a feature; a drawn feature takes its layer with it.
    pub async fn delete_feature(&self, id: &str) -> anyhow::Result<()> {
        sqlx::query(
            "WITH f AS (DELETE FROM user_feature WHERE id::text = $1 RETURNING layer_id)
             DELETE FROM user_layer l USING f WHERE l.id = f.layer_id AND l.kind = 'drawn'",
        )
        .bind(id)
        .execute(self.pool())
        .await?;
        Ok(())
    }
}
