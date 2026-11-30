//! Projects: one site (centre + square extent) with everything cached for it.

use crate::Store;
use bp_geo::{BBox, LonLat};
use serde::Serialize;
use sqlx::FromRow;

#[derive(Debug, Clone, Serialize)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub center: LonLat,
    pub bbox: BBox,
    /// Longest side [km].
    pub extent_km: f64,
    pub width_km: f64,
    pub height_km: f64,
    pub created_at: String,
}

#[derive(FromRow)]
struct Row {
    id: String,
    name: String,
    lon: f64,
    lat: f64,
    west: f64,
    south: f64,
    east: f64,
    north: f64,
    extent_km: f64,
    width_km: f64,
    height_km: f64,
    created_at: String,
}

impl From<Row> for Project {
    fn from(r: Row) -> Self {
        Self {
            id: r.id,
            name: r.name,
            center: LonLat { lon: r.lon, lat: r.lat },
            bbox: BBox { west: r.west, south: r.south, east: r.east, north: r.north },
            extent_km: r.extent_km,
            width_km: r.width_km,
            height_km: r.height_km,
            created_at: r.created_at,
        }
    }
}

const SELECT: &str = "SELECT id::text AS id, name,
        ST_X(center) AS lon, ST_Y(center) AS lat,
        ST_XMin(extent) AS west, ST_YMin(extent) AS south, ST_XMax(extent) AS east, ST_YMax(extent) AS north,
        extent_km, width_km, height_km, to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS created_at
    FROM project";

impl Store {
    pub async fn create_project(&self, name: &str, center: LonLat, bbox: BBox, extent_km: f64) -> anyhow::Result<Project> {
        let id: String = sqlx::query_scalar(
            "INSERT INTO project (name, center, extent, extent_km, width_km, height_km)
             VALUES ($1, ST_SetSRID(ST_MakePoint($2, $3), 4326), ST_MakeEnvelope($4, $5, $6, $7, 4326), $8, $8, $8)
             RETURNING id::text",
        )
        .bind(name)
        .bind(center.lon)
        .bind(center.lat)
        .bind(bbox.west)
        .bind(bbox.south)
        .bind(bbox.east)
        .bind(bbox.north)
        .bind(extent_km)
        .fetch_one(self.pool())
        .await?;
        self.get_project(&id).await?.ok_or_else(|| anyhow::anyhow!("project {id} vanished after insert"))
    }

    /// Replace a project's extent (already validated); the centre moves to the new middle.
    pub async fn set_extent(&self, id: &str, b: BBox, width_km: f64, height_km: f64) -> anyhow::Result<Project> {
        let n = sqlx::query(
            "UPDATE project SET extent = ST_MakeEnvelope($2, $3, $4, $5, 4326),
                    center = ST_SetSRID(ST_MakePoint(($2 + $4) / 2, ($3 + $5) / 2), 4326),
                    width_km = $6, height_km = $7, extent_km = greatest($6, $7)
             WHERE id::text = $1",
        )
        .bind(id)
        .bind(b.west)
        .bind(b.south)
        .bind(b.east)
        .bind(b.north)
        .bind(width_km)
        .bind(height_km)
        .execute(self.pool())
        .await?
        .rows_affected();
        anyhow::ensure!(n == 1, "no project with id {id}");
        self.get_project(id).await?.ok_or_else(|| anyhow::anyhow!("project {id} vanished"))
    }

    /// All projects, most recent first.
    pub async fn list_projects(&self) -> anyhow::Result<Vec<Project>> {
        let rows: Vec<Row> = sqlx::query_as(&format!("{SELECT} ORDER BY created_at DESC"))
            .fetch_all(self.pool())
            .await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    pub async fn get_project(&self, id: &str) -> anyhow::Result<Option<Project>> {
        let row: Option<Row> = sqlx::query_as(&format!("{SELECT} WHERE id::text = $1"))
            .bind(id)
            .fetch_optional(self.pool())
            .await?;
        Ok(row.map(Into::into))
    }
}
