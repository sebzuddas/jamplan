//! Placement optimisation runs (OPT-014 to OPT-016): set up the problem from the project's areas
//! of interest and keep-out zones, run the particle swarm on a blocking thread, record every
//! iteration in the store (TimescaleDB hypertable) and report progress as `opt_progress` events.
//! Results are read back from the store (SIM-013).

use crate::state::{AppState, err};
use bp_geo::LonLat;
use bp_opt::{Area, Objective, Optimiser, Polygon, Problem, Pso, Site, WeightedCoverage};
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

/// Clears the running-optimisation slot however the run ends.
struct Running<'a>(&'a std::sync::Mutex<Option<Arc<AtomicBool>>>);
impl Drop for Running<'_> {
    fn drop(&mut self) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

/// Run the placement optimiser on the project. Progress arrives as `opt_progress` events; the
/// finished run (with its best layout and scores) is returned and stays in the store.
#[tauri::command]
pub async fn optimise_placement(app: AppHandle, state: tauri::State<'_, AppState>, project: String, settings: OptSettings) -> Result<RunSummary, String> {
    // One run at a time.
    let cancel = Arc::new(AtomicBool::new(false));
    {
        let mut slot = state.opt_cancel.lock().unwrap_or_else(|e| e.into_inner());
        if slot.is_some() {
            return Err("an optimisation is already running".into());
        }
        *slot = Some(cancel.clone());
    }
    let _running = Running(&state.opt_cancel);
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
    let spec = bp_opt::Spec {
        region: p.bbox,
        areas,
        keepouts,
        radio: radio_model,
        rx_height_m: settings.rx_height_m,
        threshold_dbm: settings.threshold_dbm,
        k: settings.k,
        points_per_side: settings.points_per_side,
    };

    // Any run still marked running was interrupted (only one runs at a time).
    store.fail_unfinished_runs(project).await.map_err(err)?;
    let name = format!("PSO K={} · {} · {} · {} dBm", settings.k, node_name(&settings.archetype), radio.name, settings.threshold_dbm);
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
    let cancel2 = cancel;
    let solved = tauri::async_runtime::spawn_blocking(move || -> Result<(bp_opt::Outcome, bp_opt::Score, usize, Vec<bp_opt::AreaInfo>), String> {
        let problem = Problem::new(bp_rf::Surface::terrain(&dem), spec)?;
        let (points, areas) = (problem.points().len(), problem.areas().to_vec());
        let objective = WeightedCoverage { problem, a1, a2 };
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
        Ok((outcome, score, points, areas))
    })
    .await
    .map_err(err)
    .and_then(|r| r);
    let write_error = writer.await.map_err(err)?;

    let (outcome, score, points, areas) = match solved {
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
        "iterations": outcome.iterations,
        "points": points,
        "areas": areas,
        "timing_s": t0.elapsed().as_secs_f64(),
        "model_card": [
            ["Optimiser", "particle swarm (OPT-014), after Barretto and Silva 2026; seeded, deterministic"],
            ["Fitness", "a1·coverage + a2·(K − M)/K (OPT-015); each switched-on node in a keep-out zone costs 2"],
            ["Coverage", "fraction of reception points inside the areas of interest where the strongest node meets the threshold (OPT-016)"],
            ["Propagation", "Quick model: free space + single knife-edge over the GLO-30 terrain profile, k = 4/3; buildings are not included"],
            ["Fidelity", "Planning (fast screening); indicative, not calibrated"],
        ],
    });
    let status = if outcome.cancelled { "cancelled" } else { "done" };
    store.finish_run(&run, status, Some(&result), None).await.map_err(err)?;
    store.get_run(&run).await.map_err(err)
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
    if state.opt_cancel.lock().unwrap_or_else(|e| e.into_inner()).is_none() {
        store.fail_unfinished_runs(&project).await.map_err(err)?;
    }
    store.list_runs(&project).await.map_err(err)
}

#[tauri::command]
pub async fn run_iterations(state: tauri::State<'_, AppState>, run: String) -> Result<Vec<OptIteration>, String> {
    state.store().await?.iterations(&run).await.map_err(err)
}

#[tauri::command]
pub async fn delete_run(state: tauri::State<'_, AppState>, run: String) -> Result<(), String> {
    state.store().await?.delete_run(&run).await.map_err(err)
}

/// Create real RF nodes at the switched-on sites of a run's best layout. Every site is checked
/// first (inside the site, outside keep-out zones), so either all nodes are created or none.
#[tauri::command]
pub async fn save_layout_as_nodes(state: tauri::State<'_, AppState>, project: String, run: String) -> Result<usize, String> {
    let r = state.store().await?.get_run(&run).await.map_err(err)?;
    let archetype = r.settings["archetype"].as_str().ok_or("the run has no archetype")?.to_owned();
    let best: Vec<Site> = serde_json::from_value(r.result.as_ref().ok_or("the run has no result")?["best"].clone()).map_err(err)?;
    let on: Vec<LonLat> = best.iter().filter(|s| s.on).map(|s| LonLat { lon: s.lon, lat: s.lat }).collect();
    if on.is_empty() {
        return Err("the layout has no switched-on nodes".into());
    }
    for (i, at) in on.iter().enumerate() {
        crate::rf::check_inside(&state, &project, *at).await.map_err(|e| format!("node {}: {e}", i + 1))?;
    }
    for at in &on {
        crate::rf::create_node(state.clone(), project.clone(), archetype.clone(), at.lon, at.lat).await?;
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
            points_per_side: 30, pso: Pso::default(),
        };
        let t0 = std::time::Instant::now();
        let r = run_placement(&store, dem, &project, &settings, Arc::new(AtomicBool::new(false)), |_, it| {
            if it.iter % 20 == 0 {
                eprintln!("iter {:3}  fitness {:.4}  coverage {:.3}  nodes {}", it.iter, it.best_fitness, it.coverage, it.nodes_on);
            }
        })
        .await
        .unwrap();
        let result = r.result.clone().unwrap();
        eprintln!("{} in {:.1} s: {}", r.status, t0.elapsed().as_secs_f64(), result["score"]);
        assert_eq!((r.status.as_str(), r.iterations), ("done", 101));
        assert_eq!(result["score"]["in_keepout"], 0);
        for s in serde_json::from_value::<Vec<Site>>(result["best"].clone()).unwrap().iter().filter(|s| s.on) {
            assert!(store.keepout_violation(&project, LonLat { lon: s.lon, lat: s.lat }).await.unwrap().is_none());
        }
        store.delete_run(&r.id).await.unwrap();
    }
}

