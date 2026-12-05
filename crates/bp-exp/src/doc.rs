//! Scenario export and import between the store and a scenario document (SCN-009, SCN-010,
//! INT-007 to INT-014).
//!
//! Heights: the ground under a node comes from the GLO-30 DEM, which is relative to EGM2008, so
//! `height_amsl_m` = ground + mount + mast, and the Z coordinate = `height_amsl_m` + N, with N the
//! EGM2008 undulation from the project's geoid raster (ADR-0015). On import Z is ignored; mount
//! and mast are authoritative.

use crate::err;
use bp_doc::{
    AreaProps, BulletProof, DocProperties, Document, Feature, Geometry, Heights, NodeProps, Properties, SCHEMA_VERSION, ScenarioId, SiteProps, Terrain,
};
use bp_geo::LonLat;
use bp_sim::SimSettings;
use bp_store::Store;
use bp_terrain::Dem;
use bp_world::Node;
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};

/// Fidelity recorded in documents this slice writes (SIM-008).
pub const FIDELITY: &str = "planning";

/// A node to export, from the store or from an optimised layout.
pub struct NodeIn {
    pub id: String,
    pub name: String,
    pub archetype: Option<String>,
    pub at: LonLat,
    pub spec: Node,
}

/// Every stored RF node of a project.
pub async fn stored_nodes(store: &Store, project: &str) -> Result<Vec<NodeIn>, String> {
    store
        .list_nodes(project)
        .await
        .map_err(err)?
        .into_iter()
        .map(|n| {
            let spec: Node = serde_json::from_value(n.spec).map_err(|e| format!("{}: {e}", n.name))?;
            Ok(NodeIn { id: n.id, name: n.name, archetype: n.archetype, at: n.position, spec })
        })
        .collect()
}

/// Heights of a node's antenna above mean sea level and above the ellipsoid (INT-012).
pub async fn heights(store: &Store, dem: &Dem, project: &str, at: LonLat, antenna_agl_m: f64) -> Result<Heights, String> {
    let ground = dem.sample_extended(at).ok_or("outside the loaded terrain")?;
    let n = store
        .geoid_undulation(project, at)
        .await
        .map_err(err)?
        .ok_or("the geoid (EGM2008) is not loaded for this project: reload the terrain (Layers ▸ Terrain) and export again")?;
    let amsl_m = f64::from(ground) + antenna_agl_m;
    Ok(Heights { amsl_m, ellipsoidal_m: amsl_m + n })
}

/// Node features: Points with the antenna's ellipsoidal height as Z.
pub async fn node_features(store: &Store, dem: &Dem, project: &str, nodes: &[NodeIn]) -> Result<Vec<Feature>, String> {
    let mut out = Vec::with_capacity(nodes.len());
    for n in nodes {
        // Heights at the position as written (1e-7°), so a re-import computes the same heights.
        let at = Geometry::point(n.at, None).as_point().unwrap_or(n.at);
        let h = heights(store, dem, project, at, n.spec.antenna_agl_m()).await.map_err(|e| format!("node {}: {e}", n.name))?;
        let props = NodeProps::from_node(&n.name, n.archetype.as_deref(), &n.spec, h);
        out.push(Feature::new(n.id.clone(), Geometry::point(at, Some(h.ellipsoidal_m)), Properties::RfNode(props)));
    }
    Ok(out)
}

/// Areas of interest, protected assets (with hand-edited keep-out zones) and launch sites.
pub async fn mission_features(store: &Store, project: &str) -> Result<Vec<Feature>, String> {
    let edited: HashMap<String, Value> =
        store.keepout_zones(project).await.map_err(err)?.into_iter().filter(|k| k.edited).map(|k| (k.feature_id, k.geometry)).collect();
    let mut out = Vec::new();
    for f in store.mission_features(project).await.map_err(err)? {
        let geometry = Geometry::from_value(&f.geometry).map_err(|e| format!("{}: {e}", f.name))?;
        let area = || -> Result<AreaProps, String> {
            Ok(AreaProps {
                name: f.name.clone(),
                layer: f.layer.clone(),
                buffer_m: f.buffer_m,
                keepout: edited.get(&f.feature_id).map(Geometry::from_value).transpose()?,
            })
        };
        let props = match f.kind.as_str() {
            "aoi" => Properties::Aoi(area()?),
            "asset" => Properties::Asset(area()?),
            "launch" => Properties::LaunchSite(SiteProps { name: f.name.clone(), layer: f.layer.clone() }),
            _ => continue,
        };
        out.push(Feature::new(f.feature_id.clone(), geometry, props));
    }
    Ok(out)
}

/// Wrap features in a document of a project: its extent and terrain source, and the settings.
pub async fn wrap(store: &Store, project: &str, features: Vec<Feature>, simulation: Option<SimSettings>, optimiser: Option<Value>) -> Result<Document, String> {
    let p = store.get_project(project).await.map_err(err)?.ok_or_else(|| format!("no project {project}"))?;
    let b = p.bbox;
    let bullet_proof = BulletProof {
        schema_version: SCHEMA_VERSION.into(),
        scenario: ScenarioId { id: p.id.clone(), name: p.name.clone() },
        terrain: Terrain { source: "Copernicus GLO-30".into(), bbox: [b.west, b.south, b.east, b.north], project_id: Some(p.id) },
        simulation,
        optimiser,
    };
    let now = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    Ok(Document::new(features, Some(bullet_proof), DocProperties::new(&crate::software(), &now, FIDELITY)))
}

/// A project as a scenario document: nodes, mission layers, launch sites and the given settings.
/// `placement_only` keeps the nodes alone, without `bullet_proof` (INT-014).
pub async fn project_doc(
    store: &Store,
    dem: &Dem,
    project: &str,
    simulation: Option<SimSettings>,
    optimiser: Option<Value>,
    placement_only: bool,
) -> Result<Document, String> {
    let mut features = node_features(store, dem, project, &stored_nodes(store, project).await?).await?;
    if !placement_only {
        features.extend(mission_features(store, project).await?);
    }
    let doc = wrap(store, project, features, simulation, optimiser).await?;
    Ok(if placement_only { doc.placement() } else { doc })
}

/// What an import created.
#[derive(Debug, Clone, Serialize)]
pub struct Imported {
    pub nodes: usize,
    pub areas: usize,
    pub launch_sites: usize,
    /// Layers created (mission layers and launch-site layers).
    pub layers: usize,
    /// The document's simulation settings, for the Simulate panel.
    pub simulation: Option<SimSettings>,
    pub optimiser: Option<Value>,
    /// Things worth knowing that did not stop the import.
    pub notes: Vec<String>,
}

/// Whether every vertex of a feature lies inside the project's site.
async fn inside(store: &Store, project: &str, g: &Geometry) -> Result<bool, String> {
    let points: Vec<LonLat> = match g {
        Geometry::Point { coordinates: c } => vec![LonLat { lon: c[0], lat: c[1] }],
        Geometry::Polygon { coordinates } => coordinates.iter().take(1).flatten().map(|p| LonLat { lon: p[0], lat: p[1] }).collect(),
        Geometry::MultiPolygon { coordinates } => coordinates.iter().filter_map(|p| p.first()).flatten().map(|p| LonLat { lon: p[0], lat: p[1] }).collect(),
    };
    for p in points {
        if !store.inside_site(project, p).await.map_err(err)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Import a scenario document into a project. Everything is checked first (every problem stated,
/// every feature inside the site), so either the whole document is imported or nothing is. With
/// `replace`, the project's RF nodes and mission and launch-site layers are deleted first.
/// Features keep their names; layers are grouped by the `layer` property.
pub async fn import_doc(store: &Store, project: &str, doc: &Document, replace: bool, max_trials: usize) -> Result<Imported, String> {
    let problems = doc.problems(max_trials);
    if !problems.is_empty() {
        return Err(problems.join("\n"));
    }
    let mut outside = Vec::new();
    for f in &doc.features {
        if !inside(store, project, &f.geometry).await? {
            outside.push(f.properties.name().to_owned());
        }
    }
    if !outside.is_empty() {
        return Err(format!("outside this project's site: {}", outside.join(", ")));
    }
    let mut notes = Vec::new();
    if let Some(bp) = &doc.bullet_proof
        && bp.terrain.project_id.as_deref().is_some_and(|p| p != project)
    {
        notes.push(format!("exported from another project ({}); heights are recomputed from this project's terrain", bp.scenario.name));
    }

    if replace {
        for n in store.list_nodes(project).await.map_err(err)? {
            store.delete_node(&n.id).await.map_err(err)?;
        }
        for l in store.list_user_layers(project).await.map_err(err)? {
            if matches!(l.kind.as_str(), "aoi" | "asset" | "launch") {
                store.delete_user_layer(&l.id).await.map_err(err)?;
            }
        }
    }

    // Nodes.
    let mut nodes = 0;
    for f in &doc.features {
        if let (Properties::RfNode(n), Some(at)) = (&f.properties, f.geometry.as_point()) {
            let spec = serde_json::to_value(n.to_node()?).map_err(err)?;
            store.create_node(project, &n.name, n.archetype.as_deref(), at, &spec).await.map_err(|e| format!("node {}: {}", n.name, err(e)))?;
            nodes += 1;
        }
    }

    // Mission and launch-site layers, one per (role, layer name), in document order.
    let mut groups: BTreeMap<(usize, &str, &str), Vec<&Feature>> = BTreeMap::new();
    let mut first: HashMap<(&str, &str), usize> = HashMap::new();
    for (i, f) in doc.features.iter().enumerate() {
        let key = match &f.properties {
            Properties::Aoi(a) => ("aoi", a.layer.as_str()),
            Properties::Asset(a) => ("asset", a.layer.as_str()),
            Properties::LaunchSite(s) => ("launch", s.layer.as_str()),
            Properties::RfNode(_) => continue,
        };
        let order = *first.entry(key).or_insert(i);
        groups.entry((order, key.0, key.1)).or_default().push(f);
    }
    let (mut areas, mut launch_sites, mut layers) = (0, 0, 0);
    for ((_, role, layer), features) in groups {
        let rows: Vec<(Value, Value)> = features.iter().map(|f| (f.geometry.to_value(), json!({ "name": f.properties.name() }))).collect();
        let report = store.import_features(project, layer, "scenario document", &rows).await.map_err(|e| format!("layer {layer}: {}", err(e)))?;
        if !report.skipped.is_empty() {
            notes.push(format!("layer {layer}: {}", report.skipped.join("; ")));
        }
        let buffers: Vec<f64> = features
            .iter()
            .filter_map(|f| match &f.properties {
                Properties::Aoi(a) | Properties::Asset(a) => Some(a.buffer_m),
                _ => None,
            })
            .collect();
        let buffer = buffers.first().copied().unwrap_or(0.0);
        if buffers.iter().any(|b| *b != buffer) {
            notes.push(format!("layer {layer}: features have different buffers; the layer uses the first, {buffer} m"));
        }
        store.set_layer_role(&report.layer.id, role, buffer, true).await.map_err(|e| format!("layer {layer}: {}", err(e)))?;
        layers += 1;
        if role == "launch" {
            launch_sites += report.imported;
        } else {
            areas += report.imported;
        }

        // Hand-edited keep-out zones, matched to the imported features by name in order.
        let mut stored: Vec<_> = store.list_features(project).await.map_err(err)?.into_iter().filter(|s| s.layer_id == report.layer.id).collect();
        for f in &features {
            let (Properties::Aoi(a) | Properties::Asset(a)) = &f.properties else { continue };
            let Some(k) = &a.keepout else { continue };
            if let Some(pos) = stored.iter().position(|s| s.name == a.name) {
                let s = stored.remove(pos);
                store.update_keepout(&s.id, &k.to_value()).await.map_err(|e| format!("{}: keep-out zone: {}", a.name, err(e)))?;
            }
        }
    }

    let bp = doc.bullet_proof.as_ref();
    Ok(Imported {
        nodes,
        areas,
        launch_sites,
        layers,
        simulation: bp.and_then(|b| b.simulation.clone()),
        optimiser: bp.and_then(|b| b.optimiser.clone()),
        notes,
    })
}
