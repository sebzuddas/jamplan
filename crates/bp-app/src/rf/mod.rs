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
use bp_world::{Function, Node, Pattern, Radio};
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

async fn check_inside(state: &AppState, project: &str, at: LonLat) -> Result<(), String> {
    if state.store().await?.inside_site(project, at).await.map_err(err)? {
        Ok(())
    } else {
        Err("RF nodes must be placed inside the site extent".into())
    }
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
    let spec = bp_world::archetype(&archetype).ok_or_else(|| format!("unknown archetype {archetype}"))?;
    let store = state.store().await?;
    let n = store.list_nodes(&project).await.map_err(err)?.len() + 1;
    let name = format!("Node {n}");
    let value = serde_json::to_value(&spec).map_err(err)?;
    Ok(view(store.create_node(&project, &name, Some(&archetype), at, &value).await.map_err(err)?))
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
    check_inside(&state, &project, LonLat { lon, lat }).await?;
    Ok(view(store.update_node(&id, None, None, Some(LonLat { lon, lat })).await.map_err(err)?))
}

#[tauri::command]
pub async fn delete_node(state: tauri::State<'_, AppState>, id: String) -> Result<(), String> {
    state.store().await?.delete_node(&id).await.map_err(err)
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
    /// `comms` (best server over comms radios), `jamming` (summed jammer power) or `radio`.
    pub product: String,
    /// For `radio`: node id and radio index.
    pub node: Option<String>,
    pub radio: Option<usize>,
    pub rx_height_m: f64,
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
    pub stats: Stats,
    pub transmitters: usize,
    pub model_card: Vec<(String, String)>,
    pub warnings: Vec<String>,
    pub timing_s: f64,
    /// PNG of the coverage raster, base64.
    pub image_png_b64: String,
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
    let result = coverage(store, &dem, &project, &settings, |stage, msg| emit(&app, stage, msg)).await?;
    state.rf.lock().await.insert(settings.key.clone().unwrap_or_default(), result.clone());
    Ok(result)
}

/// Enabled radios of the stored nodes that the product asks for.
fn select_radios(nodes: &[RfNode], s: &CoverageSettings) -> Result<(Vec<TxRadio>, Vec<String>), String> {
    let mut txs = Vec::new();
    let mut warnings = Vec::new();
    for n in nodes {
        let spec: Node = serde_json::from_value(n.spec.clone()).map_err(|e| format!("{}: {e}", n.name))?;
        let at = s.overrides.iter().find(|o| o.node == n.id).map_or(n.position, |o| LonLat { lon: o.lon, lat: o.lat });
        for (i, r) in spec.radios.iter().enumerate() {
            if let Some((lo, hi)) = s.band_mhz
                && bp_world::overlap_mhz((lo + hi) / 2.0, hi - lo, r.freq_mhz, r.bandwidth_mhz) <= 0.0
            {
                continue;
            }
            let wanted = match s.product.as_str() {
                "comms" => r.function == Function::Comms,
                "jamming" => r.function == Function::Jam,
                "radio" => s.node.as_deref() == Some(n.id.as_str()) && s.radio == Some(i),
                other => return Err(format!("unknown product {other}")),
            };
            if wanted && r.enabled {
                if s.engine == "sionna"
                    && let Pattern::Sector { beamwidth_deg } = r.pattern
                    && (beamwidth_deg - 65.0).abs() > 5.0
                {
                    warnings.push(format!("{} / {}: sector modelled with Sionna's 65° TR 38.901 element, not {beamwidth_deg}°", n.name, r.name));
                }
                txs.push(TxRadio { radio: r.clone(), at, height_agl_m: spec.height_agl_m });
            }
        }
    }
    if txs.is_empty() {
        return Err(match s.product.as_str() {
            "comms" => "no enabled comms radios in this band".into(),
            "jamming" => "no enabled jamming radios in this band".into(),
            _ => "that radio is not enabled".into(),
        });
    }
    Ok((txs, warnings))
}

fn emitter(t: &TxRadio) -> bp_rf::Emitter {
    bp_rf::Emitter {
        at: t.at,
        height_agl_m: t.height_agl_m,
        freq_mhz: t.radio.freq_mhz,
        eirp_dbm: t.radio.power_dbm() + t.radio.gain_dbi,
        beam: match t.radio.pattern {
            Pattern::Omni => bp_rf::Beam::Omni,
            Pattern::Sector { beamwidth_deg } => bp_rf::Beam::Sector { beamwidth_deg, azimuth_deg: t.radio.azimuth_deg },
        },
    }
}

/// Combine per-transmitter rasters: best server, or summed power for jamming.
fn combine(rss: &[f32], n_tx: usize, cells: usize, jam: bool) -> Vec<f32> {
    (0..cells)
        .map(|c| {
            let it = (0..n_tx).map(|k| rss[k * cells + c]).filter(|x| x.is_finite());
            if jam {
                let mw: f32 = it.map(|d| 10f32.powf(d / 10.0)).sum();
                if mw > 0.0 { 10.0 * mw.log10() } else { f32::NAN }
            } else {
                it.fold(f32::NAN, f32::max)
            }
        })
        .collect()
}

fn product_text(p: &str) -> String {
    match p {
        "comms" => "best-server received power over comms radios",
        "jamming" => "total received jamming power",
        _ => "received power of one radio",
    }
    .into()
}

/// Quick model over a raster, in parallel. Pure CPU; call from a blocking task.
fn quick_rasters(dem: &bp_terrain::Dem, raster: &bp_rf::Raster, rx_h: f64, txs: &[TxRadio]) -> Vec<f32> {
    txs.iter().flat_map(|t| bp_rf::received(dem, raster, rx_h, &emitter(t))).collect()
}

/// The coverage pipeline, independent of Tauri (headless use and tests).
pub async fn coverage(
    store: &bp_store::Store,
    dem: &std::sync::Arc<bp_terrain::Dem>,
    project: &str,
    s: &CoverageSettings,
    progress: impl Fn(&str, String),
) -> Result<CoverageResult, String> {
    let t0 = std::time::Instant::now();
    let project = project.to_owned();
    if !(0.0..=500.0).contains(&s.rx_height_m) {
        return Err(format!("receiver height {} m must be between 0 and 500 m", s.rx_height_m));
    }
    let p = store.get_project(&project).await.map_err(err)?.ok_or("no such project")?;
    let nodes = store.list_nodes(&project).await.map_err(err)?;
    let (txs, mut warnings) = select_radios(&nodes, s)?;
    let (sw, sh) = bp_geo::extent::bbox_size_km(p.bbox);
    let rx_h = s.rx_height_m;

    if s.engine == "quick" {
        progress("solve", format!("quick model, {} radios", txs.len()));
        let cell = s.cell_m.unwrap_or_else(|| (sw.max(sh) * 1000.0 / 250.0).max(20.0));
        let raster = bp_rf::Raster::over(p.bbox, cell, 400);
        let cells = raster.nx * raster.ny;
        let (dem2, txs2) = (dem.clone(), txs.clone());
        let rss = tauri::async_runtime::spawn_blocking(move || quick_rasters(&dem2, &raster, rx_h, &txs2)).await.map_err(err)?;
        let values = combine(&rss, txs.len(), cells, s.product == "jamming");
        let (cx, cy) = raster.cell_size_m();
        let model_card = vec![
            ("Engine".into(), "Quick (native, bp-rf): Planning fidelity".into()),
            ("Method".into(), "free-space loss + single knife-edge diffraction at the dominant terrain obstacle (ITU-R P.526), Earth curvature k = 4/3".into()),
            ("Product".into(), product_text(&s.product)),
            ("Terrain".into(), "Copernicus GLO-30 DSM profile, up to 64 samples per path".into()),
            ("Buildings".into(), "not modelled separately (only as smoothed in the DSM); use Sionna RT for buildings".into()),
            ("Receiver".into(), format!("{rx_h} m above terrain, 0 dBi isotropic, cells {cx:.0} m × {cy:.0} m")),
            ("Antennas".into(), "omni; sector main lobe 12(Δ/θ3dB)² dB, 20 dB front-to-back".into()),
            ("Not modelled".into(), "reflections, multipath, buildings as obstacles, foliage, weather, interference and SINR".into()),
            ("Fidelity".into(), "Planning (fast screening); indicative, not calibrated".into()),
        ];
        return Ok(finish(project, &p, s, (raster.nx, raster.ny, cx, cy), values, txs.len(), model_card, warnings, t0, &progress));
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
                        power_dbm: t.radio.power_dbm() + (t.radio.gain_dbi - pat_gain),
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

    progress("combine", "combining radios".into());
    let values = combine(&rss, txs.len(), cells, s.product == "jamming");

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
        ("Combining".into(), "path powers summed incoherently (mean coverage, no multipath fading)".into()),
        ("Product".into(), product_text(&s.product)),
        ("Terrain".into(), "Copernicus GLO-30 DSM, 30 m mesh (includes smoothed buildings and trees)".into()),
        ("Buildings".into(), format!("{n_buildings} OSM footprints extruded to tagged, edited or estimated heights")),
        ("Materials".into(), if below {
            "below 1 GHz: ITU-R P.527 medium dry ground (εr 15, σ 0.001 S/m), generic concrete (εr 5.3, σ 0.02 S/m); from 1 GHz: ITU-R P.2040".into()
        } else { "ITU-R P.2040 medium dry ground and concrete".into() }),
        ("Receiver".into(), format!("{rx_h} m above terrain, 0 dBi isotropic, cells {cx:.0} m × {cy:.0} m")),
        ("Antennas".into(), "omni: isotropic + gain; sector: TR 38.901 element (65°, ~8 dBi) + gain difference".into()),
        ("Frame".into(), "local ENU at the site centre; scale error < 0.1 % over 25 km".into()),
        ("Empty cells".into(), "cells no ray reached are shown transparent and counted as 'no path found': raise rays or depth to fill them".into()),
        ("Not modelled".into(), "foliage volume loss, weather, interference and SINR (next), polarisation mismatch".into()),
        ("Fidelity".into(), "Engineering (ray tracing); indicative, not calibrated against measurements".into()),
    ];
    Ok(finish(project, &p, s, (meas_grid.nx, meas_grid.ny, cx, cy), values, txs.len(), model_card, warnings, t0, &progress))
}

#[allow(clippy::too_many_arguments)]
fn finish(
    project: String,
    p: &bp_store::Project,
    s: &CoverageSettings,
    (nx, ny, cx, cy): (usize, usize, f64, f64),
    values: Vec<f32>,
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
        stats,
        transmitters,
        model_card,
        warnings,
        timing_s: t0.elapsed().as_secs_f64(),
        image_png_b64,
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
    let spec = bp_world::archetype(&archetype).ok_or_else(|| format!("unknown archetype {archetype}"))?;
    let comms = spec.radios.iter().any(|r| r.enabled && r.function == Function::Comms);
    let at = LonLat { lon, lat };
    let txs: Vec<TxRadio> = spec
        .radios
        .iter()
        .filter(|r| r.enabled && (r.function == Function::Comms) == comms)
        .map(|r| TxRadio { radio: r.clone(), at, height_agl_m: spec.height_agl_m })
        .collect();
    let raster = bp_rf::Raster::over(p.bbox, 1.0, 110); // ~110 cells a side: fast
    let cells = raster.nx * raster.ny;
    let rx_h = rx_height_m;
    let values = tauri::async_runtime::spawn_blocking(move || {
        let rss = quick_rasters(&dem, &raster, rx_h, &txs);
        combine(&rss, txs.len(), cells, !comms)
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
            product: "comms".into(), node: None, radio: None, rx_height_m: 1.5, cell_m: None,
            threshold_dbm: -90.0, max_depth: 2, diffraction: true, seed: 1, band_mhz: None, overrides: vec![], key: None,
            samples_per_tx: std::env::var("BP_RF_SAMPLES").ok().and_then(|v| v.parse().ok()).unwrap_or(200_000),
        };
        let r = coverage(&store, &dem, &project, &settings, |st, m| eprintln!("[{st}] {m}")).await;
        store.delete_node(&node.id).await.unwrap();
        let r = r.unwrap();
        eprintln!("{}x{} cells, {} tx, {:.1} s, stats {:?}, warnings {:?}", r.nx, r.ny, r.transmitters, r.timing_s, r.stats, r.warnings);
        assert!(r.stats.above > 0.0, "nothing covered");
    }
}
