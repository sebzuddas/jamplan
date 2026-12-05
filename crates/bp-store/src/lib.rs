//! Local geodata store backed by PostGIS (ADR-0002).
//!
//! The rest of the system talks to [`Store`]. A GeoPackage/SQLite implementation for the field
//! build (ENV-004) can sit behind the same surface later.

mod features;
mod layers;
mod mission;
mod nodes;
pub use mission::{Band, KeepOut, MissionFeature};
mod project;
mod runs;
mod sim;
pub use sim::{SimEvent, SimSample};
pub use nodes::RfNode;
pub use runs::{OptIteration, RunSummary};
pub use features::{ImportReport, UserFeature, UserLayer};
pub use layers::{DemSummary, ImageryScene, OsmCounts, SceneRef};
pub use project::Project;

use anyhow::Context;
use sqlx::postgres::{PgPool, PgPoolOptions};
use std::time::Duration;

/// Host port of the development database started by `just db-up` (`docker/compose.yml`).
/// Not 5432, so a locally installed PostgreSQL never clashes with it.
pub const DEFAULT_DB_PORT: u16 = 55432;

/// Database URL: `BP_DATABASE_URL` if set, otherwise the dev compose service on `BP_DB_PORT`
/// (default [`DEFAULT_DB_PORT`]), the same variable compose publishes the port on.
pub fn database_url() -> String {
    std::env::var("BP_DATABASE_URL").unwrap_or_else(|_| {
        let port = std::env::var("BP_DB_PORT").unwrap_or_else(|_| DEFAULT_DB_PORT.to_string());
        format!("postgres://bp:bp@127.0.0.1:{port}/bulletproof")
    })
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
        store.set_layer_role(&layer.id, "asset", 100.0, false).await.unwrap();
        let corner = bp_geo::LonLat { lon: -3.19 - 0.0010, lat: 55.95 }; // ~62 m west of the area
        let far = bp_geo::LonLat { lon: -3.19 - 0.0030, lat: 55.95 }; // ~188 m west
        assert!(store.keepout_violation(&p.id, corner).await.unwrap().is_some());
        assert!(store.keepout_violation(&p.id, far).await.unwrap().is_none());

        sqlx::query("DELETE FROM project WHERE id::text = $1").bind(&p.id).execute(store.pool()).await.unwrap();
    }

    /// AoI keep-out zones: generated from the buffer, editable by hand, and only regenerated
    /// over an edit when forced.
    #[tokio::test]
    async fn aoi_keepout() {
        let Ok(store) = Store::connect(&database_url()).await else {
            eprintln!("PostGIS not reachable; skipping");
            return;
        };
        let c = bp_geo::LonLat { lon: -3.19, lat: 55.95 };
        let p = store.create_project("_test_keepout", c, bp_geo::extent::square_bbox(c, 5.0), 5.0).await.unwrap();
        let sq = |lon: f64, d: f64| serde_json::json!({"type": "Polygon", "coordinates": [[[lon, 55.95], [lon + d, 55.95], [lon + d, 55.95 + d], [lon, 55.95 + d], [lon, 55.95]]]});
        // A point `m` metres west of the AoI's west edge.
        let west = |m: f64| bp_geo::LonLat { lon: -3.19 - m / (111_320.0 * 55.95_f64.to_radians().cos()), lat: 55.9505 };
        let blocked = |at| { let s = &store; let id = &p.id; async move { s.keepout_violation(id, at).await.unwrap().is_some() } };
        let (layer, aoi) = store.create_feature(&p.id, "area", "AoI 1", &sq(-3.19, 0.001)).await.unwrap();

        store.set_layer_role(&layer.id, "aoi", 0.0, false).await.unwrap();
        assert!(store.keepout_zones(&p.id).await.unwrap().is_empty(), "buffer 0 gives no zone");

        store.set_layer_role(&layer.id, "aoi", 100.0, false).await.unwrap();
        assert_eq!(store.keepout_zones(&p.id).await.unwrap().len(), 1);
        assert!(blocked(west(90.0)).await && !blocked(west(110.0)).await);

        // A hand-edited zone replaces the generated one and survives reshaping the AoI.
        store.update_keepout(&aoi.id, &sq(-3.20, 0.001)).await.unwrap();
        store.update_feature(&aoi.id, None, Some(&sq(-3.19, 0.002)), None).await.unwrap();
        assert!(store.keepout_zones(&p.id).await.unwrap()[0].edited);
        assert!(!blocked(west(90.0)).await && blocked(bp_geo::LonLat { lon: -3.1995, lat: 55.9505 }).await);

        // Changing the buffer over an edit needs `force`, which regenerates the zone.
        assert!(store.set_layer_role(&layer.id, "aoi", 50.0, false).await.is_err());
        store.set_layer_role(&layer.id, "aoi", 50.0, true).await.unwrap();
        assert!(!store.keepout_zones(&p.id).await.unwrap()[0].edited);
        assert!(blocked(west(40.0)).await && !blocked(west(60.0)).await);

        sqlx::query("DELETE FROM project WHERE id::text = $1").bind(&p.id).execute(store.pool()).await.unwrap();
    }

    /// Runs: 100 iterations written to the hypertable come back in order (STO-004, STO-006).
    #[tokio::test]
    async fn run_round_trip() {
        let Ok(store) = Store::connect(&database_url()).await else {
            eprintln!("PostGIS not reachable; skipping");
            return;
        };
        let c = bp_geo::LonLat { lon: -3.19, lat: 55.95 };
        let p = store.create_project("_test_runs", c, bp_geo::extent::square_bbox(c, 5.0), 5.0).await.unwrap();
        let e = store.create_experiment(&p.id, "placement", "test", &serde_json::json!({ "k": 3 })).await.unwrap();
        let run = store.create_run(&e, 7).await.unwrap();
        let its: Vec<OptIteration> = (0..100)
            .map(|i| OptIteration { iter: i, best_fitness: i as f64 / 100.0, coverage: 0.5, nodes_on: 2, best_layout: serde_json::json!([{ "lon": -3.19, "lat": 55.95, "on": true }]) })
            .collect();
        for it in its.iter().rev() {
            store.append_iteration(&run, it).await.unwrap(); // written out of order on purpose
        }
        assert_eq!(store.iterations(&run).await.unwrap(), its);
        store.finish_run(&run, "done", Some(&serde_json::json!({ "ok": true })), None).await.unwrap();
        let r = store.list_runs(&p.id, "placement").await.unwrap();
        assert_eq!((r.len(), r[0].status.as_str(), r[0].iterations, r[0].seed), (1, "done", 100, 7));
        assert!(store.list_runs(&p.id, "simulation").await.unwrap().is_empty());
        store.delete_run(&run).await.unwrap();
        assert!(store.list_runs(&p.id, "placement").await.unwrap().is_empty());
        sqlx::query("DELETE FROM project WHERE id::text = $1").bind(&p.id).execute(store.pool()).await.unwrap();
    }
    /// Simulation traces: samples and events come back in time order; deleting the run removes them.
    #[tokio::test]
    async fn sim_trace_round_trip() {
        let Ok(store) = Store::connect(&database_url()).await else {
            eprintln!("PostGIS not reachable; skipping");
            return;
        };
        let c = bp_geo::LonLat { lon: -3.19, lat: 55.95 };
        let p = store.create_project("_test_sim", c, bp_geo::extent::square_bbox(c, 5.0), 5.0).await.unwrap();
        let e = store.create_experiment(&p.id, "simulation", "test", &serde_json::json!({})).await.unwrap();
        let run = store.create_run(&e, 1).await.unwrap();
        let samples: Vec<SimSample> = (0..6000)
            .map(|i| SimSample {
                trial: 0, drone: i % 3, t_ms: (i / 3) as i64 * 500, lon: -3.19, lat: 55.95 + i as f64 * 1e-6, alt_m: 30.0,
                heading_deg: 180.0, speed_m_s: 24.0, mode: "flying".into(), inertial: false,
                links: serde_json::json!([{ "role": "command", "q": 0.9, "js_db": -3.0, "sinr_db": 12.0, "up": true }]),
            })
            .collect();
        let mut shuffled = samples.clone();
        shuffled.reverse();
        store.append_sim_samples(&run, &shuffled).await.unwrap();
        let events: Vec<SimEvent> = ["launch", "link_down", "failsafe", "crashed"]
            .iter()
            .map(|k| SimEvent { trial: 0, t_ms: 1000, drone: 1, kind: (*k).into(), detail: String::new() })
            .collect();
        store.append_sim_events(&run, &events).await.unwrap();
        assert_eq!(store.sim_samples(&run, 0).await.unwrap(), samples);
        assert_eq!(store.sim_events(&run, 0).await.unwrap(), events, "same time: kept in order");
        assert!(store.sim_samples(&run, 1).await.unwrap().is_empty());
        store.delete_run(&run).await.unwrap();
        let left: i64 = sqlx::query_scalar("SELECT count(*) FROM sim_sample WHERE run_id::text = $1").bind(&run).fetch_one(store.pool()).await.unwrap();
        assert_eq!(left, 0);
        sqlx::query("DELETE FROM project WHERE id::text = $1").bind(&p.id).execute(store.pool()).await.unwrap();
    }

    /// Clip the EGM2008 grid into a dev project and sample it (opt-in; leaves the geoid loaded):
    ///   BP_GEOID_FILE=<us_nga_egm08_25.tif> BP_GEOID_PROJECT=<id> cargo test -p bp-store -- --ignored geoid
    #[tokio::test]
    #[ignore]
    async fn geoid_clip_and_sample() {
        let store = Store::connect(&database_url()).await.unwrap();
        let project = std::env::var("BP_GEOID_PROJECT").expect("set BP_GEOID_PROJECT");
        let grid = std::fs::read(std::env::var("BP_GEOID_FILE").expect("set BP_GEOID_FILE")).unwrap();
        let p = store.get_project(&project).await.unwrap().expect("project");
        store.replace_geoid(&project, p.bbox, &grid).await.unwrap();
        let mid = bp_geo::LonLat { lon: (p.bbox.west + p.bbox.east) / 2.0, lat: (p.bbox.south + p.bbox.north) / 2.0 };
        let n = store.geoid_undulation(&project, mid).await.unwrap().expect("undulation inside the site");
        eprintln!("N at {mid:?} = {n:.3} m");
        // EGM2008 spans about −107 m to +86 m.
        assert!((-110.0..=90.0).contains(&n));
        // Bilinear: a point between two nearby points lies between their values (smooth field).
        let east = bp_geo::LonLat { lon: mid.lon + 0.01, ..mid };
        let half = bp_geo::LonLat { lon: mid.lon + 0.005, ..mid };
        let (ne, nh) = (store.geoid_undulation(&project, east).await.unwrap().unwrap(), store.geoid_undulation(&project, half).await.unwrap().unwrap());
        assert!(nh >= n.min(ne) - 0.01 && nh <= n.max(ne) + 0.01, "{n} {nh} {ne}");
        // Nothing far outside the clip.
        assert!(store.geoid_undulation(&project, bp_geo::LonLat { lon: mid.lon + 5.0, lat: mid.lat }).await.unwrap().is_none());
    }
}
