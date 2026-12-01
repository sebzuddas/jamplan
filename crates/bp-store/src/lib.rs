//! Local geodata store backed by PostGIS (ADR-0002).
//!
//! The rest of the system talks to [`Store`]. A GeoPackage/SQLite implementation for the field
//! build (ENV-004) can sit behind the same surface later.

mod features;
mod layers;
mod mission;
mod nodes;
pub use mission::{Band, MissionFeature};
mod project;
pub use nodes::RfNode;
pub use features::{ImportReport, UserFeature, UserLayer};
pub use layers::{DemSummary, ImageryScene, OsmCounts, SceneRef};
pub use project::Project;

use anyhow::Context;
use sqlx::postgres::{PgPool, PgPoolOptions};
use std::time::Duration;

/// Default URL of the development database started by `just db-up`.
pub const DEFAULT_DATABASE_URL: &str = "postgres://bp:bp@127.0.0.1:5432/bulletproof";

/// Database URL from `BP_DATABASE_URL`, falling back to the dev compose service.
pub fn database_url() -> String {
    std::env::var("BP_DATABASE_URL").unwrap_or_else(|_| DEFAULT_DATABASE_URL.to_owned())
}

#[derive(Clone)]
pub struct Store {
    pool: PgPool,
}

impl Store {
    /// Connect and apply pending migrations.
    pub async fn connect(url: &str) -> anyhow::Result<Self> {
        let pool = PgPoolOptions::new()
            .max_connections(16)
            .acquire_timeout(Duration::from_secs(30))
            .connect(url)
            .await
            .with_context(|| format!("connecting to PostGIS at {}", redact(url)))?;
        sqlx::migrate!("./migrations").run(&pool).await.context("running migrations")?;
        Ok(Self { pool })
    }

    pub fn pool(&self) -> &PgPool {
        &self.pool
    }

    /// Fetch a cached tile's bytes and content type.
    pub async fn get_tile(&self, layer: &str, z: u8, x: u32, y: u32) -> anyhow::Result<Option<(Vec<u8>, String)>> {
        let row: Option<(Vec<u8>, String)> = sqlx::query_as(
            "SELECT bytes, content_type FROM tile_cache WHERE layer = $1 AND z = $2 AND x = $3 AND y = $4",
        )
        .bind(layer)
        .bind(i16::from(z))
        .bind(x as i32)
        .bind(y as i32)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row)
    }

    /// Insert or replace a cached tile.
    pub async fn put_tile(
        &self,
        layer: &str,
        (z, x, y): (u8, u32, u32),
        bytes: &[u8],
        content_type: &str,
        source: &str,
    ) -> anyhow::Result<()> {
        sqlx::query(
            "INSERT INTO tile_cache (layer, z, x, y, bytes, content_type, source)
             VALUES ($1, $2, $3, $4, $5, $6, $7)
             ON CONFLICT (layer, z, x, y) DO UPDATE
             SET bytes = EXCLUDED.bytes, content_type = EXCLUDED.content_type,
                 source = EXCLUDED.source, fetched_at = now()",
        )
        .bind(layer)
        .bind(i16::from(z))
        .bind(x as i32)
        .bind(y as i32)
        .bind(bytes)
        .bind(content_type)
        .bind(source)
        .execute(&self.pool)
        .await?;
        Ok(())
    }
}

/// Hide the password in a connection URL before logging it.
fn redact(url: &str) -> String {
    match (url.find("://"), url.rfind('@')) {
        (Some(s), Some(at)) if at > s => {
            let creds = &url[s + 3..at];
            let user = creds.split(':').next().unwrap_or("");
            format!("{}{}:***{}", &url[..s + 3], user, &url[at..])
        }
        _ => url.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Smoke test against the dev database. Skips (passes) when PostGIS is not running,
    /// so `cargo test` works without Docker; `just test` starts the database first.
    #[tokio::test]
    async fn tile_cache_round_trip() {
        let Ok(store) = Store::connect(&database_url()).await else {
            eprintln!("PostGIS not reachable; skipping");
            return;
        };
        let bytes = [1u8, 2, 3, 4];
        store.put_tile("_test", (3, 4, 5), &bytes, "application/octet-stream", "test").await.unwrap();
        let (got, ct) = store.get_tile("_test", 3, 4, 5).await.unwrap().unwrap();
        assert_eq!(got, bytes);
        assert_eq!(ct, "application/octet-stream");
        sqlx::query("DELETE FROM tile_cache WHERE layer = '_test'").execute(store.pool()).await.unwrap();
    }

    /// The extent must survive PostGIS unchanged (lon/lat order, envelope corners).
    #[tokio::test]
    async fn project_round_trip() {
        let Ok(store) = Store::connect(&database_url()).await else {
            eprintln!("PostGIS not reachable; skipping");
            return;
        };
        let c = bp_geo::LonLat { lon: -3.19, lat: 55.95 };
        let b = bp_geo::extent::square_bbox(c, 5.0);
        let p = store.create_project("_test", c, b, 5.0).await.unwrap();
        assert_eq!((p.center, p.bbox, p.extent_km), (c, b, 5.0));
        assert!(store.list_projects().await.unwrap().iter().any(|q| q.id == p.id));

        // OSM features stored and served as a non-empty vector tile over the site.
        let osm = r#"{"elements":[{"type":"way","id":1,"tags":{"building":"yes","height":"20"},
            "geometry":[{"lat":55.95,"lon":-3.19},{"lat":55.95,"lon":-3.189},{"lat":55.951,"lon":-3.189},{"lat":55.95,"lon":-3.19}]}]}"#;
        store.replace_osm(&p.id, &bp_geo::osm::parse_overpass(osm).unwrap()).await.unwrap();
        assert_eq!(store.osm_counts(&p.id).await.unwrap().buildings, 1);
        let (x, y) = bp_geo::tile::tile_for(c, 15);
        assert!(!store.vector_tile(&p.id, 15, x, y).await.unwrap().is_empty());
        // A digitised area is measured on the ellipsoid; a self-crossing one is rejected.
        let sq = |d: f64| serde_json::json!({"type": "Polygon", "coordinates": [[[-3.19, 55.95], [-3.19 + d, 55.95], [-3.19 + d, 55.95 + d], [-3.19, 55.95 + d], [-3.19, 55.95]]]});
        let (layer, a) = store.create_feature(&p.id, "area", "zone", &sq(0.01)).await.unwrap();
        assert_eq!((layer.kind.as_str(), layer.feature_count, a.layer_id.as_str()), ("drawn", 1, layer.id.as_str()));
        let expect = 0.01_f64.to_radians().powi(2) * 6_371_000.0_f64.powi(2) * 55.95_f64.to_radians().cos();
        assert!((a.area_m2.unwrap() / expect - 1.0).abs() < 0.01, "area {:?} vs {expect}", a.area_m2);
        let bowtie = serde_json::json!({"type": "Polygon", "coordinates": [[[0.0, 0.0], [1.0, 1.0], [1.0, 0.0], [0.0, 1.0], [0.0, 0.0]]]});
        assert!(store.create_feature(&p.id, "area", "bad", &bowtie).await.is_err());
        assert!(store.create_feature(&p.id, "line", "bad", &serde_json::json!({"type": "LineString", "coordinates": [[0.0, 0.0]]})).await.is_err());

        // Import repairs a bow-tie (kept as an area), skips an unsupported type, keeps attributes.
        let feats = vec![
            (bowtie.clone(), serde_json::json!({"name": "tie", "class": "x"})),
            (serde_json::json!({"type": "GeometryCollection", "geometries": []}), serde_json::json!({})),
        ];
        let r = store.import_features(&p.id, "import", "test.geojson", &feats).await.unwrap();
        assert_eq!((r.imported, r.repaired, r.skipped.len(), r.layer.feature_count), (1, 1, 1, 1));

        // An important asset with a 100 m buffer keeps nodes out within 100 m, not beyond.
        store.set_layer_role(&layer.id, "asset", 100.0).await.unwrap();
        let corner = bp_geo::LonLat { lon: -3.19 - 0.0010, lat: 55.95 }; // ~62 m west of the area
        let far = bp_geo::LonLat { lon: -3.19 - 0.0030, lat: 55.95 }; // ~188 m west
        assert!(store.keepout_violation(&p.id, corner).await.unwrap().is_some());
        assert!(store.keepout_violation(&p.id, far).await.unwrap().is_none());

        sqlx::query("DELETE FROM project WHERE id::text = $1").bind(&p.id).execute(store.pool()).await.unwrap();
    }
}
