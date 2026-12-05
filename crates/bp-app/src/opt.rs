//! Placement optimisation runs (OPT-014 to OPT-016): set up the problem from the project's areas
//! of interest and keep-out zones, run the particle swarm on a blocking thread, record every
//! iteration in the store (TimescaleDB hypertable) and report progress as `opt_progress` events.
//! Results are read back from the store (SIM-013).

use crate::state::{AppState, Running, err, idle};
use bp_geo::LonLat;
use bp_opt::{Area, Geom, Objective, Optimiser, Polygon, PowerSource, Problem, Pso, Site, WeightedCoverage};
use bp_store::{OptIteration, RunSummary};
use bp_world::Pattern;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{AppHandle, Emitter};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OptSettings {
    /// Node archetype placed at every site.
    pub archetype: String,
    /// Index of the archetype's radio whose coverage is optimised (one link class, OPT-016).
    pub radio: usize,
    /// Maximum number of nodes K.
    pub k: usize,
    /// Weights of coverage (f1) and of nodes saved (f2), OPT-015.
    pub a1: f64,
    pub a2: f64,
    pub threshold_dbm: f64,
    pub rx_height_m: f64,
    /// Reception points along the longer side of each area.
    pub points_per_side: usize,
    pub pso: Pso,
    #[serde(default)]
    pub siting: SitingSettings,
    /// User-set excess loss on every path (VIEW-008), recorded with the run.
    #[serde(default)]
    pub attenuation: bp_rf::Excess,
}

/// How sites are judged beyond coverage (OPT-020).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SitingSettings {
    /// Weight a3 of the mean power credit of the switched-on nodes.
    pub power_weight: f64,
    /// Weight a4 of the mean tree cover of the switched-on nodes.
    pub tree_penalty: f64,
    /// Power credit falls to 0 this far from a power feature [m].
    pub reach_m: f64,
    /// A node on a building stands on its roof.
    pub use_roofs: bool,
}

impl Default for SitingSettings {
    fn default() -> Self {
        Self { power_weight: 0.1, tree_penalty: 0.2, reach_m: 300.0, use_roofs: true }
    }
}

impl OptSettings {
    fn problems(&self) -> Vec<String> {
        let mut p = self.pso.problems();
        if !(1..=10).contains(&self.k) {
            p.push(format!("K {} must be 1 to 10", self.k));
        }
        if !(0.0..=1.0).contains(&self.a1) || !(0.0..=1.0).contains(&self.a2) || self.a1 + self.a2 <= 0.0 {
            p.push("weights a1 and a2 must be 0 to 1, and not both 0".into());
        }
        if !(-160.0..=0.0).contains(&self.threshold_dbm) {
            p.push(format!("threshold {} dBm must be −160 to 0 dBm", self.threshold_dbm));
        }
        if !(0.0..=500.0).contains(&self.rx_height_m) {
            p.push(format!("receiver height {} m must be 0 to 500 m", self.rx_height_m));
        }
        if let Some(e) = self.attenuation.problem() {
            p.push(e);
        }
        let s = &self.siting;
        if !(0.0..=1.0).contains(&s.power_weight) || !(0.0..=1.0).contains(&s.tree_penalty) {
            p.push("power weight and tree penalty must be 0 to 1".into());
        }
        if !(50.0..=5000.0).contains(&s.reach_m) {
            p.push(format!("power reach {} m must be 50 to 5000 m", s.reach_m));
        }
        if !(5..=100).contains(&self.points_per_side) {
            p.push(format!("reception points per side {} must be 5 to 100", self.points_per_side));
        }
        p
    }
}

/// GeoJSON Polygon or MultiPolygon as polygons of lon/lat rings (other types give none).
fn polygons(g: &Value) -> Vec<Polygon> {
    let ring = |r: &Value| -> Vec<LonLat> {
        r.as_array()
            .into_iter()
            .flatten()
            .filter_map(|c| Some(LonLat { lon: c.get(0)?.as_f64()?, lat: c.get(1)?.as_f64()? }))
            .collect()
    };
    let poly = |p: &Value| -> Polygon { p.as_array().into_iter().flatten().map(ring).collect() };
    match g["type"].as_str() {
        Some("Polygon") => vec![poly(&g["coordinates"])],
        Some("MultiPolygon") => g["coordinates"].as_array().into_iter().flatten().map(poly).collect(),
        _ => vec![],
    }
}

/// GeoJSON Point, LineString or Polygon as a power feature shape.
fn geom(g: &Value) -> Option<Geom> {
    let pt = |c: &Value| Some(LonLat { lon: c.get(0)?.as_f64()?, lat: c.get(1)?.as_f64()? });
    match g["type"].as_str()? {
        "Point" => pt(&g["coordinates"]).map(Geom::Point),
        "LineString" => Some(Geom::Line(g["coordinates"].as_array()?.iter().filter_map(pt).collect())),
        _ => polygons(g).into_iter().next().map(Geom::Area),
    }
}

/// Roofs, power and trees over the region, from the project's OSM layers.
async fn load_siting(store: &bp_store::Store, project: &str, region: bp_geo::BBox, s: &SitingSettings) -> Result<bp_opt::Siting, String> {
    let roofs = store.building_footprints(project, region).await.map_err(err)?.iter().flat_map(|(g, h)| polygons(g).into_iter().map(move |p| (p, *h))).collect();
    let power = store
        .power_features(project, region)
        .await
        .map_err(err)?
        .iter()
        .filter_map(|(g, tag)| Some(PowerSource { geom: geom(g)?, credit: bp_opt::power_credit(tag) }))
        .collect();
    let trees = store
        .vegetation_areas(project, region)
        .await
        .map_err(err)?
        .iter()
        .filter(|(_, class)| bp_opt::tree_weight(class) > 0.0)
        .flat_map(|(g, class)| polygons(g).into_iter().map(move |p| (p, bp_opt::tree_weight(class))))
        .collect();
    Ok(bp_opt::Siting { roofs, power, trees, reach_m: s.reach_m, use_roofs: s.use_roofs, ..bp_opt::Siting::default() })
}

/// Run the placement optimiser on the project. Progress arrives as `opt_progress` events; the
/// finished run (with its best layout and scores) is returned and stays in the store.
#[tauri::command]
pub async fn optimise_placement(app: AppHandle, state: tauri::State<'_, AppState>, project: String, settings: OptSettings) -> Result<RunSummary, String> {
    // One run at a time.
    let (_running, cancel) = Running::take(&state.opt_cancel, "an optimisation")?;
    let store = state.store().await?.clone();
    let dem = state.dem(&project).await?.ok_or("the terrain (DEM) is not loaded yet")?;
    let iterations = settings.pso.iterations;
    let report = move |run: &str, it: &OptIteration| {
        let _ = app.emit("opt_progress", json!({
            "run": run, "iter": it.iter, "iterations": iterations, "best_fitness": it.best_fitness,
            "coverage": it.coverage, "nodes_on": it.nodes_on, "best_layout": it.best_layout,
        }));
    };
    run_placement(&store, dem, &project, &settings, cancel, report).await
}

/// The optimisation pipeline, independent of Tauri (headless use and tests): build the problem,
/// record the experiment and run, optimise on a blocking thread while a task writes every
/// iteration to the store and passes it to `report`, then store the result.
pub async fn run_placement(
    store: &bp_store::Store,
    dem: Arc<bp_terrain::Dem>,
    project: &str,
    settings: &OptSettings,
    cancel: Arc<AtomicBool>,
    report: impl Fn(&str, &OptIteration) + Send + 'static,
) -> Result<RunSummary, String> {
    let Built { spec, radio_name } = build_spec(store, project, settings).await?;
    let siting_counts = (spec.siting.roofs.len(), spec.siting.power.len(), spec.siting.trees.len());

    // Any run still marked running was interrupted (only one runs at a time).
    store.fail_unfinished_runs(project, "placement").await.map_err(err)?;
    let name = format!("PSO K={} · {} · {} · {} dBm", settings.k, node_name(&settings.archetype), radio_name, settings.threshold_dbm);
    let experiment = store.create_experiment(project, "placement", &name, &serde_json::to_value(settings).map_err(err)?).await.map_err(err)?;
    let run = store.create_run(&experiment, settings.pso.seed as i64).await.map_err(err)?;

    // Iterations go through a channel to a task that writes them and reports progress.
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<OptIteration>();
    let writer = {
        let (store, run) = (store.clone(), run.clone());
        tauri::async_runtime::spawn(async move {
            let mut first_error = None;
            while let Some(it) = rx.recv().await {
                if let Err(e) = store.append_iteration(&run, &it).await {
                    first_error.get_or_insert(err(e));
                }
                report(&run, &it);
            }
            first_error
        })
    };

    let t0 = std::time::Instant::now();
    let (a1, a2, pso) = (settings.a1, settings.a2, settings.pso.clone());
    let (a3, a4) = (settings.siting.power_weight, settings.siting.tree_penalty);
    let cancel2 = cancel;
    type Solved = (bp_opt::Outcome, bp_opt::Score, usize, Vec<bp_opt::AreaInfo>, Vec<bp_opt::SiteInfo>);
    let solved = tauri::async_runtime::spawn_blocking(move || -> Result<Solved, String> {
        let problem = Problem::new(bp_rf::Surface::terrain(&dem), spec)?;
        let (points, areas) = (problem.points().len(), problem.areas().to_vec());
        let objective = WeightedCoverage { problem, a1, a2, a3, a4 };
        let mut coverage = 0.0;
        let outcome = pso.optimise(&objective, &mut |pr| {
            if pr.improved {
                coverage = objective.problem.coverage(pr.best);
            }
            let _ = tx.send(OptIteration {
                iter: pr.iter as i64,
                best_fitness: pr.best_fitness,
                coverage,
                nodes_on: pr.best.iter().filter(|s| s.on).count() as i32,
                best_layout: serde_json::to_value(pr.best).unwrap_or_default(),
            });
            !cancel2.load(Ordering::Relaxed)
        });
        let score = objective.problem.evaluate(&outcome.best);
        debug_assert_eq!(objective.k(), outcome.best.len());
        let sites = outcome.best.iter().map(|s| objective.problem.site(LonLat { lon: s.lon, lat: s.lat })).collect();
        Ok((outcome, score, points, areas, sites))
    })
    .await
    .map_err(err)
    .and_then(|r| r);
    let write_error = writer.await.map_err(err)?;

    let (outcome, score, points, areas, sites) = match solved {
        Ok(s) => s,
        Err(e) => {
            store.finish_run(&run, "failed", None, Some(&e)).await.map_err(err)?;
            return Err(e);
        }
    };
    if let Some(e) = write_error {
        store.finish_run(&run, "failed", None, Some(&e)).await.map_err(err)?;
        return Err(format!("recording the run failed: {e}"));
    }
    let result = json!({
        "best": outcome.best,
        "best_fitness": outcome.best_fitness,
        "score": score,
        "sites": sites,
        "iterations": outcome.iterations,
        "points": points,
        "areas": areas,
        "timing_s": t0.elapsed().as_secs_f64(),
        "model_card": [
            ["Optimiser", "particle swarm (OPT-014), after Barretto and Silva 2026; seeded, deterministic"],
            ["Fitness", "a1·coverage + a2·(K − M)/K + a3·power − a4·trees (OPT-015, OPT-020), power and trees averaged over the switched-on nodes; each node in a keep-out zone costs a1 + a2 + a3 + a4 + 1"],
            ["Siting", format!("from OSM: {} building footprints, {} power features, {} tree areas. Generic power credits: substation, plant 1.0; transformer 0.9; building (mains inferred) 0.7; minor line, pole 0.6; cable 0.5; line 0.3; tower 0.2. Full credit within 30 m, none beyond {:.0} m. Trees: wood, forest 1.0; tree row 0.6; scrub 0.3", siting_counts.0, siting_counts.1, siting_counts.2, settings.siting.reach_m)],
            ["Roofs", if settings.siting.use_roofs { "a node on a building stands on its roof: antenna height = radio height + building height (OSM, 9 m if unknown)" } else { "not used: nodes stand on the ground" }],
            ["Coverage", "fraction of reception points inside the areas of interest where the strongest node meets the threshold (OPT-016)"],
            ["Propagation", "Quick model: free space + single knife-edge over the GLO-30 terrain profile, k = 4/3; buildings are not included"],
            ["Excess loss", settings.attenuation.describe()],
            ["Fidelity", "Planning (fast screening); indicative, not calibrated"],
        ],
    });
    let status = if outcome.cancelled { "cancelled" } else { "done" };
    store.finish_run(&run, status, Some(&result), None).await.map_err(err)?;
    store.get_run(&run).await.map_err(err)
}

/// A placement problem built from the run settings and the project as it is now.
struct Built {
    spec: bp_opt::Spec,
    radio_name: String,
}

/// The problem from the settings: the archetype's radio, the areas of interest, keep-out zones
/// and the siting layers (roofs, power, trees).
async fn build_spec(store: &bp_store::Store, project: &str, settings: &OptSettings) -> Result<Built, String> {
    let problems = settings.problems();
    if !problems.is_empty() {
        return Err(problems.join("\n"));
    }
    let node = bp_world::archetype(&settings.archetype).ok_or_else(|| format!("unknown archetype {}", settings.archetype))?;
    let radio = node.radios.get(settings.radio).filter(|r| r.enabled).ok_or("choose an enabled radio of the archetype")?;
    let radio_model = bp_opt::Radio {
        height_agl_m: node.height_agl_m,
        freq_mhz: radio.freq_mhz,
        eirp_dbm: radio.power_dbm() + radio.gain_dbi,
        beam: match radio.pattern {
            Pattern::Omni => bp_rf::Beam::Omni,
            Pattern::Sector { beamwidth_deg } => bp_rf::Beam::Sector { beamwidth_deg, azimuth_deg: radio.azimuth_deg },
        },
    };

    let p = store.get_project(project).await.map_err(err)?.ok_or("no such project")?;
    let areas: Vec<Area> = store
        .mission_features(project)
        .await
        .map_err(err)?
        .into_iter()
        .filter(|f| f.kind == "aoi")
        .map(|f| Area { id: f.layer_id, name: f.name, polygons: polygons(&f.geometry) })
        .filter(|a| !a.polygons.is_empty())
        .collect();
    if areas.is_empty() {
        return Err("no areas of interest with an area: add one with + Add AoI".into());
    }
    let keepouts: Vec<Polygon> = store.keepout_zones(project).await.map_err(err)?.iter().flat_map(|z| polygons(&z.geometry)).collect();
    let siting = load_siting(store, project, p.bbox, &settings.siting).await?;
    let spec = bp_opt::Spec {
        region: p.bbox,
        areas,
        keepouts,
        radio: radio_model,
        rx_height_m: settings.rx_height_m,
        threshold_dbm: settings.threshold_dbm,
        k: settings.k,
        points_per_side: settings.points_per_side,
        siting,
        attenuation: settings.attenuation,
    };
    Ok(Built { spec, radio_name: radio.name.clone() })
}

fn node_name(archetype: &str) -> &'static str {
    bp_world::ARCHETYPES.iter().find(|a| a.id == archetype).map_or("?", |a| a.name)
}

/// Stop the running optimisation after its current iteration; the run is kept as `cancelled`.
#[tauri::command]
pub fn cancel_optimisation(state: tauri::State<'_, AppState>) {
    if let Some(c) = state.opt_cancel.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        c.store(true, Ordering::Relaxed);
    }
}

#[tauri::command]
pub async fn list_runs(state: tauri::State<'_, AppState>, project: String) -> Result<Vec<RunSummary>, String> {
    let store = state.store().await?;
    if idle(&state.opt_cancel) {
        store.fail_unfinished_runs(&project, "placement").await.map_err(err)?;
    }
    store.list_runs(&project, "placement").await.map_err(err)
}

#[tauri::command]
pub async fn run_iterations(state: tauri::State<'_, AppState>, run: String) -> Result<Vec<OptIteration>, String> {
    state.store().await?.iterations(&run).await.map_err(err)
}

#[tauri::command]
pub async fn delete_run(state: tauri::State<'_, AppState>, run: String) -> Result<(), String> {
    state.store().await?.delete_run(&run).await.map_err(err)
}

/// A layout scored as the run scores its best: fitness, coverage and what each site offers.
#[derive(Debug, Serialize)]
pub struct LayoutScore {
    pub fitness: f64,
    pub score: bp_opt::Score,
    pub sites: Vec<bp_opt::SiteInfo>,
}

/// Score a layout edited by hand (sites dragged on the map) with the run's settings, against the
/// project as it is now (areas of interest, keep-out zones, roofs, power, trees). Nothing is stored.
#[tauri::command]
pub async fn score_layout(state: tauri::State<'_, AppState>, project: String, run: String, layout: Vec<Site>) -> Result<LayoutScore, String> {
    let store = state.store().await?.clone();
    let dem = state.dem(&project).await?.ok_or("the terrain (DEM) is not loaded yet")?;
    let settings = run_settings(&store.get_run(&run).await.map_err(err)?)?;
    score(&store, dem, &project, &settings, layout).await
}

/// Score a layout under the settings (headless core of `score_layout`).
pub async fn score(store: &bp_store::Store, dem: Arc<bp_terrain::Dem>, project: &str, settings: &OptSettings, layout: Vec<Site>) -> Result<LayoutScore, String> {
    if layout.len() != settings.k {
        return Err(format!("the layout has {} sites; the run has K = {}", layout.len(), settings.k));
    }
    let Built { spec, .. } = build_spec(store, project, settings).await?;
    let (a1, a2) = (settings.a1, settings.a2);
    let (a3, a4) = (settings.siting.power_weight, settings.siting.tree_penalty);
    tauri::async_runtime::spawn_blocking(move || {
        let objective = WeightedCoverage { problem: Problem::new(bp_rf::Surface::terrain(&dem), spec)?, a1, a2, a3, a4 };
        Ok(LayoutScore {
            fitness: objective.fitness(&layout),
            score: objective.problem.evaluate(&layout),
            sites: layout.iter().map(|s| objective.problem.site(LonLat { lon: s.lon, lat: s.lat })).collect(),
        })
    })
    .await
    .map_err(err)?
}

pub(crate) fn run_settings(r: &RunSummary) -> Result<OptSettings, String> {
    serde_json::from_value(r.settings.clone()).map_err(|e| format!("the run's settings cannot be read: {e}"))
}

/// Create real RF nodes at the switched-on sites of a run's best layout, or of `layout` when the
/// sites were moved by hand. Every site is checked first (inside the site, outside keep-out
/// zones), so either all nodes are created or none. Each node stands on the roof under it when
/// the run put nodes on roofs, and on the ground when it did not.
#[tauri::command]
pub async fn save_layout_as_nodes(state: tauri::State<'_, AppState>, project: String, run: String, layout: Option<Vec<Site>>) -> Result<usize, String> {
    let store = state.store().await?.clone();
    let r = store.get_run(&run).await.map_err(err)?;
    let settings = run_settings(&r)?;
    let best: Vec<Site> = match layout {
        Some(l) => l,
        None => serde_json::from_value(r.result.as_ref().ok_or("the run has no result")?["best"].clone()).map_err(err)?,
    };
    let on: Vec<LonLat> = best.iter().filter(|s| s.on).map(|s| LonLat { lon: s.lon, lat: s.lat }).collect();
    if on.is_empty() {
        return Err("the layout has no switched-on nodes".into());
    }
    for (i, at) in on.iter().enumerate() {
        crate::rf::check_inside(&state, &project, *at).await.map_err(|e| format!("node {}: {e}", i + 1))?;
    }
    let mount = if settings.siting.use_roofs { None } else { Some(0.0) };
    for at in &on {
        crate::rf::create_node_at(&store, &project, &settings.archetype, *at, mount).await?;
    }
    Ok(on.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// End to end on a real project with areas of interest and a DEM in the dev database (opt-in):
    ///   BP_OPT_PROJECT=<project id> cargo test -p bp-app -- --ignored --nocapture placement_e2e
    #[tokio::test]
    #[ignore]
    async fn placement_e2e() {
        let project = std::env::var("BP_OPT_PROJECT").expect("set BP_OPT_PROJECT");
        let store = bp_store::Store::connect(&bp_store::database_url()).await.unwrap();
        let dem = Arc::new(store.load_dem(&project).await.unwrap().expect("DEM"));
        let settings = OptSettings {
            archetype: "relay-uhf".into(), radio: 0, k: 3, a1: 0.9, a2: 0.1, rx_height_m: 1.5,
            threshold_dbm: std::env::var("BP_OPT_THRESHOLD").ok().and_then(|v| v.parse().ok()).unwrap_or(-90.0),
            points_per_side: 30, pso: Pso::default(), siting: SitingSettings::default(), attenuation: Default::default(),
        };
        let t0 = std::time::Instant::now();
        let r = run_placement(&store, dem.clone(), &project, &settings, Arc::new(AtomicBool::new(false)), |_, it| {
            if it.iter % 20 == 0 {
                eprintln!("iter {:3}  fitness {:.4}  coverage {:.3}  nodes {}", it.iter, it.best_fitness, it.coverage, it.nodes_on);
            }
        })
        .await
        .unwrap();
        let result = r.result.clone().unwrap();
        eprintln!("{} in {:.1} s: {}\nsites: {}", r.status, t0.elapsed().as_secs_f64(), result["score"], result["sites"]);
        assert_eq!((r.status.as_str(), r.iterations), ("done", 101));
        assert_eq!(result["score"]["in_keepout"], 0);
        for s in serde_json::from_value::<Vec<Site>>(result["best"].clone()).unwrap().iter().filter(|s| s.on) {
            assert!(store.keepout_violation(&project, LonLat { lon: s.lon, lat: s.lat }).await.unwrap().is_none());
        }
        // Rescoring the best layout reproduces the run's fitness; moving its nodes changes it.
        let mut best: Vec<Site> = serde_json::from_value(result["best"].clone()).unwrap();
        let again = score(&store, dem.clone(), &project, &settings, best.clone()).await.unwrap();
        assert!((again.fitness - result["best_fitness"].as_f64().unwrap()).abs() < 1e-9, "{} vs {}", again.fitness, result["best_fitness"]);
        for s in best.iter_mut() {
            s.lat += 0.002; // ~220 m north
        }
        let moved = score(&store, dem, &project, &settings, best).await.unwrap();
        eprintln!("moved 220 m north: fitness {:.4} -> {:.4}, coverage {:.3}", again.fitness, moved.fitness, moved.score.coverage);
        store.delete_run(&r.id).await.unwrap();
    }
}

