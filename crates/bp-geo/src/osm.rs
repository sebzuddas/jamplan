//! Overpass API JSON (`out geom`) to typed features. Pure parsing; the download lives in bp-net.
//!
//! Building and vegetation heights feed the RF clutter model, so every height says whether it was
//! surveyed (`height` tag) or estimated (`building:levels` x 3 m for buildings, a per-class default
//! otherwise).
//!
//! Relations (multipolygon buildings and woods) are emitted as a MultiLineString of their member
//! ways; the store assembles them into polygons (`ST_BuildArea`), which handles holes and rings
//! split across several ways.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

/// Storey height used to estimate building height from `building:levels`.
pub const STOREY_M: f64 = 3.0;
/// Height assumed for a building with neither `height` nor `building:levels`.
pub const DEFAULT_BUILDING_M: f64 = 9.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum OsmKind {
    Road,
    Building,
    Power,
    Vegetation,
}

impl OsmKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Road => "road",
            Self::Building => "building",
            Self::Power => "power",
            Self::Vegetation => "vegetation",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct OsmFeature {
    /// `way/123` or `node/456`.
    pub osm_id: String,
    pub kind: OsmKind,
    /// GeoJSON geometry in WGS84.
    pub geometry: Value,
    pub tags: Map<String, Value>,
    pub height_m: Option<f64>,
    pub height_estimated: bool,
}

#[derive(Deserialize)]
struct Response {
    elements: Vec<Element>,
}

#[derive(Deserialize)]
struct Element {
    #[serde(rename = "type")]
    kind: String,
    id: i64,
    lat: Option<f64>,
    lon: Option<f64>,
    #[serde(default)]
    geometry: Vec<Option<Point>>,
    #[serde(default)]
    tags: Map<String, Value>,
    #[serde(default)]
    members: Vec<Member>,
}

#[derive(Deserialize)]
struct Member {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    role: String,
    #[serde(default)]
    geometry: Vec<Option<Point>>,
}

#[derive(Deserialize)]
struct Point {
    lat: f64,
    lon: f64,
}

/// Parse an Overpass `[out:json] ... out geom;` response. Elements that are not roads,
/// buildings or power infrastructure, or have unusable geometry, are skipped.
pub fn parse_overpass(json: &str) -> Result<Vec<OsmFeature>, serde_json::Error> {
    let resp: Response = serde_json::from_str(json)?;
    Ok(resp.elements.into_iter().filter_map(to_feature).collect())
}

fn tag<'a>(tags: &'a Map<String, Value>, k: &str) -> Option<&'a str> {
    tags.get(k).and_then(Value::as_str)
}

/// Vegetation class from tags: `wood`, `forest`, `scrub`, `tree_row` or `tree`.
fn vegetation_class(tags: &Map<String, Value>) -> Option<&'static str> {
    match (tag(tags, "natural"), tag(tags, "landuse")) {
        (Some("wood"), _) => Some("wood"),
        (_, Some("forest")) => Some("forest"),
        (Some("scrub"), _) => Some("scrub"),
        (Some("tree_row"), _) => Some("tree_row"),
        (Some("tree"), _) => Some("tree"),
        _ => None,
    }
}

/// Default canopy height [m] per vegetation class (rough, mine; replaced by a canopy-height
/// dataset in S3).
pub fn default_vegetation_m(class: &str) -> f64 {
    match class {
        "wood" | "forest" => 15.0,
        "tree_row" | "tree" => 10.0,
        "scrub" => 3.0,
        _ => 5.0,
    }
}

fn to_feature(e: Element) -> Option<OsmFeature> {
    let power = tag(&e.tags, "power");
    let veg = vegetation_class(&e.tags);
    let kind = if power.is_some() {
        OsmKind::Power
    } else if tag(&e.tags, "building").is_some_and(|b| b != "no") {
        OsmKind::Building
    } else if veg.is_some() {
        OsmKind::Vegetation
    } else if tag(&e.tags, "highway").is_some() {
        OsmKind::Road
    } else {
        return None;
    };
    // Lines and points of vegetation (tree rows, single trees) are kept as is; areas must close.
    let veg_area = matches!(veg, Some("wood" | "forest" | "scrub"));

    let geometry = match e.kind.as_str() {
        "node" => json!({ "type": "Point", "coordinates": [e.lon?, e.lat?] }),
        "way" => {
            // Overpass emits null for nodes outside the query bbox in some modes; drop them.
            let coords: Vec<[f64; 2]> = e.geometry.iter().flatten().map(|p| [p.lon, p.lat]).collect();
            let closed = coords.len() >= 4 && coords.first() == coords.last();
            let area = match kind {
                OsmKind::Building => true,
                OsmKind::Power => matches!(power, Some("plant" | "substation" | "generator")),
                OsmKind::Vegetation => veg_area,
                OsmKind::Road => false,
            };
            if area && closed {
                json!({ "type": "Polygon", "coordinates": [coords] })
            } else if area || coords.len() < 2 {
                return None; // an unclosed building outline is unusable
            } else {
                json!({ "type": "LineString", "coordinates": coords })
            }
        }
        "relation" => {
            if !matches!(kind, OsmKind::Building | OsmKind::Vegetation) || tag(&e.tags, "type") != Some("multipolygon") {
                return None;
            }
            let lines: Vec<Vec<[f64; 2]>> = e
                .members
                .iter()
                .filter(|m| m.kind == "way" && matches!(m.role.as_str(), "outer" | "inner" | ""))
                .map(|m| m.geometry.iter().flatten().map(|p| [p.lon, p.lat]).collect::<Vec<_>>())
                .filter(|l| l.len() >= 2)
                .collect();
            if lines.is_empty() {
                return None;
            }
            json!({ "type": "MultiLineString", "coordinates": lines })
        }
        _ => return None,
    };

    let (height_m, height_estimated) = match kind {
        OsmKind::Building => building_height(&e.tags),
        OsmKind::Vegetation => match tag(&e.tags, "height").and_then(parse_length_m) {
            Some(h) => (Some(h), false),
            None => (Some(default_vegetation_m(veg.unwrap_or(""))), true),
        },
        _ => (None, false),
    };

    Some(OsmFeature { osm_id: format!("{}/{}", e.kind, e.id), kind, geometry, tags: e.tags, height_m, height_estimated })
}

/// Height from `height`, else `building:levels` x storey height, else the default.
fn building_height(tags: &Map<String, Value>) -> (Option<f64>, bool) {
    if let Some(h) = tag(tags, "height").and_then(parse_length_m) {
        return (Some(h), false);
    }
    if let Some(l) = tag(tags, "building:levels").and_then(|s| s.trim().parse::<f64>().ok())
        && l > 0.0 {
            return (Some(l * STOREY_M), true);
        }
    (Some(DEFAULT_BUILDING_M), true)
}

/// Parse an OSM length such as `12`, `12.5 m`, `40'` or `40 ft` into metres.
fn parse_length_m(s: &str) -> Option<f64> {
    let s = s.trim();
    let end = s.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(s.len());
    let v: f64 = s[..end].parse().ok()?;
    let unit = s[end..].trim();
    let m = match unit {
        "" | "m" => v,
        "ft" | "'" => v * 0.3048,
        _ => return None,
    };
    (m > 0.0 && m < 1000.0).then_some(m)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_kinds_geometry_and_heights() {
        let json = r#"{"elements":[
          {"type":"way","id":1,"tags":{"building":"yes","height":"12.5 m"},
           "geometry":[{"lat":0,"lon":0},{"lat":0,"lon":1},{"lat":1,"lon":1},{"lat":0,"lon":0}]},
          {"type":"way","id":2,"tags":{"building":"house","building:levels":"2"},
           "geometry":[{"lat":0,"lon":0},{"lat":0,"lon":1},{"lat":1,"lon":1},{"lat":0,"lon":0}]},
          {"type":"way","id":3,"tags":{"building":"yes"},"geometry":[{"lat":0,"lon":0},{"lat":0,"lon":1}]},
          {"type":"way","id":4,"tags":{"highway":"primary"},"geometry":[{"lat":0,"lon":0},{"lat":1,"lon":1}]},
          {"type":"node","id":5,"lat":51.5,"lon":-0.1,"tags":{"power":"generator"}},
          {"type":"way","id":6,"tags":{"amenity":"bench"},"geometry":[{"lat":0,"lon":0},{"lat":1,"lon":1}]},
          {"type":"node","id":7,"lat":1,"lon":2,"tags":{"natural":"tree","height":"22"}},
          {"type":"relation","id":8,"tags":{"type":"multipolygon","landuse":"forest"},"members":[
            {"type":"way","role":"outer","geometry":[{"lat":0,"lon":0},{"lat":0,"lon":1},{"lat":1,"lon":1}]},
            {"type":"way","role":"outer","geometry":[{"lat":1,"lon":1},{"lat":0,"lon":0}]}]}
        ]}"#;
        let f = parse_overpass(json).unwrap();
        let ids: Vec<_> = f.iter().map(|x| x.osm_id.as_str()).collect();
        assert_eq!(ids, ["way/1", "way/2", "way/4", "node/5", "node/7", "relation/8"]); // open building, bench dropped

        assert_eq!((f[0].kind, f[0].height_m, f[0].height_estimated), (OsmKind::Building, Some(12.5), false));
        assert_eq!(f[0].geometry["type"], "Polygon");
        assert_eq!((f[1].height_m, f[1].height_estimated), (Some(6.0), true));
        assert_eq!((f[2].kind, f[2].geometry["type"].as_str()), (OsmKind::Road, Some("LineString")));
        assert_eq!(f[3].geometry["coordinates"], json!([-0.1, 51.5])); // lon first (RFC 7946)
        assert_eq!((f[4].kind, f[4].height_m, f[4].height_estimated), (OsmKind::Vegetation, Some(22.0), false));
        assert_eq!((f[5].geometry["type"].as_str(), f[5].height_m, f[5].height_estimated), (Some("MultiLineString"), Some(15.0), true));
        assert_eq!(parse_length_m("40'").map(|m| (m * 100.0).round()), Some(1219.0));
    }
}
