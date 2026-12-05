//! Online data sources (ADR-0003). URLs and request shapes live here and nowhere else.

use crate::{Net, NetError};
use bp_geo::BBox;
use serde::Serialize;
use serde_json::json;

// ---------------------------------------------------------------- basemap

/// OSM raster tiles. Override with `BP_BASEMAP_URL` (`{z}`, `{x}`, `{y}` placeholders).
/// The OSM tile policy forbids bulk prefetch: fetch on demand only.
pub fn basemap_url(z: u8, x: u32, y: u32) -> String {
    let tpl = std::env::var("BP_BASEMAP_URL").unwrap_or_else(|_| "https://tile.openstreetmap.org/{z}/{x}/{y}.png".into());
    fill(&tpl, z, x, y)
}

pub fn fill(tpl: &str, z: u8, x: u32, y: u32) -> String {
    tpl.replace("{z}", &z.to_string()).replace("{x}", &x.to_string()).replace("{y}", &y.to_string())
}

// ---------------------------------------------------------------- Copernicus GLO-30

/// One 1x1 degree GLO-30 tile: its name and download URL.
#[derive(Debug, Clone)]
pub struct DemTile {
    pub name: String,
    pub url: String,
}

/// GLO-30 tiles (AWS open data, Cloud-Optimised GeoTIFF, ~30 MB each) covering `b`.
pub fn glo30_tiles(b: BBox) -> Vec<DemTile> {
    let lat0 = b.south.floor() as i32;
    let lat1 = (b.north - 1e-9).floor() as i32;
    let lon0 = b.west.floor() as i32;
    let lon1 = (b.east - 1e-9).floor() as i32;
    let mut out = Vec::new();
    for lat in lat0..=lat1 {
        for lon in lon0..=lon1 {
            let ns = if lat >= 0 { format!("N{:02}", lat) } else { format!("S{:02}", -lat) };
            let ew = if lon >= 0 { format!("E{:03}", lon) } else { format!("W{:03}", -lon) };
            let name = format!("Copernicus_DSM_COG_10_{ns}_00_{ew}_00_DEM");
            let url = format!("https://copernicus-dem-30m.s3.amazonaws.com/{name}/{name}.tif");
            out.push(DemTile { name, url });
        }
    }
    out
}

/// The EGM2008 geoid grid, 2.5' (NGA, public domain), as the GeoTIFF the PROJ project publishes
/// (about 80 MB, fetched once and cached). `BP_GEOID_URL` overrides it (ADR-0015).
pub fn egm2008_url() -> String {
    std::env::var("BP_GEOID_URL").unwrap_or_else(|_| "https://cdn.proj.org/us_nga_egm08_25.tif".into())
}

// ---------------------------------------------------------------- OSM vectors (Overpass)

/// Public Overpass instances, tried in order. The main instance is often overloaded (502/504/429).
pub const OVERPASS_URLS: [&str; 3] = [
    "https://overpass-api.de/api/interpreter",
    "https://overpass.kumi.systems/api/interpreter",
    "https://overpass.private.coffee/api/interpreter",
];

/// Roads, buildings, power infrastructure and vegetation in `b`, with inline geometry.
/// Multipolygon relations (buildings, woods) come with member geometry for assembly.
pub fn overpass_query(b: BBox) -> String {
    let bb = format!("{:.6},{:.6},{:.6},{:.6}", b.south, b.west, b.north, b.east);
    format!(
        "[out:json][timeout:180][maxsize:536870912];(\
         way[\"highway\"]({bb});\
         way[\"building\"]({bb});\
         relation[\"building\"][\"type\"=\"multipolygon\"]({bb});\
         way[\"power\"~\"^(line|minor_line|cable|plant|substation|generator)$\"]({bb});\
         node[\"power\"~\"^(plant|substation|generator|transformer|tower|pole|portal)$\"]({bb});\
         way[\"natural\"~\"^(wood|scrub|tree_row)$\"]({bb});\
         way[\"landuse\"=\"forest\"]({bb});\
         relation[\"type\"=\"multipolygon\"][\"natural\"~\"^(wood|scrub)$\"]({bb});\
         relation[\"type\"=\"multipolygon\"][\"landuse\"=\"forest\"]({bb});\
         node[\"natural\"=\"tree\"]({bb});\
         );out geom;"
    )
}

/// Query Overpass: up to three rounds over the instances (or `BP_OVERPASS_URL`), main instance
/// first, with backoff. Each request may take up to 200 s (the query asks the server for 180 s).
/// Measured 1 Dec 2026 on a 7 x 8 km site: main 45 s / 4.7 MB, one mirror timed out, one 504.
pub async fn fetch_overpass(net: &Net, b: BBox) -> Result<String, NetError> {
    let urls: Vec<String> = match std::env::var("BP_OVERPASS_URL") {
        Ok(u) => vec![u],
        Err(_) => OVERPASS_URLS.iter().map(|s| s.to_string()).collect(),
    };
    let query = overpass_query(b);
    let timeout = std::time::Duration::from_secs(200);
    let mut last = None;
    for round in 0..3u64 {
        for url in &urls {
            match net.post_form_text_timeout(url, &[("data", &query)], timeout).await {
                Ok(text) => return Ok(text),
                Err(NetError::Offline) => return Err(NetError::Offline),
                Err(e) => last = Some(e),
            }
        }
        tokio::time::sleep(std::time::Duration::from_secs(5 * (round + 1))).await;
    }
    Err(last.expect("at least one Overpass URL"))
}

// ---------------------------------------------------------------- Sentinel-2 (Planetary Computer)

const PC_STAC: &str = "https://planetarycomputer.microsoft.com/api/stac/v1/search";
const PC_TILEJSON: &str = "https://planetarycomputer.microsoft.com/api/data/v1/item/tilejson.json";

#[derive(Debug, Clone, Serialize)]
pub struct Scene {
    pub provider: String,
    pub item_id: String,
    pub acquired_at: String,
    pub cloud_cover: f64,
    pub bounds: BBox,
    /// XYZ template with `{z}`, `{x}`, `{y}`.
    pub tile_template: String,
}

/// Most recent low-cloud Sentinel-2 L2A scene over `b` within the last `days` days.
/// Prefers a scene whose footprint covers the whole site; otherwise the most recent.
pub async fn find_sentinel2(net: &Net, b: BBox, days: u32, max_cloud: f64) -> Result<Option<Scene>, NetError> {
    let body = json!({
        "collections": ["sentinel-2-l2a"],
        "bbox": [b.west, b.south, b.east, b.north],
        "datetime": format!("{}/..", days_ago_rfc3339(days)),
        "query": { "eo:cloud_cover": { "lt": max_cloud } },
        "sortby": [{ "field": "properties.datetime", "direction": "desc" }],
        "limit": 50,
        "fields": { "include": ["id", "bbox", "properties.datetime", "properties.eo:cloud_cover"],
                    "exclude": ["assets", "links", "geometry"] }
    });
    let resp = net.post_json(PC_STAC, &body).await?;
    let bad = |m: &str| NetError::Format(PC_STAC.into(), m.into());
    let feats = resp["features"].as_array().ok_or_else(|| bad("no features array"))?;

    let parsed: Vec<(String, String, f64, BBox)> = feats
        .iter()
        .filter_map(|f| {
            let bb = f["bbox"].as_array()?;
            let bbox = BBox { west: bb[0].as_f64()?, south: bb[1].as_f64()?, east: bb[2].as_f64()?, north: bb[3].as_f64()? };
            Some((
                f["id"].as_str()?.to_owned(),
                f["properties"]["datetime"].as_str()?.to_owned(),
                f["properties"]["eo:cloud_cover"].as_f64().unwrap_or(f64::NAN),
                bbox,
            ))
        })
        .collect();
    let covers = |s: &BBox| s.west <= b.west && s.south <= b.south && s.east >= b.east && s.north >= b.north;
    let Some((item_id, acquired_at, cloud_cover, bounds)) =
        parsed.iter().find(|p| covers(&p.3)).or_else(|| parsed.first()).cloned()
    else {
        return Ok(None);
    };

    let tj_url = format!(
        "{PC_TILEJSON}?collection=sentinel-2-l2a&item={item_id}&assets=visual&asset_bidx=visual%7C1%2C2%2C3&nodata=0&format=png"
    );
    let tj = net.get_json(&tj_url).await?;
    let tile_template = tj["tiles"][0].as_str().ok_or_else(|| NetError::Format(tj_url.clone(), "no tiles".into()))?.to_owned();
    Ok(Some(Scene { provider: "planetary-computer/sentinel-2-l2a".into(), item_id, acquired_at, cloud_cover, bounds, tile_template }))
}

/// RFC 3339 UTC timestamp `days` days ago, from the system clock (civil-from-days, no deps).
fn days_ago_rfc3339(days: u32) -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let d = (secs / 86_400) as i64 - i64::from(days);
    // Howard Hinnant's days -> civil algorithm.
    let z = d + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}T00:00:00Z")
}
