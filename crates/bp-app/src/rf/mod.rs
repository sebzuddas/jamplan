//! RF assets (S4) and Sionna RT coverage (S5).
//!
//! The orchestrator owns the RF bookkeeping; Sionna RT (in its container) only supplies path
//! gain over a terrain-following measurement surface (ADR-0006). Here:
//!   received power = transmit power + (antenna gain − pattern gain) + path gain + 0 dBi receiver.

pub mod scene;

use crate::state::{AppState, err};
use bp_adapt_sionna::{RadioMapRequest, Sionna, Solver, Tx};
use bp_geo::{BBox, LonLat};
use bp_store::RfNode;
use bp_world::{Function, Node, Pattern, PlatformKind, Radio};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use tauri::{AppHandle, Emitter};

// ------------------------------------------------------------------ nodes

#[derive(Serialize)]
pub struct ArchetypeInfo {
    id: &'static str,
    name: &'static str,
    description: &'static str,
    node: Node,
}

#[tauri::command]
pub fn list_archetypes() -> Vec<ArchetypeInfo> {
    bp_world::ARCHETYPES.iter().map(|a| ArchetypeInfo { id: a.id, name: a.name, description: a.description, node: (a.build)() }).collect()
}

/// A node as the UI sees it: stored record, parsed spec, power draw and validation problems.
#[derive(Serialize)]
pub struct NodeView {
    #[serde(flatten)]
    node: RfNode,
    draw_w: Option<f64>,
    problems: Vec<String>,
}

fn view(n: RfNode) -> NodeView {
    match serde_json::from_value::<Node>(n.spec.clone()) {
        Ok(spec) => NodeView { draw_w: Some(spec.draw_w()), problems: spec.problems(), node: n },
        Err(e) => NodeView { draw_w: None, problems: vec![format!("unreadable node specification: {e}")], node: n },
    }
}

#[tauri::command]
pub async fn list_nodes(state: tauri::State<'_, AppState>, project: String) -> Result<Vec<NodeView>, String> {
    Ok(state.store().await?.list_nodes(&project).await.map_err(err)?.into_iter().map(view).collect())
}

/// Nodes go inside the site and outside every keep-out zone (mission layers' buffers).
pub(crate) async fn check_inside(state: &AppState, project: &str, at: LonLat) -> Result<(), String> {
    let store = state.store().await?;
    if !store.inside_site(project, at).await.map_err(err)? {
        return Err("RF nodes must be placed inside the site extent".into());
    }
    if let Some((name, buffer)) = store.keepout_violation(project, at).await.map_err(err)? {
        return Err(format!("inside the {buffer:.0} m keep-out zone of “{name}”"));
    }
    Ok(())
}

#[tauri::command]
pub async fn create_node(
    state: tauri::State<'_, AppState>,
    project: String,
    archetype: String,
    lon: f64,
    lat: f64,
) -> Result<NodeView, String> {
    let at = LonLat { lon, lat };
    check_inside(&state, &project, at).await?;
    create_node_at(state.store().await?, &project, &archetype, at, None).await
}

/// Create a node of an archetype at a checked position. It stands on `mount_m` when given,
/// otherwise on whatever is under it (`mount_at`).
pub(crate) async fn create_node_at(store: &bp_store::Store, project: &str, archetype: &str, at: LonLat, mount_m: Option<f64>) -> Result<NodeView, String> {
    let mut spec = bp_world::archetype(archetype).ok_or_else(|| format!("unknown archetype {archetype}"))?;
    spec.mount_m = match mount_m {
        Some(m) => m,
        None => mount_at(store, project, spec.platform, at).await?,
    };
    let n = store.list_nodes(project).await.map_err(err)?.len() + 1;
    let name = format!("Node {n}");
    let value = serde_json::to_value(&spec).map_err(err)?;
    Ok(view(store.create_node(project, &name, Some(archetype), at, &value).await.map_err(err)?))
}

/// What a node of this platform stands on at `at` [m]: the roof of the OSM building there for a
/// mast (9 m when OSM has no height), the ground for vehicles and aircraft.
pub(crate) async fn mount_at(store: &bp_store::Store, project: &str, platform: PlatformKind, at: LonLat) -> Result<f64, String> {
    if platform != PlatformKind::Mast {
        return Ok(0.0);
    }
    Ok(store.building_height_at(project, at).await.map_err(err)?.unwrap_or(0.0))
}

/// Height of the OSM building under a point [m], if any (for "from building" in Properties).
#[tauri::command]
pub async fn building_height_at(state: tauri::State<'_, AppState>, project: String, lon: f64, lat: f64) -> Result<Option<f64>, String> {
    state.store().await?.building_height_at(&project, LonLat { lon, lat }).await.map_err(err)
}

/// Replace a node's name and/or specification. An invalid specification is rejected with every
/// failed limit stated (JAM-004), and nothing is saved.
#[tauri::command]
pub async fn update_node(state: tauri::State<'_, AppState>, id: String, name: Option<String>, spec: Option<Node>) -> Result<NodeView, String> {
    if let Some(s) = &spec {
        let p = s.problems();
        if !p.is_empty() {
            return Err(p.join("\n"));
        }
    }
    let value = spec.map(serde_json::to_value).transpose().map_err(err)?;
    Ok(view(state.store().await?.update_node(&id, name.as_deref(), value.as_ref(), None).await.map_err(err)?))
}

#[tauri::command]
pub async fn move_node(state: tauri::State<'_, AppState>, id: String, lon: f64, lat: f64) -> Result<NodeView, String> {
    let store = state.store().await?;
    let project = store.project_of_node(&id).await.map_err(err)?;
    let at = LonLat { lon, lat };
    check_inside(&state, &project, at).await?;
    // The node stands on whatever is under its new position: onto a roof, or down to the ground.
    let spec = match serde_json::from_value::<Node>(store.get_node(&id).await.map_err(err)?.spec) {
        Ok(mut spec) => {
            spec.mount_m = mount_at(store, &project, spec.platform, at).await?;
            Some(serde_json::to_value(&spec).map_err(err)?)
        }
        Err(_) => None, // unreadable: move it and leave the specification as it is
    };
    Ok(view(store.update_node(&id, None, spec.as_ref(), Some(at)).await.map_err(err)?))
}

#[tauri::command]
pub async fn delete_node(state: tauri::State<'_, AppState>, id: String) -> Result<(), String> {
    state.store().await?.delete_node(&id).await.map_err(err)
}

// ------------------------------------------------------------------ bands and mission layers

#[tauri::command]
pub async fn list_bands(state: tauri::State<'_, AppState>, project: String) -> Result<Vec<bp_store::Band>, String> {
    state.store().await?.list_bands(&project).await.map_err(err)
}

#[tauri::command]
pub async fn create_band(state: tauri::State<'_, AppState>, project: String, name: String, lo_mhz: f64, hi_mhz: f64) -> Result<bp_store::Band, String> {
    let name = if name.trim().is_empty() { format!("{lo_mhz}–{hi_mhz} MHz") } else { name.trim().to_owned() };
    state.store().await?.create_band(&project, &name, lo_mhz, hi_mhz).await.map_err(err)
}

#[tauri::command]
pub async fn delete_band(state: tauri::State<'_, AppState>, id: String) -> Result<(), String> {
    state.store().await?.delete_band(&id).await.map_err(err)
}

/// Make a user layer an area of interest (`aoi`), an important asset (`asset`) or plain
/// (`drawn`/`imported`), with a keep-out buffer [m]. Regenerating a hand-edited keep-out zone
/// needs `force` (the front end asks the user first).
#[tauri::command]
pub async fn set_layer_role(state: tauri::State<'_, AppState>, id: String, kind: String, buffer_m: f64, force: Option<bool>) -> Result<(), String> {
    state.store().await?.set_layer_role(&id, &kind, buffer_m, force.unwrap_or(false)).await.map_err(err)
}

/// Keep-out zones (stored per mission feature) as a GeoJSON FeatureCollection.
#[tauri::command]
pub async fn keepout_zones(state: tauri::State<'_, AppState>, project: String) -> Result<serde_json::Value, String> {
    let zones = state.store().await?.keepout_zones(&project).await.map_err(err)?;
    Ok(serde_json::json!({
        "type": "FeatureCollection",
        "features": zones.into_iter().map(|z| serde_json::json!({
            "type": "Feature",
            "geometry": z.geometry,
            "properties": { "layer_id": z.layer_id, "feature_id": z.feature_id, "edited": z.edited },
        })).collect::<Vec<_>>(),
    }))
}

/// Replace a feature's keep-out zone with a shape edited by the user.
#[tauri::command]
pub async fn update_keepout(state: tauri::State<'_, AppState>, id: String, geometry: serde_json::Value) -> Result<(), String> {
    state.store().await?.update_keepout(&id, &geometry).await.map_err(err)
}

/// Discard hand edits and regenerate a feature's keep-out zone from its layer's buffer.
#[tauri::command]
pub async fn regenerate_keepout(state: tauri::State<'_, AppState>, id: String) -> Result<(), String> {
    state.store().await?.regenerate_keepout(&id).await.map_err(err)
}

// ------------------------------------------------------------------ engine

#[tauri::command]
pub async fn engine_status() -> Result<bp_adapt_sionna::Health, String> {
    Sionna::from_env().map_err(err)?.health().await.map_err(err)
}

// ------------------------------------------------------------------ coverage

#[derive(Debug, Clone, Deserialize)]
pub struct CoverageSettings {
    /// `quick` (native first-order model, Planning fidelity) or `sionna` (ray tracing, Engineering).
    #[serde(default = "quick")]
    pub engine: String,
    /// `rss` (strongest comms radio), `total` (all emitters, powers summed), `sinr` (best comms
    /// over interference + noise; own jammers count: fratricide), `jamming` (jammers summed) or
    /// `js` (jamming over a red drone link's wanted signal, at a drone at the receiver height).
    pub product: String,
    pub rx_height_m: f64,
    /// Datum of `rx_height_m` (VIEW-009): `agl` above the surface, or `amsl` for a level slice.
    #[serde(default = "agl")]
    pub rx_datum: String,
    /// User-set excess loss on every path (VIEW-008).
    #[serde(default)]
    pub attenuation: bp_rf::Excess,
    /// The red link a `js` map is for.
    #[serde(default)]
    pub js_link: Option<JsLink>,
    /// Coverage cell size; automatic when absent.
    pub cell_m: Option<f64>,
    pub threshold_dbm: f64,
    pub max_depth: u32,
    pub samples_per_tx: u64,
    pub diffraction: bool,
    pub seed: u64,
    /// Only radios whose channel overlaps this band [MHz, lo..hi].
    #[serde(default)]
    pub band_mhz: Option<(f64, f64)>,
    /// Node positions to use instead of the stored ones (a node being dragged, not yet saved).
    #[serde(default)]
    pub overrides: Vec<NodeAt>,
    /// Result slot (one per band layer), for the value under the cursor.
    #[serde(default)]
    pub key: Option<String>,
}

/// A red drone link for the J/S map (RF-002, RF-007): its transmitter stands at a launch site
/// (the operator) and its receiver is on a drone at each cell, at the map's receiver height.
#[derive(Debug, Clone, Deserialize)]
pub struct JsLink {
    pub launch: LonLat,
    /// Operator antenna height above the ground [m].
    #[serde(default = "operator_height")]
    pub operator_agl_m: f64,
    /// Drone profile id (`bp_sim::profiles`).
    pub profile: String,
    /// `command` or `gnss`: the links received on the drone. Video is received at the operator,
    /// so it is one value, not a map.
    pub role: bp_sim::LinkRole,
}

fn operator_height() -> f64 {
    2.0
}

fn agl() -> String {
    "agl".into()
}

impl CoverageSettings {
    fn rx(&self) -> bp_rf::RxHeight {
        if self.rx_datum == "amsl" { bp_rf::RxHeight::Amsl(self.rx_height_m) } else { bp_rf::RxHeight::Agl(self.rx_height_m) }
    }
    fn rx_text(&self) -> String {
        if self.rx_datum == "amsl" {
            format!("a level slice at {} m above mean sea level (EGM2008, the DEM datum); cells where the surface is higher are masked", self.rx_height_m)
        } else {
            format!("{} m above the surface (terrain or roof)", self.rx_height_m)
        }
    }
    fn check(&self) -> Result<(), String> {
        match self.rx_datum.as_str() {
            "agl" if !(0.0..=500.0).contains(&self.rx_height_m) => Err(format!("receiver height {} m must be between 0 and 500 m", self.rx_height_m)),
            "amsl" if !(-500.0..=9000.0).contains(&self.rx_height_m) => Err(format!("level {} m AMSL must be between −500 and 9000 m", self.rx_height_m)),
            "agl" | "amsl" => self.attenuation.problem().map_or(Ok(()), Err),
            d => Err(format!("unknown receiver datum {d} (agl or amsl)")),
        }
    }
}

/// The J/S at which a digital drone link drops to 50 % quality with noise neglected: its
/// processing gain minus the lowest rate step's SINR50 (e.g. 43 − 10 = 33 dB for GNSS L1).
pub fn link_breaking_js_db(l: &bp_sim::drone::DroneLink) -> Option<f64> {
    match &l.model {
        bp_sim::LinkModel::Digital { steps, processing_gain_db, .. } => {
            steps.iter().map(|s| s.sinr50_db).reduce(f64::min).map(|s| processing_gain_db - s)
        }
        bp_sim::LinkModel::Analog { capture_db, .. } => Some(-capture_db),
    }
}

/// The drone link a J/S map is for.
fn js_drone_link(j: &JsLink) -> Result<(bp_sim::Profile, bp_sim::drone::DroneLink), String> {
    let p = bp_sim::profiles().into_iter().find(|p| p.id == j.profile).ok_or_else(|| format!("unknown drone profile {}", j.profile))?;
    if j.role == bp_sim::LinkRole::Video {
        return Err("video is received at the operator, so its J/S is one value, not a map: choose the command or GNSS link".into());
    }
    let l = p.links.iter().find(|l| l.role == j.role).cloned().ok_or_else(|| format!("{} has no {:?} link", p.name, j.role))?;
    Ok((p, l))
}

/// The wanted-signal side of a J/S map: the red link's transmitter at the launch site, or a
/// fixed level at the drone for GNSS.
#[derive(Clone)]
struct JsMap {
    profile: bp_sim::Profile,
    link: bp_sim::drone::DroneLink,
    launch: LonLat,
    operator_agl_m: f64,
}

impl JsMap {
    fn emitter(&self) -> bp_rf::Emitter {
        bp_rf::Emitter { at: self.launch, height_agl_m: self.operator_agl_m, freq_mhz: self.link.freq_mhz, eirp_dbm: self.link.power_dbm, beam: bp_rf::Beam::Omni }
    }
    fn is_gnss(&self) -> bool {
        self.link.role == bp_sim::LinkRole::Gnss
    }
    /// Wanted signal [dBm] at a drone in each raster cell. The drone's receive gain applies to
    /// the jamming as well, so it cancels in J/S and is left out of both.
    fn wanted(&self, surf: bp_rf::Surface, raster: &bp_rf::Raster, rx: bp_rf::RxHeight) -> Vec<f32> {
        if self.is_gnss() { vec![self.link.power_dbm as f32; raster.nx * raster.ny] } else { bp_rf::received(surf, raster, rx, &self.emitter()) }
    }
    /// Wanted signal [dBm] at each level of a vertical column at `at`.
    fn wanted_levels(&self, surf: bp_rf::Surface, at: LonLat, levels: &[f64]) -> Vec<f64> {
        if self.is_gnss() {
            return vec![self.link.power_dbm; levels.len()];
        }
        let e = self.emitter();
        bp_rf::loss_levels(surf, e.at, e.height_agl_m, at, levels, e.freq_mhz).into_iter().map(|l| e.eirp_dbm - l).collect()
    }
    fn text(&self) -> String {
        let l = &self.link;
        let source = if self.is_gnss() {
            format!("a fixed {} dBm satellite signal", l.power_dbm)
        } else {
            format!("the operator at the launch site ({} m above ground, {} dBm EIRP, omni)", self.operator_agl_m, l.power_dbm)
        };
        let breaks = link_breaking_js_db(l).map_or(String::new(), |b| format!("; the link breaks near J/S = {b:.0} dB (processing gain − SINR50, noise neglected)"));
        format!(
            "J/S on the {:?} link of {} (generic): jamming summed in the link's {} MHz channel at {} MHz, over the wanted signal from {source}, for a drone at the receiver height{breaks}. Receive antenna gain cancels.",
            l.role, self.profile.name, l.bandwidth_mhz, l.freq_mhz
        )
    }
}

/// What a coverage map or cross-section needs before any propagation: the site, the radios in
/// the band, the noise floor, the effective band and, for J/S, the red link.
struct Prepared {
    p: bp_store::Project,
    txs: Vec<TxRadio>,
    warnings: Vec<String>,
    noise: f64,
    band: Option<(f64, f64)>,
    js: Option<JsMap>,
}

async fn prepare(store: &bp_store::Store, project: &str, s: &CoverageSettings) -> Result<Prepared, String> {
    s.check()?;
    let js = if s.product == "js" {
        let j = s.js_link.as_ref().ok_or("choose a launch site and a drone link for the J/S map")?;
        let (profile, link) = js_drone_link(j)?;
        Some(JsMap { profile, link, launch: j.launch, operator_agl_m: j.operator_agl_m })
    } else {
        None
    };
    // A J/S map counts the jammers in the drone link's channel, as the simulation does.
    let mut sel = s.clone();
    if let Some(js) = &js {
        sel.product = "jamming".into();
        sel.band_mhz = Some((js.link.freq_mhz - js.link.bandwidth_mhz / 2.0, js.link.freq_mhz + js.link.bandwidth_mhz / 2.0));
    }
    let p = store.get_project(project).await.map_err(err)?.ok_or("no such project")?;
    let nodes = store.list_nodes(project).await.map_err(err)?;
    // A dragged node stands on whatever is under the cursor, as it will once dropped.
    let mut mounts = BTreeMap::new();
    for o in &s.overrides {
        let Some(n) = nodes.iter().find(|n| n.id == o.node) else { continue };
        if let Ok(spec) = serde_json::from_value::<Node>(n.spec.clone()) {
            mounts.insert(n.id.clone(), mount_at(store, project, spec.platform, LonLat { lon: o.lon, lat: o.lat }).await?);
        }
    }
    let (txs, warnings) = select_radios(&nodes, &sel, &mounts).map_err(|e| if js.is_some() { format!("{e} of the drone link") } else { e })?;
    let band_bw = sel.band_mhz.map_or_else(|| txs.iter().map(|t| t.radio.bandwidth_mhz).fold(0.0, f64::max), |(lo, hi)| hi - lo);
    Ok(Prepared { p, txs, warnings, noise: noise_dbm(band_bw), band: sel.band_mhz, js })
}

#[derive(Debug, Clone, Deserialize)]
pub struct NodeAt {
    pub node: String,
    pub lon: f64,
    pub lat: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Stats {
    pub cells: usize,
    /// Fraction of the site at or above the threshold, and at threshold ± 10 dB (OPT-016).
    pub above: f64,
    pub above_minus10: f64,
    pub above_plus10: f64,
    /// Cells no ray reached (shadowed beyond the path depth, or too few rays): unknown, not "no signal".
    pub no_path: f64,
    pub min_dbm: f32,
    pub max_dbm: f32,
}

/// Coverage statistics inside one area of interest.
#[derive(Debug, Clone, Serialize)]
pub struct AoiStats {
    pub layer_id: String,
    pub name: String,
    pub cells: usize,
    pub above: f64,
    pub above_minus10: f64,
    pub above_plus10: f64,
    /// Worst (lowest) value inside the area.
    pub min: f32,
}

#[derive(Debug, Clone, Serialize)]
pub struct CoverageResult {
    pub project: String,
    pub key: Option<String>,
    pub product: String,
    pub bounds: BBox,
    pub nx: usize,
    pub ny: usize,
    pub cell_m: (f64, f64),
    /// Received power [dBm] per cell, row-major from the north-west; NaN where nothing arrives.
    #[serde(skip)]
    pub values: Vec<f32>,
    pub threshold_dbm: f64,
    /// `dBm` for power products, `dB` for SINR.
    pub unit: String,
    pub stats: Stats,
    /// Statistics per area of interest.
    pub aoi: Vec<AoiStats>,
    /// Thermal noise in the band [dBm] (SINR).
    pub noise_dbm: f64,
    pub transmitters: usize,
    pub model_card: Vec<(String, String)>,
    pub warnings: Vec<String>,
    pub timing_s: f64,
    /// PNG of the coverage raster, base64.
    pub image_png_b64: String,
    /// Lowest and highest terrain over the site [m AMSL], for the Z slider's AMSL range.
    pub ground_m: Option<(f64, f64)>,
}

/// Lowest and highest DEM value inside a box [m AMSL].
fn ground_range(dem: &bp_terrain::Dem, bbox: BBox) -> Option<(f64, f64)> {
    let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
    for g in &dem.grids {
        for j in 0..g.ny {
            let lat = g.north - (j as f64 + 0.5) * g.dlat;
            if !(bbox.south..=bbox.north).contains(&lat) {
                continue;
            }
            for i in 0..g.nx {
                let lon = g.west + (i as f64 + 0.5) * g.dlon;
                let v = g.data[j * g.nx + i];
                if (bbox.west..=bbox.east).contains(&lon) && v.is_finite() {
                    (lo, hi) = (lo.min(v), hi.max(v));
                }
            }
        }
    }
    (lo <= hi).then_some((f64::from(lo), f64::from(hi)))
}

fn quick() -> String {
    "quick".into()
}

fn emit(app: &AppHandle, stage: &str, message: impl Into<String>) {
    let _ = app.emit("rf_progress", serde_json::json!({ "stage": stage, "message": message.into() }));
}

fn scenes_root() -> PathBuf {
    std::env::var_os("BP_SCENES_DIR").map(PathBuf::from).unwrap_or_else(|| {
        PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share/bullet-proof/scenes")
    })
}

#[derive(Clone)]
struct TxRadio {
    radio: Radio,
    at: LonLat,
    height_agl_m: f64,
    /// Fraction of the radio's power inside the analysed band [dB] (RF-003): 0 if fully inside.
    in_band_db: f64,
}

/// Sionna pattern name and the gain already contained in that pattern [dBi].
fn pattern_of(r: &Radio) -> (&'static str, f64) {
    match r.pattern {
        Pattern::Omni => ("iso", 0.0),
        // 3GPP TR 38.901 element: ~8 dBi, 65° beamwidth (fixed in Sionna).
        Pattern::Sector { .. } => ("tr38901", 8.0),
    }
}

/// Compute a coverage raster with Sionna RT. Long-running: progress arrives as `rf_progress`.
#[tauri::command]
pub async fn compute_coverage(app: AppHandle, state: tauri::State<'_, AppState>, project: String, settings: CoverageSettings) -> Result<CoverageResult, String> {
    let store = state.store().await?;
    let dem = state.dem(&project).await?.ok_or("the terrain (DEM) is not loaded yet")?;
    let mut result = coverage(store, &dem, &state.buildings, &project, &settings, |stage, msg| emit(&app, stage, msg)).await?;
    result.ground_m = ground_range(&dem, result.bounds);
    state.rf.lock().await.insert(settings.key.clone().unwrap_or_default(), result.clone());
    Ok(result)
}

/// Receiver noise figure assumed for SINR [dB].
const NOISE_FIGURE_DB: f64 = 6.0;

/// Enabled radios of the stored nodes whose channels overlap the band (all radios without one).
/// Each carries the share of its power that falls inside the band (RF-003).
/// `mounts` holds the structure under each dragged node at its override position.
fn select_radios(nodes: &[RfNode], s: &CoverageSettings, mounts: &BTreeMap<String, f64>) -> Result<(Vec<TxRadio>, Vec<String>), String> {
    if !matches!(s.product.as_str(), "rss" | "total" | "sinr" | "jamming" | "js") {
        return Err(format!("unknown product {}", s.product));
    }
    let mut txs = Vec::new();
    let mut warnings = Vec::new();
    for n in nodes {
        let mut spec: Node = serde_json::from_value(n.spec.clone()).map_err(|e| format!("{}: {e}", n.name))?;
        let at = s.overrides.iter().find(|o| o.node == n.id).map_or(n.position, |o| LonLat { lon: o.lon, lat: o.lat });
        if let Some(m) = mounts.get(&n.id) {
            spec.mount_m = *m;
        }
        for r in spec.radios.iter().filter(|r| r.enabled) {
            let in_band_db = match s.band_mhz {
                Some((lo, hi)) => {
                    let ov = bp_world::overlap_mhz((lo + hi) / 2.0, hi - lo, r.freq_mhz, r.bandwidth_mhz);
                    if ov <= 0.0 {
                        continue;
                    }
                    10.0 * (ov / r.bandwidth_mhz).min(1.0).log10()
                }
                None => 0.0,
            };
            if s.engine == "sionna"
                && let Pattern::Sector { beamwidth_deg } = r.pattern
                && (beamwidth_deg - 65.0).abs() > 5.0
            {
                warnings.push(format!("{} / {}: sector modelled with Sionna's 65° TR 38.901 element, not {beamwidth_deg}°", n.name, r.name));
            }
            txs.push(TxRadio { radio: r.clone(), at, height_agl_m: spec.antenna_agl_m(), in_band_db });
        }
    }
    let comms = txs.iter().filter(|t| t.radio.function == Function::Comms).count();
    let jam = txs.len() - comms;
    match s.product.as_str() {
        _ if txs.is_empty() => Err("no enabled radios in this band".into()),
        "sinr" | "rss" if comms == 0 => Err("no comms radios in this band (try Jamming or Total power)".into()),
        "jamming" if jam == 0 => Err("no jamming radios in this band".into()),
        _ => Ok((txs, warnings)),
    }
}

/// Thermal noise in a bandwidth [dBm]: −174 dBm/Hz + 10 log B + NF.
fn noise_dbm(bandwidth_mhz: f64) -> f64 {
    -174.0 + 10.0 * (bandwidth_mhz * 1e6).log10() + NOISE_FIGURE_DB
}

fn emitter(t: &TxRadio) -> bp_rf::Emitter {
    bp_rf::Emitter {
        at: t.at,
        height_agl_m: t.height_agl_m,
        freq_mhz: t.radio.freq_mhz,
        eirp_dbm: t.radio.power_dbm() + t.radio.gain_dbi + t.in_band_db,
        beam: match t.radio.pattern {
            Pattern::Omni => bp_rf::Beam::Omni,
            Pattern::Sector { beamwidth_deg } => bp_rf::Beam::Sector { beamwidth_deg, azimuth_deg: t.radio.azimuth_deg },
        },
    }
}

/// Combine per-transmitter received power [dBm] per cell into the product. Signals from
/// different transmitters are independent, so powers add linearly (mW), never in dB:
/// two equal signals give +3 dB. SINR divides the strongest comms signal by everything else in
/// the band (other comms radios interfere; own jammers count: fratricide) plus thermal noise.
fn combine(rss: &[f32], txs: &[TxRadio], cells: usize, product: &str, noise_dbm: f64) -> Vec<f32> {
    let mw = |d: f32| 10f64.powf(f64::from(d) / 10.0);
    let db = |m: f64| if m > 0.0 { (10.0 * m.log10()) as f32 } else { f32::NAN };
    let noise = 10f64.powf(noise_dbm / 10.0);
    (0..cells)
        .map(|c| {
            let at = |k: usize| rss[k * cells + c];
            let is_comms = |k: usize| txs[k].radio.function == Function::Comms;
            let all = (0..txs.len()).filter(|&k| at(k).is_finite());
            match product {
                "total" => db(all.map(|k| mw(at(k))).sum()),
                "jamming" => db(all.filter(|&k| !is_comms(k)).map(|k| mw(at(k))).sum()),
                "rss" => all.filter(|&k| is_comms(k)).map(at).fold(f32::NAN, f32::max),
                _ => {
                    // SINR: best comms server against the sum of every other emitter + noise.
                    let Some(best) = all.clone().filter(|&k| is_comms(k)).max_by(|&a, &b| at(a).total_cmp(&at(b))) else { return f32::NAN };
                    let interference: f64 = all.filter(|&k| k != best).map(|k| mw(at(k))).sum();
                    at(best) - (10.0 * (interference + noise).log10()) as f32
                }
            }
        })
        .collect()
}

fn band_text(band: Option<(f64, f64)>, noise: f64) -> String {
    match band {
        Some((lo, hi)) => format!("{lo}–{hi} MHz; radios partly in band count with their in-band share of power; noise {noise:.1} dBm (NF {NOISE_FIGURE_DB} dB)"),
        None => format!("all radios; noise {noise:.1} dBm (NF {NOISE_FIGURE_DB} dB)"),
    }
}

fn product_text(p: &str) -> String {
    match p {
        "rss" => "received power of the strongest comms radio (best server)",
        "total" => "total received power of every emitter in the band, summed in linear power (independent signals: +3 dB for two equal)",
        "sinr" => "SINR: strongest comms radio over (all other in-band emitters, incl. own jammers, + thermal noise)",
        "js" => "J/S against a red drone link",
        _ => "total received jamming power, summed in linear power",
    }
    .into()
}

/// Quick model over a raster, in parallel. Pure CPU; call from a blocking task.
fn quick_rasters(surf: bp_rf::Surface, raster: &bp_rf::Raster, rx: bp_rf::RxHeight, txs: &[TxRadio]) -> Vec<f32> {
    txs.iter().flat_map(|t| bp_rf::received(surf, raster, rx, &emitter(t))).collect()
}

/// Building footprints as rings of lon/lat with heights.
fn footprint_rings(footprints: &[(serde_json::Value, f64)]) -> Vec<(Vec<Vec<LonLat>>, f64)> {
    footprints
        .iter()
        .filter_map(|(g, h)| {
            let rings = g["coordinates"]
                .as_array()?
                .iter()
                .filter_map(|r| r.as_array())
                .map(|r| r.iter().filter_map(|c| Some(LonLat { lon: c[0].as_f64()?, lat: c[1].as_f64()? })).collect())
                .collect();
            Some((rings, *h))
        })
        .collect()
}

/// Building tops rasterised over the site (cached until the buildings change).
async fn building_raster(
    store: &bp_store::Store,
    cache: &tokio::sync::Mutex<Option<(String, std::sync::Arc<bp_terrain::Grid>)>>,
    dem: &std::sync::Arc<bp_terrain::Dem>,
    project: &str,
    bbox: BBox,
) -> Result<(std::sync::Arc<bp_terrain::Grid>, usize), String> {
    let fp = store.building_footprints(project, bbox).await.map_err(err)?;
    let key = format!("{project}:{}:{:.1}", fp.len(), fp.iter().map(|f| f.1).sum::<f64>());
    if let Some((k, g)) = cache.lock().await.as_ref()
        && *k == key
    {
        return Ok((g.clone(), fp.len()));
    }
    let n = fp.len();
    let (w, h) = bp_geo::extent::bbox_size_km(bbox);
    let cell = (w.max(h) * 1000.0 / 2500.0).max(5.0);
    let dem = dem.clone();
    let grid = tauri::async_runtime::spawn_blocking(move || bp_rf::rasterize_buildings(&dem, bbox, cell, &footprint_rings(&fp)))
        .await
        .map_err(err)?;
    let grid = std::sync::Arc::new(grid);
    *cache.lock().await = Some((key, grid.clone()));
    Ok((grid, n))
}

/// Statistics of a raster (cell centres on a regular lon/lat grid over `bbox`) inside each area of interest.
fn aoi_stats(values: &[f32], bbox: BBox, nx: usize, ny: usize, aois: &[bp_store::MissionFeature], threshold: f64) -> Vec<AoiStats> {
    aois.iter()
        .filter(|f| f.kind == "aoi")
        .filter_map(|f| {
            let polys: Vec<Vec<Vec<LonLat>>> = match f.geometry["type"].as_str()? {
                "Polygon" => vec![footprint_rings(&[(f.geometry.clone(), 0.0)]).pop()?.0],
                "MultiPolygon" => f.geometry["coordinates"]
                    .as_array()?
                    .iter()
                    .filter_map(|p| footprint_rings(&[(serde_json::json!({ "coordinates": p }), 0.0)]).pop().map(|x| x.0))
                    .collect(),
                _ => return None, // points and lines have no area
            };
            let mut inside = Vec::new();
            for j in 0..ny {
                for i in 0..nx {
                    let c = LonLat {
                        lon: bbox.west + (bbox.east - bbox.west) * (i as f64 + 0.5) / nx as f64,
                        lat: bbox.north - (bbox.north - bbox.south) * (j as f64 + 0.5) / ny as f64,
                    };
                    if polys.iter().any(|rings| rings.iter().filter(|r| ring_contains(r, c)).count() % 2 == 1) {
                        inside.push(values[j * nx + i]);
                    }
                }
            }
            let n = inside.len().max(1) as f64;
            let frac = |t: f64| inside.iter().filter(|v| v.is_finite() && f64::from(**v) >= t).count() as f64 / n;
            Some(AoiStats {
                layer_id: f.layer_id.clone(),
                name: f.name.clone(),
                cells: inside.len(),
                above: frac(threshold),
                above_minus10: frac(threshold - 10.0),
                above_plus10: frac(threshold + 10.0),
                min: inside.iter().copied().fold(f32::INFINITY, |a, b| if b.is_finite() { a.min(b) } else { a }),
            })
        })
        .collect()
}

fn ring_contains(ring: &[LonLat], p: LonLat) -> bool {
    let mut c = false;
    let n = ring.len();
    for k in 0..n {
        let (a, b) = (ring[k], ring[(k + n - 1) % n]);
        if (a.lat > p.lat) != (b.lat > p.lat) && p.lon < (b.lon - a.lon) * (p.lat - a.lat) / (b.lat - a.lat) + a.lon {
            c = !c;
        }
    }
    c
}

/// The coverage pipeline, independent of Tauri (headless use and tests).
pub async fn coverage(
    store: &bp_store::Store,
    dem: &std::sync::Arc<bp_terrain::Dem>,
    buildings: &tokio::sync::Mutex<Option<(String, std::sync::Arc<bp_terrain::Grid>)>>,
    project: &str,
    s: &CoverageSettings,
    progress: impl Fn(&str, String),
) -> Result<CoverageResult, String> {
    let t0 = std::time::Instant::now();
    let project = project.to_owned();
    let Prepared { p, txs, mut warnings, noise, band, js } = prepare(store, &project, s).await?;
    let (sw, sh) = bp_geo::extent::bbox_size_km(p.bbox);
    let rx_h = s.rx_height_m;
    let mission = store.mission_features(&project).await.map_err(err)?;

    if s.engine == "quick" {
        let (bgrid, n_buildings) = building_raster(store, buildings, dem, &project, p.bbox).await?;
        progress("solve", format!("quick model, {} radios, {n_buildings} buildings", txs.len()));
        // While a node is dragged, a coarser raster keeps the update interactive.
        let auto = (sw.max(sh) * 1000.0 / 250.0).max(20.0) * if s.overrides.is_empty() { 1.0 } else { 1.6 };
        let raster = bp_rf::Raster::over(p.bbox, s.cell_m.unwrap_or(auto), 400);
        let cells = raster.nx * raster.ny;
        let (dem2, txs2, b2, rx, excess, js2) = (dem.clone(), txs.clone(), bgrid.clone(), s.rx(), s.attenuation, js.clone());
        let product = if js.is_some() { "jamming".to_string() } else { s.product.clone() };
        let values = tauri::async_runtime::spawn_blocking(move || {
            let surf = bp_rf::Surface::with_buildings(&dem2, &b2).with_excess(excess);
            let rss = quick_rasters(surf, &raster, rx, &txs2);
            let mut values = combine(&rss, &txs2, cells, &product, noise);
            if let Some(js) = &js2 {
                let wanted = js.wanted(surf, &raster, rx);
                for (v, s) in values.iter_mut().zip(wanted) {
                    *v -= s;
                }
            }
            values
        })
        .await
        .map_err(err)?;
        let (cx, cy) = raster.cell_size_m();
        let (bx, _) = bgrid.resolution_m();
        let mut model_card = vec![
            ("Engine".into(), "Quick (native, bp-rf): Planning fidelity".into()),
            ("Method".into(), "free-space loss + single knife-edge diffraction at the dominant obstacle of the terrain-and-buildings profile (ITU-R P.526), Earth curvature k = 4/3".into()),
            ("Product".into(), js.as_ref().map_or_else(|| product_text(&s.product), JsMap::text)),
            ("Combining".into(), "independent transmitters: powers add linearly in mW (two equal signals +3 dB); no coherent (phase) addition".into()),
            ("Band".into(), band_text(band, noise)),
            ("Excess loss".into(), s.attenuation.describe()),
            ("Terrain".into(), "Copernicus GLO-30 DSM profile".into()),
            ("Buildings".into(), format!("{n_buildings} OSM footprints rasterised at {bx:.0} m as obstacles: lowest ground under the footprint + height (no double counting with the DSM)")),
            ("Receiver".into(), format!("{}, 0 dBi isotropic, cells {cx:.0} m × {cy:.0} m", s.rx_text())),
            ("Antennas".into(), "omni; sector main lobe 12(Δ/θ3dB)² dB, 20 dB front-to-back; isotropic in elevation (no nulls overhead), so power straight above a node is overstated".into()),
            ("Not modelled".into(), "reflections, multipath and ground reflection, wall penetration (only diffraction over roofs), foliage, weather (see Excess loss)".into()),
            ("Fidelity".into(), "Planning (fast screening); indicative, not calibrated".into()),
        ];
        if js.is_some() {
            model_card.push(("Simulation".into(), "the drone-wave simulation uses terrain only (no buildings), so its J/S differs near buildings".into()));
        }
        let aoi = aoi_stats(&values, p.bbox, raster.nx, raster.ny, &mission, s.threshold_dbm);
        return Ok(finish(project, &p, s, (raster.nx, raster.ny, cx, cy), values, aoi, noise, txs.len(), model_card, warnings, t0, &progress));
    }
    if s.rx_datum != "agl" || js.is_some() {
        return Err("Sionna RT maps take a receiver height above the ground and the power products only: use the Quick engine for AMSL slices and J/S".into());
    }

    let engine = Sionna::from_env().map_err(err)?;
    let health = engine.health().await.map_err(err)?;

    // Scene: terrain over the site plus 1 km, buildings, measurement surface over the site.
    progress("scene", "building the 3D scene".into());
    let frame = scene::Frame::new(p.center);
    let scene_box = bp_geo::extent::expand_km(p.bbox, 1.0);
    let terrain_grid = scene::Grid::over(scene_box, 30.0, 400);
    let cell = s.cell_m.unwrap_or_else(|| (sw.max(sh) * 1000.0 / 200.0).max(20.0));
    let meas_grid = scene::Grid::over(p.bbox, cell, 400);
    let footprints = store.building_footprints(&project, scene_box).await.map_err(err)?;
    let dir = scenes_root().join(&project);
    let meas_name = format!("meas_{}x{}_{:.1}.ply", meas_grid.nx, meas_grid.ny, rx_h);
    let (n_buildings, meas2) = {
        let (dem, dir, meas_name) = (dem.clone(), dir.clone(), meas_name.clone());
        tauri::async_runtime::spawn_blocking(move || -> Result<(usize, String), String> {
            std::fs::create_dir_all(&dir).map_err(err)?;
            scene::surface(&dem, &frame, &terrain_grid, 0.0).write_ply(&dir.join("terrain.ply")).map_err(err)?;
            let (b, used) = scene::buildings(&dem, &frame, &footprints);
            if used > 0 {
                b.write_ply(&dir.join("buildings.ply")).map_err(err)?;
            }
            std::fs::write(dir.join("scene_lt1g.xml"), scene::scene_xml(true, used > 0)).map_err(err)?;
            std::fs::write(dir.join("scene_ge1g.xml"), scene::scene_xml(false, used > 0)).map_err(err)?;
            scene::surface(&dem, &frame, &meas_grid, rx_h).write_ply(&dir.join(&meas_name)).map_err(err)?;
            Ok((used, meas_name))
        })
        .await
        .map_err(err)??
    };

    // One solver call per (frequency, pattern) group.
    let mut groups: BTreeMap<(i64, &'static str), Vec<usize>> = BTreeMap::new();
    for (k, t) in txs.iter().enumerate() {
        groups.entry(((t.radio.freq_mhz * 1000.0).round() as i64, pattern_of(&t.radio).0)).or_default().push(k);
    }
    let cells = meas_grid.nx * meas_grid.ny;
    let mut rss = vec![f32::NAN; txs.len() * cells]; // per transmitter, per cell [dBm]
    let mut ignored = Vec::new();
    for (g, ((fkhz, pattern), members)) in groups.iter().enumerate() {
        let f_mhz = *fkhz as f64 / 1000.0;
        progress("solve", format!("ray tracing {f_mhz} MHz ({}/{}, {} radios)", g + 1, groups.len(), members.len()));
        let scene_file = if f_mhz < 1000.0 { "scene_lt1g.xml" } else { "scene_ge1g.xml" };
        let req = RadioMapRequest {
            scene: format!("{project}/{scene_file}"),
            frequency_hz: f_mhz * 1e6,
            pattern: pattern.to_string(),
            transmitters: members
                .iter()
                .map(|&k| {
                    let t = &txs[k];
                    let (x, y) = frame.enu(t.at);
                    let z = f64::from(dem.sample_extended(t.at).unwrap_or(0.0)) + t.height_agl_m;
                    let (_, pat_gain) = pattern_of(&t.radio);
                    Tx {
                        name: format!("tx{k}"),
                        position: [x, y, z],
                        yaw_deg: 90.0 - t.radio.azimuth_deg, // clockwise-from-north -> CCW-from-east
                        power_dbm: t.radio.power_dbm() + (t.radio.gain_dbi - pat_gain) + t.in_band_db,
                    }
                })
                .collect(),
            measurement_mesh: Some(format!("{project}/{meas2}")),
            solver: Solver { max_depth: s.max_depth, samples_per_tx: s.samples_per_tx, seed: s.seed, diffraction: s.diffraction },
        };
        let resp = engine.radio_map(&req).await.map_err(err)?;
        ignored.extend(resp.ignored_solver_options.iter().cloned());
        let gains = resp.gains().map_err(err)?;
        let tris = 2 * cells;
        if resp.shape != [members.len(), tris] || gains.len() != members.len() * tris {
            return Err(format!("engine returned shape {:?}, expected [{}, {tris}]", resp.shape, members.len()));
        }
        for (m, &k) in members.iter().enumerate() {
            let p_tx = req.transmitters[m].power_dbm as f32;
            for c in 0..cells {
                // Average the two triangles of the cell in linear power.
                let (a, b) = (gains[m * tris + 2 * c], gains[m * tris + 2 * c + 1]);
                let lin = (to_lin(a) + to_lin(b)) / 2.0;
                rss[k * cells + c] = if lin > 0.0 { p_tx + 10.0 * lin.log10() } else { f32::NAN };
            }
        }
    }

    // The user's excess loss (VIEW-008), applied as in the Quick model: flat + per km of path.
    if !s.attenuation.is_zero() {
        let centres = bp_rf::Raster { bbox: meas_grid.bbox, nx: meas_grid.nx, ny: meas_grid.ny };
        for (k, t) in txs.iter().enumerate() {
            for c in 0..cells {
                let d = bp_rf::distance_m(t.at, centres.centre(c % centres.nx, c / centres.nx)).max(1.0);
                rss[k * cells + c] -= s.attenuation.loss_db(d) as f32;
            }
        }
    }

    progress("combine", "combining radios".into());
    let values = combine(&rss, &txs, cells, &s.product, noise);

    let below = txs.iter().any(|t| t.radio.freq_mhz < 1000.0);
    ignored.sort();
    ignored.dedup();
    if !ignored.is_empty() {
        warnings.push(format!("solver options not supported by this Sionna version: {}", ignored.join(", ")));
    }
    let (cx, cy) = meas_grid.cell_size_m();
    let model_card = vec![
        ("Engine".into(), format!("Sionna RT {} (Mitsuba {}, Dr.Jit {})", health.sionna_rt, health.mitsuba, health.drjit)),
        ("Backend".into(), format!("{} ({})", health.backend.to_uppercase(), health.variant)),
        ("Method".into(), format!("ray-traced radio map, max depth {}, {} rays per transmitter, diffraction {}, seed {}",
            s.max_depth, s.samples_per_tx, if s.diffraction { "on" } else { "off" }, s.seed)),
        ("Combining".into(), "paths of one transmitter summed incoherently (mean coverage, no fading); transmitters add linearly in mW".into()),
        ("Product".into(), product_text(&s.product)),
        ("Band".into(), band_text(s.band_mhz, noise)),
        ("Terrain".into(), "Copernicus GLO-30 DSM, 30 m mesh (includes smoothed buildings and trees)".into()),
        ("Buildings".into(), format!("{n_buildings} OSM footprints extruded to tagged, edited or estimated heights")),
        ("Excess loss".into(), s.attenuation.describe()),
        ("Materials".into(), if below {
            "below 1 GHz: ITU-R P.527 medium dry ground (εr 15, σ 0.001 S/m), generic concrete (εr 5.3, σ 0.02 S/m); from 1 GHz: ITU-R P.2040".into()
        } else { "ITU-R P.2040 medium dry ground and concrete".into() }),
        ("Receiver".into(), format!("{rx_h} m above terrain, 0 dBi isotropic, cells {cx:.0} m × {cy:.0} m")),
        ("Antennas".into(), "omni: isotropic + gain; sector: TR 38.901 element (65°, ~8 dBi) + gain difference".into()),
        ("Frame".into(), "local ENU at the site centre; scale error < 0.1 % over 25 km".into()),
        ("Empty cells".into(), "cells no ray reached are shown transparent and counted as 'no path found': raise rays or depth to fill them".into()),
        ("Not modelled".into(), "foliage volume loss, weather, polarisation mismatch".into()),
        ("Fidelity".into(), "Engineering (ray tracing); indicative, not calibrated against measurements".into()),
    ];
    let aoi = aoi_stats(&values, p.bbox, meas_grid.nx, meas_grid.ny, &mission, s.threshold_dbm);
    Ok(finish(project, &p, s, (meas_grid.nx, meas_grid.ny, cx, cy), values, aoi, noise, txs.len(), model_card, warnings, t0, &progress))
}

#[allow(clippy::too_many_arguments)]
fn finish(
    project: String,
    p: &bp_store::Project,
    s: &CoverageSettings,
    (nx, ny, cx, cy): (usize, usize, f64, f64),
    values: Vec<f32>,
    aoi: Vec<AoiStats>,
    noise_dbm: f64,
    transmitters: usize,
    model_card: Vec<(String, String)>,
    warnings: Vec<String>,
    t0: std::time::Instant,
    progress: &impl Fn(&str, String),
) -> CoverageResult {
    let stats = stats(&values, s.threshold_dbm);
    let image_png_b64 = b64(&render(&values, nx, ny, s.threshold_dbm));
    let result = CoverageResult {
        project,
        key: s.key.clone(),
        product: s.product.clone(),
        bounds: p.bbox,
        nx,
        ny,
        cell_m: (cx, cy),
        values,
        threshold_dbm: s.threshold_dbm,
        unit: if matches!(s.product.as_str(), "sinr" | "js") { "dB".into() } else { "dBm".into() },
        stats,
        aoi,
        noise_dbm,
        transmitters,
        model_card,
        warnings,
        timing_s: t0.elapsed().as_secs_f64(),
        image_png_b64,
        ground_m: None,
    };
    progress("done", format!("done in {:.1} s", result.timing_s));
    result
}

// ------------------------------------------------------------------ placement preview

#[derive(Serialize)]
pub struct Preview {
    pub product: String,
    pub bounds: BBox,
    /// Fraction of the site at or above the threshold from this node alone.
    pub above: f64,
    pub image_png_b64: String,
}

/// Quick-model footprint of a node of type `archetype` placed at a point, for the placement
/// preview (coarse raster; comms coverage if the node has comms radios, else jamming).
#[tauri::command]
pub async fn preview_node(
    state: tauri::State<'_, AppState>,
    project: String,
    archetype: String,
    lon: f64,
    lat: f64,
    threshold_dbm: f64,
    rx_height_m: f64,
) -> Result<Preview, String> {
    let store = state.store().await?;
    let p = store.get_project(&project).await.map_err(err)?.ok_or("no such project")?;
    let dem = state.dem(&project).await?.ok_or("terrain not loaded")?;
    let mut spec = bp_world::archetype(&archetype).ok_or_else(|| format!("unknown archetype {archetype}"))?;
    let comms = spec.radios.iter().any(|r| r.enabled && r.function == Function::Comms);
    let at = LonLat { lon, lat };
    spec.mount_m = mount_at(store, &project, spec.platform, at).await?;
    let txs: Vec<TxRadio> = spec
        .radios
        .iter()
        .filter(|r| r.enabled && (r.function == Function::Comms) == comms)
        .map(|r| TxRadio { radio: r.clone(), at, height_agl_m: spec.antenna_agl_m(), in_band_db: 0.0 })
        .collect();
    let (bgrid, _) = building_raster(store, &state.buildings, &dem, &project, p.bbox).await?;
    let raster = bp_rf::Raster::over(p.bbox, 1.0, 110); // ~110 cells a side: fast
    let cells = raster.nx * raster.ny;
    let rx_h = rx_height_m;
    let product = if comms { "rss" } else { "jamming" };
    let values = tauri::async_runtime::spawn_blocking(move || {
        let rss = quick_rasters(bp_rf::Surface::with_buildings(&dem, &bgrid), &raster, bp_rf::RxHeight::Agl(rx_h), &txs);
        combine(&rss, &txs, cells, product, -100.0)
    })
    .await
    .map_err(err)?;
    Ok(Preview {
        product: if comms { "comms".into() } else { "jamming".into() },
        bounds: p.bbox,
        above: stats(&values, threshold_dbm).above,
        image_png_b64: b64(&render(&values, raster.nx, raster.ny, threshold_dbm)),
    })
}

// ------------------------------------------------------------------ vertical cross-section

/// A vertical "curtain" of a coverage product along a line: distance × height above mean sea
/// level. Rows run from the top level down, so the image reads like a profile drawing.
#[derive(Debug, Clone, Serialize)]
pub struct CrossSection {
    pub product: String,
    pub unit: String,
    pub threshold_dbm: f64,
    pub a: LonLat,
    pub b: LonLat,
    pub length_m: f64,
    /// Columns along the line and levels (rows) in height.
    pub nx: usize,
    pub ny: usize,
    /// Height of the lowest and highest level [m AMSL] and the step between levels [m].
    pub z_min_m: f64,
    pub z_max_m: f64,
    pub dz_m: f64,
    /// Surface (terrain or roof) under each column [m AMSL].
    pub ground_m: Vec<f64>,
    /// Row-major from the top level; null below the surface or where nothing arrives.
    pub values: Vec<Option<f32>>,
    pub image_png_b64: String,
    pub model_card: Vec<(String, String)>,
    pub warnings: Vec<String>,
    pub timing_s: f64,
}

/// Most columns along a cross-section, and most levels in height.
const SECTION_MAX_COLUMNS: usize = 300;
const SECTION_MAX_LEVELS: usize = 400;

/// The levels [m AMSL] of a cross-section over a surface from `lo` to `hi` [m AMSL], `above_m`
/// above its highest point, in steps of `dz` (widened if that would exceed the level cap).
fn section_levels(lo: f64, hi: f64, above_m: f64, dz: f64) -> (Vec<f64>, f64) {
    let z0 = (lo / dz).floor() * dz;
    let top = hi + above_m;
    let mut dz = dz;
    while ((top - z0) / dz).ceil() as usize + 1 > SECTION_MAX_LEVELS {
        dz *= 2.0;
    }
    let n = ((top - z0) / dz).ceil() as usize + 1;
    ((0..n).map(|k| z0 + k as f64 * dz).collect(), dz)
}

/// The cross-section's values: per transmitter, one [`bp_rf::loss_levels`] call per column gives
/// every level from one profile sampling, so a curtain costs about as much as `columns` paths.
#[allow(clippy::too_many_arguments)]
fn section_values(surf: bp_rf::Surface, txs: &[TxRadio], cols: &[LonLat], ground: &[f64], levels: &[f64], product: &str, noise: f64, js: Option<&JsMap>) -> Vec<f32> {
    use rayon::prelude::*;
    let (nx, ny) = (cols.len(), levels.len());
    let cells = nx * ny;
    // rss[k * cells + row * nx + col], rows from the top level.
    let mut rss = vec![f32::NAN; txs.len() * cells];
    for (k, t) in txs.iter().enumerate() {
        let e = emitter(t);
        let columns: Vec<Vec<f64>> = cols
            .par_iter()
            .map(|&p| {
                let pattern = bp_rf::pattern_loss_db(e.beam, bp_rf::bearing_deg(e.at, p));
                bp_rf::loss_levels(surf, e.at, e.height_agl_m, p, levels, e.freq_mhz).into_iter().map(|l| e.eirp_dbm - l - pattern).collect()
            })
            .collect();
        for (col, values) in columns.iter().enumerate() {
            for (lvl, v) in values.iter().enumerate() {
                if levels[lvl] >= ground[col] {
                    rss[k * cells + (ny - 1 - lvl) * nx + col] = *v as f32;
                }
            }
        }
    }
    let mut values = combine(&rss, txs, cells, product, noise);
    if let Some(js) = js {
        for (col, &p) in cols.iter().enumerate() {
            for (lvl, s) in js.wanted_levels(surf, p, levels).into_iter().enumerate() {
                values[(ny - 1 - lvl) * nx + col] -= s as f32;
            }
        }
    }
    values
}

/// Coverage along the line from `a` to `b` at every height from the lowest surface up to
/// `above_m` (default 500 m) over the highest, in steps of `dz_m` (default 10 m). Same product,
/// band, nodes and excess loss as the map; Quick model only. Scrolling through heights needs no
/// recomputation: every level is returned.
#[tauri::command]
pub async fn cross_section(
    state: tauri::State<'_, AppState>,
    project: String,
    settings: CoverageSettings,
    a: LonLat,
    b: LonLat,
    above_m: Option<f64>,
    dz_m: Option<f64>,
) -> Result<CrossSection, String> {
    let t0 = std::time::Instant::now();
    let store = state.store().await?;
    let dem = state.dem(&project).await?.ok_or("the terrain (DEM) is not loaded yet")?;
    let (above_m, dz) = (above_m.unwrap_or(500.0), dz_m.unwrap_or(10.0));
    if !(10.0..=2000.0).contains(&above_m) || !(1.0..=100.0).contains(&dz) {
        return Err("the cross-section reaches 10 to 2000 m above the highest ground, in steps of 1 to 100 m".into());
    }
    let length_m = bp_rf::distance_m(a, b);
    if length_m < 50.0 {
        return Err("draw a longer line (at least 50 m)".into());
    }
    let Prepared { p, txs, warnings, noise, band, js } = prepare(store, &project, &settings).await?;
    let (bgrid, _) = building_raster(store, &state.buildings, &dem, &project, p.bbox).await?;
    let nx = ((length_m / 20.0).round() as usize).clamp(2, SECTION_MAX_COLUMNS);
    let cols: Vec<LonLat> = (0..nx)
        .map(|i| {
            let t = (i as f64 + 0.5) / nx as f64;
            LonLat { lon: a.lon + (b.lon - a.lon) * t, lat: a.lat + (b.lat - a.lat) * t }
        })
        .collect();
    let excess = settings.attenuation;
    let product = if js.is_some() { "jamming".to_string() } else { settings.product.clone() };
    let threshold = settings.threshold_dbm;
    let (ground, levels, dz, values) = tauri::async_runtime::spawn_blocking(move || {
        let surf = bp_rf::Surface::with_buildings(&dem, &bgrid).with_excess(excess);
        let ground: Vec<f64> = cols.iter().map(|&c| surf.top(c)).collect();
        let lo = ground.iter().copied().fold(f64::INFINITY, f64::min);
        let hi = ground.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let (levels, dz) = section_levels(lo, hi, above_m, dz);
        let values = section_values(surf, &txs, &cols, &ground, &levels, &product, noise, js.as_ref());
        (ground, levels, dz, values)
    })
    .await
    .map_err(err)?;
    let ny = levels.len();
    let js_text = prepare_js_text(&settings)?;
    Ok(CrossSection {
        product: settings.product.clone(),
        unit: if matches!(settings.product.as_str(), "sinr" | "js") { "dB".into() } else { "dBm".into() },
        threshold_dbm: threshold,
        a,
        b,
        length_m,
        nx,
        ny,
        z_min_m: levels[0],
        z_max_m: levels[ny - 1],
        dz_m: dz,
        image_png_b64: b64(&render(&values, nx, ny, threshold)),
        values: values.into_iter().map(|v| v.is_finite().then_some(v)).collect(),
        ground_m: ground,
        model_card: vec![
            ("Engine".into(), "Quick (native, bp-rf): the map's model, evaluated in a vertical plane".into()),
            ("Product".into(), js_text.unwrap_or_else(|| product_text(&settings.product))),
            ("Band".into(), band_text(band, noise)),
            ("Excess loss".into(), settings.attenuation.describe()),
            ("Section".into(), format!("{length_m:.0} m in {nx} columns; heights above mean sea level (EGM2008) in {dz} m steps; below the terrain or a roof is ground")),
            ("Antennas".into(), "isotropic in elevation: power straight above a node is overstated".into()),
        ],
        warnings,
        timing_s: t0.elapsed().as_secs_f64(),
    })
}

/// The J/S product description for a settings block, without touching the store.
fn prepare_js_text(s: &CoverageSettings) -> Result<Option<String>, String> {
    match (&s.product[..], &s.js_link) {
        ("js", Some(j)) => {
            let (profile, link) = js_drone_link(j)?;
            Ok(Some(JsMap { profile, link, launch: j.launch, operator_agl_m: j.operator_agl_m }.text()))
        }
        _ => Ok(None),
    }
}

/// Coverage value [dBm] under a point, from the last computed raster.
#[tauri::command]
pub async fn coverage_at(state: tauri::State<'_, AppState>, project: String, key: Option<String>, lon: f64, lat: f64) -> Result<Option<f32>, String> {
    let guard = state.rf.lock().await;
    let Some(r) = guard.get(&key.unwrap_or_default()).filter(|r| r.project == project) else { return Ok(None) };
    let b = r.bounds;
    if !(b.west..b.east).contains(&lon) || !(b.south..b.north).contains(&lat) {
        return Ok(None);
    }
    let i = (((lon - b.west) / (b.east - b.west)) * r.nx as f64) as usize;
    let j = (((b.north - lat) / (b.north - b.south)) * r.ny as f64) as usize;
    Ok(r.values.get(j.min(r.ny - 1) * r.nx + i.min(r.nx - 1)).copied().filter(|v| v.is_finite()))
}

fn to_lin(db: f32) -> f32 {
    if db <= -299.0 { 0.0 } else { 10f32.powf(db / 10.0) }
}

fn stats(values: &[f32], threshold: f64) -> Stats {
    let n = values.len().max(1) as f64;
    let frac = |t: f64| values.iter().filter(|v| v.is_finite() && f64::from(**v) >= t).count() as f64 / n;
    let finite = values.iter().copied().filter(|v| v.is_finite());
    Stats {
        cells: values.len(),
        above: frac(threshold),
        above_minus10: frac(threshold - 10.0),
        above_plus10: frac(threshold + 10.0),
        no_path: values.iter().filter(|v| !v.is_finite()).count() as f64 / n,
        min_dbm: finite.clone().fold(f32::INFINITY, f32::min),
        max_dbm: finite.fold(f32::NEG_INFINITY, f32::max),
    }
}

/// Colour ramp over threshold ± 30 dB; transparent below threshold − 30 dB and where empty.
pub const RAMP: [[u8; 3]; 6] = [[49, 54, 149], [69, 117, 180], [116, 173, 209], [254, 224, 144], [244, 109, 67], [165, 0, 38]];

fn render(values: &[f32], nx: usize, ny: usize, threshold: f64) -> Vec<u8> {
    let lo = threshold as f32 - 30.0;
    let span = 60.0f32;
    let mut rgba = Vec::with_capacity(nx * ny * 4);
    for &v in values {
        if !v.is_finite() || v < lo {
            rgba.extend([0, 0, 0, 0]);
            continue;
        }
        let t = ((v - lo) / span).clamp(0.0, 1.0) * (RAMP.len() - 1) as f32;
        let (k, f) = (t.floor() as usize, t.fract());
        let (a, b) = (RAMP[k], RAMP[(k + 1).min(RAMP.len() - 1)]);
        let mix = |i: usize| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * f) as u8;
        rgba.extend([mix(0), mix(1), mix(2), 210]);
    }
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, nx as u32, ny as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut w = enc.write_header().expect("PNG header");
    w.write_image_data(&rgba).expect("PNG data");
    w.finish().expect("PNG finish");
    out
}

fn b64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (u32::from(c[0]) << 16) | (u32::from(*c.get(1).unwrap_or(&0)) << 8) | u32::from(*c.get(2).unwrap_or(&0));
        s.push(T[(n >> 18) as usize & 63] as char);
        s.push(T[(n >> 12) as usize & 63] as char);
        s.push(if c.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        s.push(if c.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A curtain column equals the map at the same point and level, for every product path.
    #[test]
    fn cross_section_matches_raster() {
        let g = bp_terrain::Grid {
            west: -0.01, north: 51.03, dlon: 0.0005, dlat: 0.0005, nx: 60, ny: 80,
            data: (0..4800).map(|c| (30.0 + 60.0 * ((c / 60) as f32 / 9.0).sin().max(0.0)) as f32).collect(),
        };
        let dem = bp_terrain::Dem { source: "hills".into(), grids: vec![g] };
        let surf = bp_rf::Surface::terrain(&dem).with_excess(bp_rf::Excess { flat_db: 2.0, db_per_km: 0.5 });
        let node = bp_world::archetype("jammer-omni-4band").unwrap();
        let txs: Vec<TxRadio> = node.radios[..2]
            .iter()
            .enumerate()
            .map(|(k, r)| TxRadio { radio: r.clone(), at: LonLat { lon: 0.002 * k as f64, lat: 51.0 }, height_agl_m: 6.0, in_band_db: 0.0 })
            .collect();
        let raster = bp_rf::Raster::over(BBox { west: -0.008, south: 50.995, east: 0.018, north: 51.025 }, 150.0, 30);
        let z = 120.0;
        let rss = quick_rasters(surf, &raster, bp_rf::RxHeight::Amsl(z), &txs);
        let map = combine(&rss, &txs, raster.nx * raster.ny, "jamming", -100.0);
        for c in [3, raster.nx * raster.ny / 2, raster.nx * raster.ny - 5] {
            let p = raster.centre(c % raster.nx, c / raster.nx);
            let col = section_values(surf, &txs, &[p], &[surf.top(p)], &[z - 10.0, z], "jamming", -100.0, None);
            // Rows run from the top level: row 0 is z.
            let (a, b) = (col[0], map[c]);
            assert!(a.is_nan() && b.is_nan() || (a - b).abs() < 1e-3, "cell {c}: section {a} against map {b}");
        }
        let (levels, dz) = section_levels(12.0, 95.0, 500.0, 10.0);
        assert_eq!((levels[0], dz), (10.0, 10.0));
        assert!(*levels.last().unwrap() >= 595.0);
        let (wide, dz) = section_levels(0.0, 3000.0, 2000.0, 1.0);
        assert!(wide.len() <= SECTION_MAX_LEVELS && dz > 1.0);
    }

    /// J/S on flat ground with clear line of sight is the free-space difference: jammer EIRP
    /// (in the link's channel) − FSPL to the drone, minus operator EIRP − FSPL to the drone.
    #[test]
    fn js_map_matches_free_space() {
        let dem = bp_terrain::Dem::default();
        let surf = bp_rf::Surface::terrain(&dem);
        let jam_at = LonLat { lon: 0.0, lat: 51.0 };
        let launch = LonLat { lon: 0.02, lat: 51.0 };
        let node = bp_world::archetype("jammer-omni-4band").unwrap();
        let spot = node.radios[0].clone(); // 868 MHz, 2 MHz wide
        assert_eq!(spot.freq_mhz, 868.0);
        let j = JsLink { launch, operator_agl_m: 2.0, profile: "fpv-a0".into(), role: bp_sim::LinkRole::Command };
        let (profile, link) = js_drone_link(&j).unwrap();
        let in_band_db = 10.0 * (link.bandwidth_mhz / spot.bandwidth_mhz).log10(); // 0.5 of 2 MHz: −6 dB
        let txs = vec![TxRadio { radio: spot.clone(), at: jam_at, height_agl_m: node.antenna_agl_m(), in_band_db }];
        let js = JsMap { profile, link: link.clone(), launch, operator_agl_m: 2.0 };
        let raster = bp_rf::Raster::over(BBox { west: -0.005, south: 50.995, east: 0.025, north: 51.005 }, 100.0, 40);
        let rx = bp_rf::RxHeight::Agl(50.0);
        let cells = raster.nx * raster.ny;
        let mut values = combine(&quick_rasters(surf, &raster, rx, &txs), &txs, cells, "jamming", -100.0);
        for (v, s) in values.iter_mut().zip(js.wanted(surf, &raster, rx)) {
            *v -= s;
        }
        for c in [0, cells / 3, cells / 2, cells - 1] {
            let p = raster.centre(c % raster.nx, c / raster.nx);
            let j_dbm = spot.power_dbm() + spot.gain_dbi + in_band_db - bp_rf::fspl_db(868.0, bp_rf::distance_m(jam_at, p).max(1.0) / 1000.0);
            let s_dbm = link.power_dbm - bp_rf::fspl_db(link.freq_mhz, bp_rf::distance_m(launch, p).max(1.0) / 1000.0);
            assert!((f64::from(values[c]) - (j_dbm - s_dbm)).abs() < 0.01, "cell {c}: {} against {}", values[c], j_dbm - s_dbm);
        }
        // Breaking J/S from the link model: GNSS 43 − 10, hopping 15 − 5, fixed channel 0 − 5.
        let by = |id: &str, role| link_breaking_js_db(&js_drone_link(&JsLink { launch, operator_agl_m: 2.0, profile: id.into(), role }).unwrap().1);
        assert_eq!(by("fw-a2", bp_sim::LinkRole::Gnss), Some(33.0));
        assert_eq!(by("fpv-a1", bp_sim::LinkRole::Command), Some(10.0));
        assert_eq!(by("fpv-a0", bp_sim::LinkRole::Command), Some(-5.0));
        assert!(js_drone_link(&JsLink { launch, operator_agl_m: 2.0, profile: "fpv-a0".into(), role: bp_sim::LinkRole::Video }).is_err());
    }

    /// End to end against the live engine and the dev database (opt-in):
    ///   BP_RF_PROJECT=<project id> cargo test -p bp-app -- --ignored --nocapture coverage_e2e
    #[tokio::test]
    #[ignore]
    async fn coverage_e2e() {
        let project = std::env::var("BP_RF_PROJECT").expect("set BP_RF_PROJECT");
        let store = bp_store::Store::connect(&bp_store::database_url()).await.unwrap();
        let p = store.get_project(&project).await.unwrap().unwrap();
        let dem = std::sync::Arc::new(store.load_dem(&project).await.unwrap().expect("DEM"));
        let spec = serde_json::to_value(bp_world::archetype("relay-uhf").unwrap()).unwrap();
        let node = store.create_node(&project, "e2e", Some("relay-uhf"), p.center, &spec).await.unwrap();
        let settings = CoverageSettings {
            engine: std::env::var("BP_RF_ENGINE").unwrap_or_else(|_| "sionna".into()),
            product: "rss".into(), rx_height_m: 1.5, cell_m: None,
            threshold_dbm: -90.0, max_depth: 2, diffraction: true, seed: 1, band_mhz: None, overrides: vec![], key: None,
            rx_datum: "agl".into(), attenuation: Default::default(), js_link: None,
            samples_per_tx: std::env::var("BP_RF_SAMPLES").ok().and_then(|v| v.parse().ok()).unwrap_or(200_000),
        };
        let cache = tokio::sync::Mutex::new(None);
        let r = coverage(&store, &dem, &cache, &project, &settings, |st, m| eprintln!("[{st}] {m}")).await;
        store.delete_node(&node.id).await.unwrap();
        let r = r.unwrap();
        eprintln!("{}x{} cells, {} tx, {:.1} s, stats {:?}, warnings {:?}", r.nx, r.ny, r.transmitters, r.timing_s, r.stats, r.warnings);
        assert!(r.stats.above > 0.0, "nothing covered");
    }
}
