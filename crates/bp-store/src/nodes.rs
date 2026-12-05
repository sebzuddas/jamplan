//! RF nodes (S4). The specification is opaque JSON here; bp-app validates it with bp-world.

use crate::Store;
use bp_geo::LonLat;
use serde::Serialize;
use serde_json::Value;

#[derive(Debug, Clone, Serialize)]
pub struct RfNode {
    pub id: String,
    pub name: String,
    pub archetype: Option<String>,
    pub position: LonLat,
    pub spec: Value,
}

type Row = (String, String, Option<String>, f64, f64, Value);

const SELECT: &str = "SELECT id::text, name, archetype, ST_X(geom), ST_Y(geom), spec FROM rf_node";

fn from_row((id, name, archetype, lon, lat, spec): Row) -> RfNode {
    RfNode { id, name, archetype, position: LonLat { lon, lat }, spec }
}

impl Store {
    pub async fn list_nodes(&self, project: &str) -> anyhow::Result<Vec<RfNode>> {
        let rows: Vec<Row> = sqlx::query_as(&format!("{SELECT} WHERE project_id::text = $1 ORDER BY created_at"))
            .bind(project)
            .fetch_all(self.pool())
            .await?;
        Ok(rows.into_iter().map(from_row).collect())
    }

    pub async fn get_node(&self, id: &str) -> anyhow::Result<RfNode> {
        let row: Row = sqlx::query_as(&format!("{SELECT} WHERE id::text = $1")).bind(id).fetch_one(self.pool()).await?;
        Ok(from_row(row))
    }

    pub async fn create_node(&self, project: &str, name: &str, archetype: Option<&str>, at: LonLat, spec: &Value) -> anyhow::Result<RfNode> {
        let id: String = sqlx::query_scalar(
            "INSERT INTO rf_node (project_id, name, archetype, geom, spec)
             VALUES ($1::uuid, $2, $3, ST_SetSRID(ST_MakePoint($4, $5), 4326), $6::jsonb) RETURNING id::text",
        )
        .bind(project)
        .bind(name)
        .bind(archetype)
        .bind(at.lon)
        .bind(at.lat)
        .bind(spec.to_string())
        .fetch_one(self.pool())
        .await?;
        self.get_node(&id).await
    }

    /// Update name, specification and/or position.
    pub async fn update_node(&self, id: &str, name: Option<&str>, spec: Option<&Value>, at: Option<LonLat>) -> anyhow::Result<RfNode> {
        let n = sqlx::query(
            "UPDATE rf_node SET name = coalesce($2, name), spec = coalesce($3::jsonb, spec),
                    geom = CASE WHEN $4::float8 IS NULL THEN geom ELSE ST_SetSRID(ST_MakePoint($4, $5), 4326) END,
                    updated_at = now()
             WHERE id::text = $1",
        )
        .bind(id)
        .bind(name)
        .bind(spec.map(Value::to_string))
        .bind(at.map(|p| p.lon))
        .bind(at.map(|p| p.lat))
        .execute(self.pool())
        .await?
        .rows_affected();
        anyhow::ensure!(n == 1, "no RF node {id}");
        self.get_node(id).await
    }

    pub async fn project_of_node(&self, id: &str) -> anyhow::Result<String> {
        Ok(sqlx::query_scalar("SELECT project_id::text FROM rf_node WHERE id::text = $1").bind(id).fetch_one(self.pool()).await?)
    }

    pub async fn delete_node(&self, id: &str) -> anyhow::Result<()> {
        sqlx::query("DELETE FROM rf_node WHERE id::text = $1").bind(id).execute(self.pool()).await?;
        Ok(())
    }

    /// Height [m] of the tallest OSM building under a point (9 m when untagged, as in
    /// `building_footprints`), or None off buildings. A node there stands on the roof.
    pub async fn building_height_at(&self, project: &str, at: bp_geo::LonLat) -> anyhow::Result<Option<f64>> {
        Ok(sqlx::query_scalar(
            "SELECT max(coalesce(f.height_m, 9))
             FROM osm_feature f
             WHERE f.project_id::text = $1 AND f.kind = 'building'
               AND ST_Intersects(f.geom, ST_SetSRID(ST_MakePoint($2, $3), 4326))",
        )
        .bind(project)
        .bind(at.lon)
        .bind(at.lat)
        .fetch_one(self.pool())
        .await?)
    }

    /// Building footprints over a box as (GeoJSON polygon, height m), multipolygons split.
    pub async fn building_footprints(&self, project: &str, b: bp_geo::BBox) -> anyhow::Result<Vec<(Value, f64)>> {
        let rows: Vec<(String, f64)> = sqlx::query_as(
            "SELECT ST_AsGeoJSON(d.geom, 7), coalesce(f.height_m, 9)
             FROM osm_feature f, LATERAL ST_Dump(f.geom) d
             WHERE f.project_id::text = $1 AND f.kind = 'building'
               AND GeometryType(d.geom) = 'POLYGON'
               AND f.geom && ST_MakeEnvelope($2, $3, $4, $5, 4326)",
        )
        .bind(project)
        .bind(b.west)
        .bind(b.south)
        .bind(b.east)
        .bind(b.north)
        .fetch_all(self.pool())
        .await?;
        rows.into_iter().map(|(g, h)| Ok((serde_json::from_str(&g)?, h))).collect()
    }

    /// Power network features over a box as (GeoJSON point, line or polygon, `power` tag value),
    /// multi-geometries split (for placement siting).
    pub async fn power_features(&self, project: &str, b: bp_geo::BBox) -> anyhow::Result<Vec<(Value, String)>> {
        self.osm_parts(project, b, "power", "coalesce(f.tags->>'power', '')", "('POINT', 'LINESTRING', 'POLYGON')").await
    }

    /// Vegetation areas over a box as (GeoJSON polygon, class: wood, forest, scrub, ...).
    pub async fn vegetation_areas(&self, project: &str, b: bp_geo::BBox) -> anyhow::Result<Vec<(Value, String)>> {
        self.osm_parts(project, b, "vegetation", "coalesce(f.tags->>'natural', f.tags->>'landuse', '')", "('POLYGON')").await
    }

    async fn osm_parts(&self, project: &str, b: bp_geo::BBox, kind: &str, class: &str, types: &str) -> anyhow::Result<Vec<(Value, String)>> {
        let rows: Vec<(String, String)> = sqlx::query_as(&format!(
            "SELECT ST_AsGeoJSON(d.geom, 7), {class}
             FROM osm_feature f, LATERAL ST_Dump(f.geom) d
             WHERE f.project_id::text = $1 AND f.kind = $6
               AND GeometryType(d.geom) IN {types}
               AND f.geom && ST_MakeEnvelope($2, $3, $4, $5, 4326)"
        ))
        .bind(project)
        .bind(b.west)
        .bind(b.south)
        .bind(b.east)
        .bind(b.north)
        .bind(kind)
        .fetch_all(self.pool())
        .await?;
        rows.into_iter().map(|(g, c)| Ok((serde_json::from_str(&g)?, c))).collect()
    }

    /// Whether a point lies inside the project's site extent.
    pub async fn inside_site(&self, project: &str, at: LonLat) -> anyhow::Result<bool> {
        Ok(sqlx::query_scalar("SELECT ST_Intersects(extent, ST_SetSRID(ST_MakePoint($2, $3), 4326)) FROM project WHERE id::text = $1")
            .bind(project)
            .bind(at.lon)
            .bind(at.lat)
            .fetch_one(self.pool())
            .await?)
    }
}
