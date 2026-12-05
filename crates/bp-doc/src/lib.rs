//! The scenario document (A30, D11): one GeoJSON FeatureCollection (RFC 7946, WGS84, longitude
//! then latitude, no `crs` member) that is both the config a scenario loads from (SCN-009) and
//! the plan the system exports (INT-007, INT-014). Spatial entities are features with stable ids;
//! the non-spatial configuration sits in the versioned `bullet_proof` member; `results` and
//! `provenance` are added on output and ignored on load.
//!
//! This is the first slice: RF nodes with their antennas, areas of interest, protected assets,
//! drone launch sites and the simulation settings. Heights follow INT-012 (Z is ellipsoidal,
//! `height_agl_m` and `height_amsl_m` as properties, EGM2008 named) and RF properties INT-013
//! (unit in every name). Pure: the caller supplies heights and reads or writes the store.

use bp_geo::LonLat;
use bp_sim::SimSettings;
use bp_world::{Function, Node, Pattern, PlatformKind, Radio, Role, Strategy};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

/// Version of this schema. A document with another major version is rejected with a reason (INT-010).
pub const SCHEMA_VERSION: &str = "0.1.0";
/// The vertical datum of `height_amsl_m` (INT-012).
pub const VERTICAL_DATUM: &str = "EGM2008";
/// The indicative-results statement every export carries (LEG-003, INT-008).
pub const STATEMENT: &str = "Indicative results only: simulation, not measurement. Not validated for operational planning.";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum FeatureCollection {
    FeatureCollection,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum FeatureType {
    Feature,
}

/// A scenario document: config, plan and output share this one schema.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Document {
    #[serde(rename = "type")]
    pub kind: FeatureCollection,
    pub features: Vec<Feature>,
    /// Non-spatial configuration. Absent in a placement-only export (INT-014).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bullet_proof: Option<BulletProof>,
    /// Datum, versions, time, fidelity, statement and hash (INT-008).
    pub properties: DocProperties,
    /// Added on output; ignored on load.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub results: Option<Value>,
    /// Added on output; ignored on load.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provenance: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DocProperties {
    /// Datum of every `height_amsl_m` (EGM2008). Z coordinates are ellipsoidal (WGS84).
    pub vertical_datum: String,
    pub schema_version: String,
    /// Software name and version.
    pub software: String,
    /// When the document was written (RFC 3339, UTC).
    pub generated_at: String,
    /// Fidelity mode of any results it carries (SIM-008).
    pub fidelity: String,
    /// LEG-003.
    pub statement: String,
    /// SHA-256 of the canonical document without `results`, `provenance` and this field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scenario_hash: Option<String>,
}

/// The non-spatial configuration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BulletProof {
    pub schema_version: String,
    pub scenario: ScenarioId,
    pub terrain: Terrain,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub simulation: Option<SimSettings>,
    /// Placement optimiser settings, as the app stores them (typed in a later slice).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub optimiser: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ScenarioId {
    pub id: String,
    pub name: String,
}

/// Where the terrain comes from and the site it covers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Terrain {
    /// Terrain source, e.g. "Copernicus GLO-30".
    pub source: String,
    /// Site extent [west, south, east, north], degrees.
    pub bbox: [f64; 4],
    /// The local project holding the terrain, if any (the CLI uses it to find the DEM).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Feature {
    #[serde(rename = "type")]
    pub kind: FeatureType,
    /// Stable id (the store's id when exported).
    pub id: String,
    pub geometry: Geometry,
    pub properties: Properties,
}

/// GeoJSON geometry, positions as [longitude, latitude] or [longitude, latitude, height].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type")]
pub enum Geometry {
    Point { coordinates: Vec<f64> },
    Polygon { coordinates: Vec<Vec<Vec<f64>>> },
    MultiPolygon { coordinates: Vec<Vec<Vec<Vec<f64>>>> },
}

/// What a feature is, and its properties.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Properties {
    RfNode(NodeProps),
    Aoi(AreaProps),
    Asset(AreaProps),
    LaunchSite(SiteProps),
}

impl Properties {
    /// The feature's name.
    pub fn name(&self) -> &str {
        match self {
            Properties::RfNode(n) => &n.name,
            Properties::Aoi(a) | Properties::Asset(a) => &a.name,
            Properties::LaunchSite(s) => &s.name,
        }
    }

    fn rank(&self) -> u8 {
        match self {
            Properties::RfNode(_) => 0,
            Properties::Asset(_) => 1,
            Properties::Aoi(_) => 2,
            Properties::LaunchSite(_) => 3,
        }
    }
}

/// An RF node: a Point whose Z is the antenna's ellipsoidal height (INT-012).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct NodeProps {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archetype: Option<String>,
    pub platform: PlatformKind,
    /// Antenna height above ground: mount plus mast [m].
    pub height_agl_m: f64,
    /// Antenna height above mean sea level (EGM2008) [m].
    pub height_amsl_m: f64,
    /// Structure the node stands on, such as a roof [m]; 0 on the ground.
    pub mount_m: f64,
    /// Mast: antenna height above the mount [m].
    pub mast_m: f64,
    /// Highest mast the platform carries [m] (JAM-014).
    pub max_mast_m: f64,
    pub power_budget_w: f64,
    pub overhead_w: f64,
    pub antennas: Vec<AntennaProps>,
}

/// One antenna (radio) of a node, in RF-planning units (INT-013).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AntennaProps {
    pub name: String,
    pub function: Function,
    pub role: Role,
    pub enabled: bool,
    pub freq_mhz: f64,
    pub bw_mhz: f64,
    pub tx_power_dbm: f64,
    pub tx_power_w: f64,
    pub tx_power_max_w: f64,
    pub gain_dbi: f64,
    /// Transmit power plus antenna gain [dBm].
    pub eirp_dbm: f64,
    /// `omni` or `sector`.
    pub pattern: String,
    /// Horizontal half-power beamwidth [degrees]; 360 for omni.
    pub hbw_deg: f64,
    /// Boresight, degrees clockwise from true north.
    pub azimuth_deg: f64,
    /// Amplifier efficiency (radiated / drawn).
    pub efficiency: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strategy: Option<Strategy>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub required_sinr_db: Option<f64>,
}

/// An area of interest or a protected asset.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AreaProps {
    pub name: String,
    /// The layer it belongs to.
    pub layer: String,
    /// Keep-out buffer around it [m].
    pub buffer_m: f64,
    /// A keep-out zone edited by hand; absent when it is generated from the buffer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keepout: Option<Geometry>,
}

/// A drone launch site.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SiteProps {
    pub name: String,
    pub layer: String,
}

/// Round to `dp` decimal places (stable output: the same layout gives the same text).
fn round(v: f64, dp: i32) -> f64 {
    let k = 10f64.powi(dp);
    (v * k).round() / k
}

impl AntennaProps {
    pub fn from_radio(r: &Radio) -> Self {
        let (pattern, hbw_deg) = match r.pattern {
            Pattern::Omni => ("omni", 360.0),
            Pattern::Sector { beamwidth_deg } => ("sector", beamwidth_deg),
        };
        Self {
            name: r.name.clone(),
            function: r.function,
            role: r.role,
            enabled: r.enabled,
            freq_mhz: r.freq_mhz,
            bw_mhz: r.bandwidth_mhz,
            tx_power_dbm: round(r.power_dbm(), 2),
            tx_power_w: r.power_w,
            tx_power_max_w: r.power_max_w,
            gain_dbi: r.gain_dbi,
            eirp_dbm: round(r.power_dbm() + r.gain_dbi, 2),
            pattern: pattern.into(),
            hbw_deg,
            azimuth_deg: r.azimuth_deg,
            efficiency: r.efficiency,
            strategy: r.strategy,
            required_sinr_db: r.required_sinr_db,
        }
    }

    /// Back to a radio: watts are authoritative; dBm and EIRP are derived on export.
    pub fn to_radio(&self) -> Result<Radio, String> {
        let pattern = match self.pattern.as_str() {
            "omni" => Pattern::Omni,
            "sector" => Pattern::Sector { beamwidth_deg: self.hbw_deg },
            other => return Err(format!("antenna {}: unknown pattern {other} (omni or sector)", self.name)),
        };
        Ok(Radio {
            name: self.name.clone(),
            function: self.function,
            enabled: self.enabled,
            pattern,
            gain_dbi: self.gain_dbi,
            azimuth_deg: self.azimuth_deg,
            freq_mhz: self.freq_mhz,
            bandwidth_mhz: self.bw_mhz,
            power_w: self.tx_power_w,
            power_max_w: self.tx_power_max_w,
            efficiency: self.efficiency,
            role: self.role,
            strategy: self.strategy,
            required_sinr_db: self.required_sinr_db,
        })
    }
}

/// Heights of a node's antenna (INT-012), computed by the caller from terrain and geoid.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Heights {
    /// Above mean sea level (EGM2008) [m].
    pub amsl_m: f64,
    /// Above the WGS84 ellipsoid [m]: the Z coordinate.
    pub ellipsoidal_m: f64,
}

impl NodeProps {
    pub fn from_node(name: &str, archetype: Option<&str>, n: &Node, h: Heights) -> Self {
        Self {
            name: name.into(),
            archetype: archetype.map(str::to_owned),
            platform: n.platform,
            height_agl_m: round(n.antenna_agl_m(), 3),
            height_amsl_m: round(h.amsl_m, 3),
            mount_m: n.mount_m,
            mast_m: n.height_agl_m,
            max_mast_m: n.max_height_m,
            power_budget_w: n.power_budget_w,
            overhead_w: n.overhead_w,
            antennas: n.radios.iter().map(AntennaProps::from_radio).collect(),
        }
    }

    /// The node specification. Mount and mast are authoritative; heights above sea level and the
    /// ellipsoid are recomputed from the terrain where it is loaded.
    pub fn to_node(&self) -> Result<Node, String> {
        Ok(Node {
            platform: self.platform,
            height_agl_m: self.mast_m,
            max_height_m: self.max_mast_m,
            mount_m: self.mount_m,
            power_budget_w: self.power_budget_w,
            overhead_w: self.overhead_w,
            radios: self.antennas.iter().map(AntennaProps::to_radio).collect::<Result<_, _>>()?,
        })
    }
}

impl Geometry {
    pub fn point(at: LonLat, z: Option<f64>) -> Self {
        let mut c = vec![round(at.lon, 7), round(at.lat, 7)];
        c.extend(z.map(|z| round(z, 3)));
        Geometry::Point { coordinates: c }
    }

    /// From a GeoJSON geometry value (Point, Polygon or MultiPolygon).
    pub fn from_value(v: &Value) -> Result<Self, String> {
        let mut g: Geometry = serde_json::from_value(v.clone()).map_err(|e| format!("geometry: {e}"))?;
        g.round();
        Ok(g)
    }

    pub fn to_value(&self) -> Value {
        serde_json::to_value(self).unwrap_or(Value::Null)
    }

    /// The first position of a Point.
    pub fn as_point(&self) -> Option<LonLat> {
        match self {
            Geometry::Point { coordinates: c } if c.len() >= 2 => Some(LonLat { lon: c[0], lat: c[1] }),
            _ => None,
        }
    }

    /// Positions rounded to 1e-7 degrees (about 1 cm), heights to 1 mm.
    fn round(&mut self) {
        fn pos(p: &mut [f64]) {
            for (k, v) in p.iter_mut().enumerate() {
                *v = round(*v, if k < 2 { 7 } else { 3 });
            }
        }
        match self {
            Geometry::Point { coordinates } => pos(coordinates),
            Geometry::Polygon { coordinates } => coordinates.iter_mut().flatten().for_each(|p| pos(p)),
            Geometry::MultiPolygon { coordinates } => coordinates.iter_mut().flatten().flatten().for_each(|p| pos(p)),
        }
    }
}

impl Feature {
    pub fn new(id: impl Into<String>, geometry: Geometry, properties: Properties) -> Self {
        Self { kind: FeatureType::Feature, id: id.into(), geometry, properties }
    }
}

impl DocProperties {
    pub fn new(software: &str, generated_at: &str, fidelity: &str) -> Self {
        Self {
            vertical_datum: VERTICAL_DATUM.into(),
            schema_version: SCHEMA_VERSION.into(),
            software: software.into(),
            generated_at: generated_at.into(),
            fidelity: fidelity.into(),
            statement: STATEMENT.into(),
            scenario_hash: None,
        }
    }
}

/// Sort object keys recursively, so the text does not depend on how maps were built.
fn sorted(v: Value) -> Value {
    match v {
        Value::Object(m) => {
            let mut entries: Vec<(String, Value)> = m.into_iter().map(|(k, v)| (k, sorted(v))).collect();
            entries.sort_by(|a, b| a.0.cmp(&b.0));
            Value::Object(entries.into_iter().collect())
        }
        Value::Array(a) => Value::Array(a.into_iter().map(sorted).collect()),
        other => other,
    }
}

impl Document {
    pub fn new(features: Vec<Feature>, bullet_proof: Option<BulletProof>, properties: DocProperties) -> Self {
        let mut d = Self { kind: FeatureCollection::FeatureCollection, features, bullet_proof, properties, results: None, provenance: None };
        d.features.sort_by(|a, b| (a.properties.rank(), &a.id).cmp(&(b.properties.rank(), &b.id)));
        d.properties.scenario_hash = Some(d.hash());
        d
    }

    /// Canonical text: keys sorted, features ordered by kind then id, floats rounded on build.
    pub fn canonical_json(&self) -> String {
        sorted(serde_json::to_value(self).unwrap_or(Value::Null)).to_string()
    }

    /// SHA-256 over the canonical scenario: without `results`, `provenance`, the generation time
    /// and the hash itself, so the same scenario always hashes the same (SCN-004).
    pub fn hash(&self) -> String {
        let mut d = self.clone();
        d.results = None;
        d.provenance = None;
        d.properties.scenario_hash = None;
        d.properties.generated_at = String::new();
        d.properties.software = String::new();
        let digest = Sha256::digest(d.canonical_json().as_bytes());
        digest.iter().map(|b| format!("{b:02x}")).collect()
    }

    /// The placement of RF equipment alone (INT-014): nodes only, no `bullet_proof`, results or
    /// provenance.
    pub fn placement(&self) -> Self {
        let features = self.features.iter().filter(|f| matches!(f.properties, Properties::RfNode(_))).cloned().collect();
        Self::new(features, None, self.properties.clone())
    }

    /// Pretty JSON with keys sorted (for files people read).
    pub fn to_pretty(&self) -> String {
        serde_json::to_string_pretty(&sorted(serde_json::to_value(self).unwrap_or(Value::Null))).unwrap_or_default()
    }

    /// Read a document, migrating or rejecting other schema versions with the reason (INT-010).
    /// `results` and `provenance` are dropped: a loaded document is a config.
    pub fn parse(text: &str) -> Result<Self, String> {
        let v: Value = serde_json::from_str(text).map_err(|e| format!("not JSON: {e}"))?;
        if v.get("crs").is_some() {
            return Err("the document has a `crs` member; RFC 7946 GeoJSON is always WGS84 (longitude, latitude) and has none".into());
        }
        let version = v["bullet_proof"]["schema_version"].as_str().or(v["properties"]["schema_version"].as_str()).unwrap_or("");
        let major = |s: &str| s.split('.').next().unwrap_or("").to_owned();
        if !version.is_empty() && major(version) != major(SCHEMA_VERSION) {
            return Err(format!("schema version {version} cannot be read by this version ({SCHEMA_VERSION}); no migration from it exists"));
        }
        let mut d: Document = serde_json::from_value(v).map_err(|e| format!("not a Bullet Proof scenario document: {e}"))?;
        d.results = None;
        d.provenance = None;
        for f in &mut d.features {
            f.geometry.round();
        }
        Ok(d)
    }

    /// Every problem, stated (INT-010, JAM-004): node limits, geometry kinds, duplicate ids, settings.
    pub fn problems(&self, max_trials: usize) -> Vec<String> {
        let mut p = Vec::new();
        let mut ids = std::collections::BTreeSet::new();
        for f in &self.features {
            if !ids.insert(&f.id) {
                p.push(format!("feature id {} is used twice", f.id));
            }
            let point = matches!(f.geometry, Geometry::Point { .. });
            match &f.properties {
                Properties::RfNode(n) => {
                    if !point {
                        p.push(format!("node {}: must be a Point", n.name));
                    }
                    match n.to_node() {
                        Ok(node) => p.extend(node.problems().into_iter().map(|m| format!("node {}: {m}", n.name))),
                        Err(e) => p.push(format!("node {}: {e}", n.name)),
                    }
                }
                Properties::Aoi(a) | Properties::Asset(a) => {
                    if !(0.0..=10_000.0).contains(&a.buffer_m) {
                        p.push(format!("{}: buffer {} m must be 0 to 10 000 m", a.name, a.buffer_m));
                    }
                }
                Properties::LaunchSite(s) => {
                    if !point && !matches!(f.geometry, Geometry::Polygon { .. }) {
                        p.push(format!("launch site {}: must be a Point or a Polygon", s.name));
                    }
                }
            }
            if let Geometry::Point { coordinates: c } = &f.geometry
                && (c.len() < 2 || !(-180.0..=180.0).contains(&c[0]) || !(-90.0..=90.0).contains(&c[1]))
            {
                p.push(format!("feature {}: position must be [longitude, latitude(, height)] in degrees", f.id));
            }
        }
        if let Some(sim) = self.bullet_proof.as_ref().and_then(|b| b.simulation.as_ref()) {
            p.extend(sim.problems(max_trials));
        }
        p
    }
}

/// The JSON Schema of the document (INT-010), published in `docs/schema/`.
pub fn schema() -> Value {
    serde_json::to_value(schemars::schema_for!(Document)).unwrap_or(Value::Null)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc() -> Document {
        let mut node = bp_world::archetype("relay-uhf").unwrap();
        node.mount_m = 9.0;
        let at = LonLat { lon: 0.0643, lat: 50.8589 };
        let h = Heights { amsl_m: 40.0 + node.antenna_agl_m(), ellipsoidal_m: 40.0 + node.antenna_agl_m() + 45.27 };
        let features = vec![
            Feature::new("n1", Geometry::point(at, Some(h.ellipsoidal_m)), Properties::RfNode(NodeProps::from_node("Node 1", Some("relay-uhf"), &node, h))),
            Feature::new("s1", Geometry::point(LonLat { lon: 0.07, lat: 50.87 }, None), Properties::LaunchSite(SiteProps { name: "Launch 1".into(), layer: "Launch 1".into() })),
            Feature::new(
                "a1",
                Geometry::Polygon { coordinates: vec![vec![vec![0.06, 50.85], vec![0.061, 50.85], vec![0.061, 50.851], vec![0.06, 50.85]]] },
                Properties::Aoi(AreaProps { name: "AoI 1".into(), layer: "AoI 1".into(), buffer_m: 100.0, keepout: None }),
            ),
        ];
        let bp = BulletProof {
            schema_version: SCHEMA_VERSION.into(),
            scenario: ScenarioId { id: "p1".into(), name: "Test".into() },
            terrain: Terrain { source: "Copernicus GLO-30".into(), bbox: [0.0, 50.8, 0.1, 50.9], project_id: Some("p1".into()) },
            simulation: Some(SimSettings { scenario: bp_sim::Scenario::default(), trials: 10, seed: 1, record_trials: 1 }),
            optimiser: None,
        };
        Document::new(features, Some(bp), DocProperties::new("bullet-proof 0.1.0", "2026-12-04T00:00:00Z", "planning"))
    }

    /// SCN-010: write, read and write again gives the same canonical text; results and
    /// provenance are dropped on load; nodes come back with the same specification.
    #[test]
    fn round_trip_is_identical() {
        let mut d = doc();
        let text = d.canonical_json();
        d.results = Some(serde_json::json!({"p_protect": 0.5}));
        let back = Document::parse(&d.to_pretty()).unwrap();
        assert_eq!(back.canonical_json(), text);
        assert!(back.problems(2000).is_empty(), "{:?}", back.problems(2000));
        let Properties::RfNode(n) = &back.features[0].properties else { panic!("nodes come first") };
        let mut want = bp_world::archetype("relay-uhf").unwrap();
        want.mount_m = 9.0;
        assert_eq!(n.to_node().unwrap(), want);
    }

    /// INT-012 and INT-013: Z is the ellipsoidal height, AGL is mount plus mast, RF names carry units.
    #[test]
    fn heights_and_units() {
        let d = doc();
        let v: Value = serde_json::from_str(&d.canonical_json()).unwrap();
        let node = &v["features"][0];
        assert_eq!(node["properties"]["kind"], "rf_node");
        let z = node["geometry"]["coordinates"][2].as_f64().unwrap();
        let (agl, amsl) = (node["properties"]["height_agl_m"].as_f64().unwrap(), node["properties"]["height_amsl_m"].as_f64().unwrap());
        assert_eq!(agl, 19.0); // 9 m roof + 10 m mast
        assert!((z - (amsl + 45.27)).abs() < 1e-9);
        assert_eq!(v["properties"]["vertical_datum"], "EGM2008");
        let a = &node["properties"]["antennas"][0];
        for k in ["freq_mhz", "bw_mhz", "tx_power_dbm", "tx_power_w", "eirp_dbm", "gain_dbi", "azimuth_deg", "hbw_deg"] {
            assert!(a.get(k).is_some(), "antenna property {k} missing");
        }
        assert!(v.get("crs").is_none());
    }

    /// INT-014: the placement export carries nodes only, and no configuration.
    #[test]
    fn placement_is_nodes_only() {
        let p = doc().placement();
        assert!(p.bullet_proof.is_none());
        assert!(p.features.iter().all(|f| matches!(f.properties, Properties::RfNode(_))));
        assert_eq!(p.features.len(), 1);
    }

    /// The hash ignores time, software, results and provenance, and changes with the scenario.
    #[test]
    fn hash_is_stable() {
        let a = doc();
        let mut b = doc();
        b.properties.generated_at = "2030-01-01T00:00:00Z".into();
        b.results = Some(Value::Bool(true));
        assert_eq!(a.hash(), b.hash());
        let mut c = doc();
        c.features.pop();
        assert_ne!(a.hash(), c.hash());
    }

    /// INT-010: another major version, a `crs` member, or bad limits are refused with a reason.
    #[test]
    fn refusals_are_stated() {
        let mut v: Value = serde_json::from_str(&doc().canonical_json()).unwrap();
        v["bullet_proof"]["schema_version"] = "9.0.0".into();
        assert!(Document::parse(&v.to_string()).unwrap_err().contains("9.0.0"));
        let mut v: Value = serde_json::from_str(&doc().canonical_json()).unwrap();
        v["crs"] = serde_json::json!({});
        assert!(Document::parse(&v.to_string()).unwrap_err().contains("crs"));
        let mut d = doc();
        if let Properties::RfNode(n) = &mut d.features[0].properties {
            n.mast_m = 100.0;
        }
        assert!(d.problems(2000).iter().any(|m| m.contains("platform maximum")));
    }

    /// The published schema matches the code (regenerate with BP_WRITE_SCHEMA=1).
    #[test]
    fn schema_is_published() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../docs/schema/scenario-{SCHEMA_VERSION}.schema.json"));
        let text = serde_json::to_string_pretty(&sorted(schema())).unwrap() + "\n";
        if std::env::var_os("BP_WRITE_SCHEMA").is_some() {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, &text).unwrap();
        }
        let published = std::fs::read_to_string(&path).unwrap_or_default();
        assert_eq!(published, text, "docs/schema is out of date: run BP_WRITE_SCHEMA=1 cargo test -p bp-doc");
    }
}
