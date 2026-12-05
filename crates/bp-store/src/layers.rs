//! S2 layer data: DEM rasters, OSM features (served as MVT) and the imagery scene.

use crate::Store;
use bp_geo::{BBox, osm::OsmFeature};
use bp_terrain::{Dem, Grid};
use serde::Serialize;

/// No-data value written into DEM rasters (GLO-30 has none of its own).
const NODATA: f32 = -32767.0;

/// Plausible terrain heights [m]. Anything outside is treated as no-data (guards data stored
/// before the no-data fix, and any fill value a source uses).
fn valid_height(v: f32) -> bool {
    v.is_finite() && (-500.0..9000.0).contains(&v)
}

#[derive(Debug, Clone, Serialize)]
pub struct DemSummary {
    pub source: String,
    pub tiles: i64,
    pub resolution_m: Option<(f64, f64)>,
    /// Extent of the stored DEM (wider than the site).
    pub bounds: Option<BBox>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ImageryScene {
    pub provider: String,
    pub item_id: String,
    pub acquired_at: String,
    pub cloud_cover: Option<f64>,
    pub tile_template: String,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct OsmCounts {
    pub roads: i64,
    pub buildings: i64,
    pub power: i64,
    pub vegetation: i64,
    pub buildings_height_estimated: i64,
}

impl Store {
    /// Replace the project's DEM with clips of the given GeoTIFFs (decoded by PostGIS's GDAL) to
    /// `clip`, which the caller sets wider than the site so terrain around it is known too.
    pub async fn replace_dem(&self, project: &str, clip: BBox, tiles: &[(String, Vec<u8>)]) -> anyhow::Result<()> {
        let bbox = clip;
        let mut tx = self.pool().begin().await?;
        sqlx::query("SET LOCAL postgis.gdal_enabled_drivers = 'GTiff'").execute(&mut *tx).await?;
        // Serialise concurrent replacements of the same project's data (e.g. two app instances).
        sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1))").bind(project).execute(&mut *tx).await?;
        sqlx::query("DELETE FROM raster_layer WHERE project_id::text = $1 AND kind = 'dem'")
            .bind(project)
            .execute(&mut *tx)
            .await?;
        for (source, bytes) in tiles {
            sqlx::query(
                "INSERT INTO raster_layer (project_id, kind, source, rast)
                 SELECT $1::uuid, 'dem', $2, ST_Clip(r, ST_MakeEnvelope($4, $5, $6, $7, 4326), true)
                 -- GLO-30 declares no no-data value; without one ST_Clip fills with -3.4e38.
                 FROM (SELECT ST_SetBandNoDataValue(ST_FromGDALRaster($3, 4326), 1, $8) AS r) s
                 WHERE ST_Intersects(ST_Envelope(r), ST_MakeEnvelope($4, $5, $6, $7, 4326))",
            )
            .bind(project)
            .bind(source)
            .bind(bytes.as_slice())
            .bind(bbox.west)
            .bind(bbox.south)
            .bind(bbox.east)
            .bind(bbox.north)
            .bind(f64::from(NODATA))
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// Replace the project's geoid raster with a clip of the global EGM2008 grid (GeoTIFF bytes,
    /// decoded by PostGIS's GDAL) to `clip` plus a margin of two grid cells, so bilinear
    /// interpolation works up to the edge.
    pub async fn replace_geoid(&self, project: &str, clip: BBox, grid: &[u8]) -> anyhow::Result<()> {
        let m = 0.1; // degrees: > two 2.5' cells
        let mut tx = self.pool().begin().await?;
        sqlx::query("SET LOCAL postgis.gdal_enabled_drivers = 'GTiff'").execute(&mut *tx).await?;
        sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1))").bind(project).execute(&mut *tx).await?;
        sqlx::query("DELETE FROM raster_layer WHERE project_id::text = $1 AND kind = 'geoid'").bind(project).execute(&mut *tx).await?;
        sqlx::query(
            "INSERT INTO raster_layer (project_id, kind, source, rast)
             SELECT $1::uuid, 'geoid', 'EGM2008 2.5'' (NGA, via PROJ)', ST_Clip(ST_FromGDALRaster($2, 4326), ST_MakeEnvelope($3, $4, $5, $6, 4326), true)",
        )
        .bind(project)
        .bind(grid)
        .bind(clip.west - m)
        .bind(clip.south - m)
        .bind(clip.east + m)
        .bind(clip.north + m)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Whether the project has a geoid raster (projects whose terrain predates ADR-0015 do not).
    pub async fn has_geoid(&self, project: &str) -> anyhow::Result<bool> {
        Ok(sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM raster_layer WHERE project_id::text = $1 AND kind = 'geoid')")
            .bind(project)
            .fetch_one(self.pool())
            .await?)
    }

    /// EGM2008 geoid undulation N at a point [m] (bilinear), or `None` when the project has no
    /// geoid raster there. Height above the ellipsoid = height above mean sea level + N.
    pub async fn geoid_undulation(&self, project: &str, at: bp_geo::LonLat) -> anyhow::Result<Option<f64>> {
        Ok(sqlx::query_scalar(
            "SELECT ST_Value(rast, 1, ST_SetSRID(ST_MakePoint($2, $3), 4326), true, 'bilinear')
             FROM raster_layer
             WHERE project_id::text = $1 AND kind = 'geoid' AND ST_Intersects(rast, ST_SetSRID(ST_MakePoint($2, $3), 4326))
             LIMIT 1",
        )
        .bind(project)
        .bind(at.lon)
        .bind(at.lat)
        .fetch_optional(self.pool())
        .await?
        .flatten())
    }

    /// Load the project's DEM into memory, or `None` if it has not been fetched.
    pub async fn load_dem(&self, project: &str) -> anyhow::Result<Option<Dem>> {
        type Row = (String, f64, f64, f64, f64, i32, i32, Vec<Option<f32>>);
        let rows: Vec<Row> = sqlx::query_as(
            "SELECT source, ST_UpperLeftX(rast), ST_UpperLeftY(rast), ST_ScaleX(rast), ST_ScaleY(rast),
                    ST_Width(rast), ST_Height(rast),
                    ARRAY(SELECT unnest(ST_DumpValues(rast, 1, true)))::real[]
             FROM raster_layer WHERE project_id::text = $1 AND kind = 'dem' ORDER BY id",
        )
        .bind(project)
        .fetch_all(self.pool())
        .await?;
        if rows.is_empty() {
            return Ok(None);
        }
        let mut dem = Dem { source: "Copernicus GLO-30 (DSM)".into(), grids: Vec::new() };
        for (_src, west, north, sx, sy, w, h, vals) in rows {
            let (nx, ny) = (w as usize, h as usize);
            anyhow::ensure!(vals.len() == nx * ny, "DEM raster has {} values, expected {}", vals.len(), nx * ny);
            dem.grids.push(Grid {
                west,
                north,
                dlon: sx,
                dlat: -sy, // ScaleY is negative for north-up rasters
                nx,
                ny,
                data: vals.into_iter().map(|v| v.filter(|&h| valid_height(h)).unwrap_or(f32::NAN)).collect(),
            });
        }
        Ok(Some(dem))
    }

    pub async fn dem_summary(&self, project: &str) -> anyhow::Result<Option<DemSummary>> {
        type Row = (i64, Option<f64>, Option<f64>, Option<f64>, Option<f64>, Option<f64>, Option<f64>, Option<f64>);
        let row: Row = sqlx::query_as(
            "SELECT count(*), avg(abs(ST_ScaleX(rast))), avg(abs(ST_ScaleY(rast))), avg(ST_Y(ST_Centroid(ST_Envelope(rast)))),
                    min(ST_XMin(ST_Envelope(rast))), min(ST_YMin(ST_Envelope(rast))),
                    max(ST_XMax(ST_Envelope(rast))), max(ST_YMax(ST_Envelope(rast)))
             FROM raster_layer WHERE project_id::text = $1 AND kind = 'dem'",
        )
        .bind(project)
        .fetch_one(self.pool())
        .await?;
        Ok(match row {
            (0, ..) => None,
            (n, sx, sy, lat, w, s, e, nn) => Some(DemSummary {
                bounds: match (w, s, e, nn) {
                    (Some(west), Some(south), Some(east), Some(north)) => Some(BBox { west, south, east, north }),
                    _ => None,
                },
                source: "Copernicus GLO-30 (DSM)".into(),
                tiles: n,
                resolution_m: match (sx, sy, lat) {
                    (Some(sx), Some(sy), Some(lat)) => Some((sx * 111_320.0 * lat.to_radians().cos(), sy * 110_574.0)),
                    _ => None,
                },
            }),
        })
    }

    /// Replace the project's OSM features in one transaction (edited features are kept).
    pub async fn replace_osm(&self, project: &str, features: &[OsmFeature]) -> anyhow::Result<()> {
        self.write_osm(project, features, true).await
    }

    /// Add OSM features (e.g. from strips added when the site grew); existing ones are kept.
    pub async fn merge_osm(&self, project: &str, features: &[OsmFeature]) -> anyhow::Result<()> {
        self.write_osm(project, features, false).await
    }

    async fn write_osm(&self, project: &str, features: &[OsmFeature], replace: bool) -> anyhow::Result<()> {
        let mut tx = self.pool().begin().await?;
        // Serialise concurrent replacements of the same project's data (e.g. two app instances).
        sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1))").bind(project).execute(&mut *tx).await?;
        // Features the user edited are kept; the insert below skips them (same osm_id).
        if replace {
            sqlx::query("DELETE FROM osm_feature WHERE project_id::text = $1 AND NOT edited").bind(project).execute(&mut *tx).await?;
        }
        for chunk in features.chunks(5_000) {
            let ids: Vec<&str> = chunk.iter().map(|f| f.osm_id.as_str()).collect();
            let kinds: Vec<&str> = chunk.iter().map(|f| f.kind.as_str()).collect();
            let geoms: Vec<String> = chunk.iter().map(|f| f.geometry.to_string()).collect();
            let tags: Vec<String> = chunk.iter().map(|f| serde_json::Value::Object(f.tags.clone()).to_string()).collect();
            let heights: Vec<Option<f64>> = chunk.iter().map(|f| f.height_m).collect();
            let est: Vec<bool> = chunk.iter().map(|f| f.height_estimated).collect();
            sqlx::query(
                "INSERT INTO osm_feature (project_id, osm_id, kind, geom, tags, height_m, height_estimated)
                 SELECT $1::uuid, o, k, geom, t::jsonb, h, e
                 FROM unnest($2::text[], $3::text[], $4::text[], $5::text[], $6::float8[], $7::bool[]) AS u(o, k, g, t, h, e),
                 LATERAL (SELECT ST_SetSRID(ST_GeomFromGeoJSON(g), 4326) AS raw) r,
                 -- Multipolygon relations arrive as their member ways; assemble rings (with holes).
                 LATERAL (SELECT CASE WHEN ST_GeometryType(raw) = 'ST_MultiLineString' THEN ST_BuildArea(raw)
                                      ELSE ST_MakeValid(raw) END AS geom) a
                 WHERE geom IS NOT NULL AND NOT ST_IsEmpty(geom)
                 ON CONFLICT (project_id, osm_id) DO NOTHING",
            )
            .bind(project)
            .bind(&ids)
            .bind(&kinds)
            .bind(&geoms)
            .bind(&tags)
            .bind(&heights)
            .bind(&est)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// Edit an OSM feature (height and/or tags merged in). Marks it `edited`, so a re-fetch keeps
    /// it, and makes the height count as user-set rather than estimated.
    pub async fn update_osm_feature(&self, id: i64, height_m: Option<f64>, tags: Option<&serde_json::Value>) -> anyhow::Result<()> {
        if let Some(h) = height_m {
            anyhow::ensure!(h.is_finite() && (0.0..1000.0).contains(&h), "height {h} m must be between 0 and 1000 m");
        }
        let n = sqlx::query(
            "UPDATE osm_feature SET
               height_m = coalesce($2, height_m),
               height_estimated = CASE WHEN $2 IS NULL THEN height_estimated ELSE false END,
               tags = tags || coalesce($3::jsonb, '{}'),
               edited = true
             WHERE id = $1",
        )
        .bind(id)
        .bind(height_m)
        .bind(tags.map(|t| t.to_string()))
        .execute(self.pool())
        .await?
        .rows_affected();
        anyhow::ensure!(n == 1, "no OSM feature {id}");
        Ok(())
    }

    /// Record the area a layer was fetched for.
    pub async fn set_layer_extent(&self, project: &str, layer: &str, b: BBox) -> anyhow::Result<()> {
        sqlx::query(
            "INSERT INTO layer_extent (project_id, layer, extent) VALUES ($1::uuid, $2, ST_MakeEnvelope($3, $4, $5, $6, 4326))
             ON CONFLICT (project_id, layer) DO UPDATE SET extent = EXCLUDED.extent, fetched_at = now()",
        )
        .bind(project)
        .bind(layer)
        .bind(b.west)
        .bind(b.south)
        .bind(b.east)
        .bind(b.north)
        .execute(self.pool())
        .await?;
        Ok(())
    }

    /// Area each layer was last fetched for.
    pub async fn layer_extents(&self, project: &str) -> anyhow::Result<std::collections::BTreeMap<String, BBox>> {
        let rows: Vec<(String, f64, f64, f64, f64)> = sqlx::query_as(
            "SELECT layer, ST_XMin(extent), ST_YMin(extent), ST_XMax(extent), ST_YMax(extent) FROM layer_extent WHERE project_id::text = $1",
        )
        .bind(project)
        .fetch_all(self.pool())
        .await?;
        Ok(rows.into_iter().map(|(l, west, south, east, north)| (l, BBox { west, south, east, north })).collect())
    }

    pub async fn layer_state(&self, project: &str) -> anyhow::Result<serde_json::Value> {
        Ok(sqlx::query_scalar("SELECT layer_state FROM project WHERE id::text = $1").bind(project).fetch_one(self.pool()).await?)
    }

    pub async fn set_layer_state(&self, project: &str, state: &serde_json::Value) -> anyhow::Result<()> {
        sqlx::query("UPDATE project SET layer_state = $2::jsonb WHERE id::text = $1")
            .bind(project)
            .bind(state.to_string())
            .execute(self.pool())
            .await?;
        Ok(())
    }

    pub async fn osm_counts(&self, project: &str) -> anyhow::Result<OsmCounts> {
        let (roads, buildings, power, vegetation, est): (i64, i64, i64, i64, i64) = sqlx::query_as(
            "SELECT count(*) FILTER (WHERE kind = 'road'), count(*) FILTER (WHERE kind = 'building'),
                    count(*) FILTER (WHERE kind = 'power'), count(*) FILTER (WHERE kind = 'vegetation'),
                    count(*) FILTER (WHERE kind = 'building' AND height_estimated)
             FROM osm_feature WHERE project_id::text = $1",
        )
        .bind(project)
        .fetch_one(self.pool())
        .await?;
        Ok(OsmCounts { roads, buildings, power, vegetation, buildings_height_estimated: est })
    }

    /// One Mapbox Vector Tile with layers `roads`, `buildings` and `power`.
    pub async fn vector_tile(&self, project: &str, z: u8, x: u32, y: u32) -> anyhow::Result<Vec<u8>> {
        let tile: Option<Vec<u8>> = sqlx::query_scalar(
            "WITH b AS (SELECT ST_TileEnvelope($2, $3, $4) AS env),
             f AS (
               SELECT id, kind, osm_id, tags, height_m, height_estimated, edited,
                      ST_AsMVTGeom(ST_Transform(
                        -- Single trees and tree rows become ~4 m crowns so they extrude in 3D.
                        CASE WHEN kind = 'vegetation' AND ST_Dimension(geom) < 2
                             THEN ST_Buffer(geom::geography, 4)::geometry ELSE geom END, 3857),
                        b.env, 4096, 64, true) AS g
               FROM osm_feature, b
               WHERE project_id::text = $1 AND geom && ST_Expand(ST_Transform(b.env, 4326), 0.0001)
             ),
             roads AS (SELECT g, id AS fid, osm_id, tags->>'highway' AS class, tags->>'name' AS name, edited, tags::text AS tags
                       FROM f WHERE kind = 'road' AND g IS NOT NULL),
             buildings AS (SELECT g, id AS fid, osm_id, height_m, height_estimated, edited, tags->>'name' AS name, tags::text AS tags
                           FROM f WHERE kind = 'building' AND g IS NOT NULL),
             -- Voltage [kV]: the highest of `voltage` (volts, ';'-separated for multiple circuits).
             power AS (SELECT g, id AS fid, osm_id, tags->>'power' AS class, tags->>'name' AS name, edited,
                              (SELECT max(v::numeric) / 1000 FROM regexp_split_to_table(tags->>'voltage', ';') v
                               WHERE v ~ '^[0-9]+([.][0-9]+)?$') AS kv,
                              tags::text AS tags
                       FROM f WHERE kind = 'power' AND g IS NOT NULL),
             vegetation AS (SELECT g, id AS fid, osm_id, coalesce(tags->>'natural', tags->>'landuse') AS class, height_m,
                                   height_estimated, edited, tags->>'name' AS name, tags::text AS tags
                            FROM f WHERE kind = 'vegetation' AND g IS NOT NULL)
             SELECT coalesce((SELECT ST_AsMVT(roads.*, 'roads', 4096, 'g') FROM roads), ''::bytea)
                 || coalesce((SELECT ST_AsMVT(buildings.*, 'buildings', 4096, 'g') FROM buildings), ''::bytea)
                 || coalesce((SELECT ST_AsMVT(power.*, 'power', 4096, 'g') FROM power), ''::bytea)
                 || coalesce((SELECT ST_AsMVT(vegetation.*, 'vegetation', 4096, 'g') FROM vegetation), ''::bytea)",
        )
        .bind(project)
        .bind(i32::from(z))
        .bind(x as i32)
        .bind(y as i32)
        .fetch_one(self.pool())
        .await?;
        Ok(tile.unwrap_or_default())
    }

    pub async fn set_imagery_scene(&self, project: &str, s: &SceneRef<'_>) -> anyhow::Result<()> {
        sqlx::query(
            "INSERT INTO imagery_scene (project_id, provider, item_id, acquired_at, cloud_cover, bounds, tile_template)
             VALUES ($1::uuid, $2, $3, $4::timestamptz, $5, ST_MakeEnvelope($6, $7, $8, $9, 4326), $10)
             ON CONFLICT (project_id) DO UPDATE SET provider = EXCLUDED.provider, item_id = EXCLUDED.item_id,
               acquired_at = EXCLUDED.acquired_at, cloud_cover = EXCLUDED.cloud_cover, bounds = EXCLUDED.bounds,
               tile_template = EXCLUDED.tile_template, chosen_at = now()",
        )
        .bind(project)
        .bind(s.provider)
        .bind(s.item_id)
        .bind(s.acquired_at)
        .bind(s.cloud_cover)
        .bind(s.bounds.west)
        .bind(s.bounds.south)
        .bind(s.bounds.east)
        .bind(s.bounds.north)
        .bind(s.tile_template)
        .execute(self.pool())
        .await?;
        Ok(())
    }

    pub async fn imagery_scene(&self, project: &str) -> anyhow::Result<Option<ImageryScene>> {
        let row: Option<(String, String, String, Option<f64>, String)> = sqlx::query_as(
            "SELECT provider, item_id, to_char(acquired_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI\"Z\"'),
                    cloud_cover, tile_template
             FROM imagery_scene WHERE project_id::text = $1",
        )
        .bind(project)
        .fetch_optional(self.pool())
        .await?;
        Ok(row.map(|(provider, item_id, acquired_at, cloud_cover, tile_template)| ImageryScene {
            provider,
            item_id,
            acquired_at,
            cloud_cover,
            tile_template,
        }))
    }

    pub async fn get_source_file(&self, url: &str) -> anyhow::Result<Option<Vec<u8>>> {
        Ok(sqlx::query_scalar("SELECT bytes FROM source_file WHERE url = $1").bind(url).fetch_optional(self.pool()).await?)
    }

    pub async fn put_source_file(&self, url: &str, bytes: &[u8]) -> anyhow::Result<()> {
        sqlx::query("INSERT INTO source_file (url, bytes) VALUES ($1, $2) ON CONFLICT (url) DO UPDATE SET bytes = EXCLUDED.bytes, fetched_at = now()")
            .bind(url)
            .bind(bytes)
            .execute(self.pool())
            .await?;
        Ok(())
    }

    pub async fn has_tile(&self, layer: &str, z: u8, x: u32, y: u32) -> anyhow::Result<bool> {
        Ok(sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM tile_cache WHERE layer = $1 AND z = $2 AND x = $3 AND y = $4)")
            .bind(layer)
            .bind(i16::from(z))
            .bind(x as i32)
            .bind(y as i32)
            .fetch_one(self.pool())
            .await?)
    }

    pub async fn log_fetch(&self, project: &str, layer: &str, status: &str, error: Option<&str>) -> anyhow::Result<()> {
        sqlx::query("INSERT INTO fetch_log (project_id, layer, status, error) VALUES ($1::uuid, $2, $3, $4)")
            .bind(project)
            .bind(layer)
            .bind(status)
            .bind(error)
            .execute(self.pool())
            .await?;
        Ok(())
    }
}

/// The fields of a chosen scene, borrowed, so bp-store need not depend on bp-net.
pub struct SceneRef<'a> {
    pub provider: &'a str,
    pub item_id: &'a str,
    pub acquired_at: &'a str,
    pub cloud_cover: f64,
    pub bounds: BBox,
    pub tile_template: &'a str,
}
