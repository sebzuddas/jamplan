//! Drone-wave simulation commands (THR, MIS-001, SIM-004, SIM-013). The pipeline lives in
//! `bp_exp::sim`, shared with the `bp` CLI; runs and traces stay in the store and the front end
//! replays them only from there.

use crate::state::{AppState, Running, err, idle};
use bp_exp::sim::{KIND, run_simulation};
use bp_sim::Profile;
use bp_store::{RunSummary, SimEvent, SimSample};
use serde::Serialize;
use serde_json::json;
use std::sync::atomic::Ordering;
use tauri::{AppHandle, Emitter};

/// Simulation settings live in `bp-sim` so the scenario document and the CLI share them.
pub use bp_sim::SimSettings;

/// Most trials one run in the app may ask for (the CLI allows more).
pub const MAX_APP_TRIALS: usize = 2000;

/// Run a simulation. Progress arrives as `sim_progress` events; the finished run stays in the store.
#[tauri::command]
pub async fn simulate(app: AppHandle, state: tauri::State<'_, AppState>, project: String, settings: SimSettings) -> Result<RunSummary, String> {
    let (_running, cancel) = Running::take(&state.sim_cancel, "a simulation")?;
    let store = state.store().await?.clone();
    let dem = state.dem(&project).await?.ok_or("the terrain (DEM) is not loaded yet")?;
    let trials = settings.trials;
    let report = move |run: &str, done: usize| {
        let _ = app.emit("sim_progress", json!({ "run": run, "done": done, "trials": trials }));
    };
    run_simulation(&store, dem, &project, &settings, MAX_APP_TRIALS, cancel, report).await
}

/// Stop the running simulation; finished trials are kept and the run is marked `cancelled`.
#[tauri::command]
pub fn cancel_simulation(state: tauri::State<'_, AppState>) {
    if let Some(c) = state.sim_cancel.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        c.store(true, Ordering::Relaxed);
    }
}

#[tauri::command]
pub async fn list_sim_runs(state: tauri::State<'_, AppState>, project: String) -> Result<Vec<RunSummary>, String> {
    let store = state.store().await?;
    if idle(&state.sim_cancel) {
        store.fail_unfinished_runs(&project, KIND).await.map_err(err)?;
    }
    store.list_runs(&project, KIND).await.map_err(err)
}

#[derive(Serialize)]
pub struct SimTrace {
    pub samples: Vec<SimSample>,
    pub events: Vec<SimEvent>,
}

#[tauri::command]
pub async fn sim_trace(state: tauri::State<'_, AppState>, run: String, trial: i32) -> Result<SimTrace, String> {
    let store = state.store().await?;
    Ok(SimTrace { samples: store.sim_samples(&run, trial).await.map_err(err)?, events: store.sim_events(&run, trial).await.map_err(err)? })
}

/// The generic drone archetypes (THR-002).
#[tauri::command]
pub fn drone_profiles() -> Vec<Profile> {
    bp_sim::profiles()
}

#[cfg(test)]
mod tests {
    use super::*;
    use bp_exp::sim::{jammers_of, load_inputs};
    use bp_sim::{Group, Jammer, Scenario, Shape, Sim, Trial, Wave};
    use bp_store::Store;
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;

    /// End to end on a real project with a protected asset or AoI and a DEM (opt-in):
    ///   BP_SIM_PROJECT=<project id> cargo test -p bp-app -- --ignored --nocapture sim_e2e
    /// Runs the project as it is, stores and reads back the traces, then adds a strong generic
    /// jammer at the target to check that P(protect) rises and the A5 residual does not move.
    #[tokio::test]
    #[ignore]
    async fn sim_e2e() {
        let project = std::env::var("BP_SIM_PROJECT").expect("set BP_SIM_PROJECT");
        let store = Store::connect(&bp_store::database_url()).await.unwrap();
        let dem = Arc::new(store.load_dem(&project).await.unwrap().expect("DEM"));
        let scenario = Scenario {
            waves: vec![Wave {
                groups: ["fpv-a0", "fpv-a1", "fpv-a4", "fpv-a5", "fw-a2", "fw-a3"].iter().map(|p| Group { profile: (*p).into(), count: 1 }).collect(),
                bearings: 3, distance_m: 2500.0, spacing_s: 5.0, ..Wave::default()
            }],
            duration_s: 400.0,
            ..Scenario::default()
        };
        let settings = SimSettings { scenario: scenario.clone(), trials: 40, seed: 1, record_trials: 1 };
        let t0 = std::time::Instant::now();
        let r = run_simulation(&store, dem.clone(), &project, &settings, MAX_APP_TRIALS, Arc::new(AtomicBool::new(false)), |_, _| {}).await.unwrap();
        let result = r.result.clone().unwrap();
        eprintln!("{} in {:.1} s: {:#}", r.status, t0.elapsed().as_secs_f64(), result["summary"]);
        assert_eq!(r.status, "done");
        let samples = store.sim_samples(&r.id, 0).await.unwrap();
        let events = store.sim_events(&r.id, 0).await.unwrap();
        eprintln!("trial 0: {} samples, {} events", samples.len(), events.len());
        assert!(!samples.is_empty() && events.iter().filter(|e| e.kind == "launch").count() == 6);
        assert!(store.sim_samples(&r.id, 1).await.unwrap().is_empty(), "only trial 0 is recorded");
        store.delete_run(&r.id).await.unwrap();

        // The same wave against the project's jammers plus a strong generic 4-band jammer at the target.
        let inputs = load_inputs(&store, &project).await.unwrap();
        let run = |jammers: Vec<Jammer>| {
            let sim = Sim::new(bp_rf::Surface::terrain(&dem), &inputs.targets, &inputs.launch_sites, jammers, scenario.clone(), &bp_sim::profiles()).unwrap();
            let trials: Vec<Trial> = bp_sim::run_trials(&sim, 40, 1, 0, &AtomicBool::new(false), &|_| {}).into_iter().map(|(_, t)| t).collect();
            bp_sim::summarise(&trials)
        };
        let none = run(vec![]);
        for p in &none.by_profile {
            eprintln!("no jammers: {:7} leaked {:2} neutralised {:2} held off {:2} (by jamming {}, by range {})", p.profile, p.leaked, p.neutralised, p.held_off, p.by_jamming, p.by_range);
            assert_eq!(p.by_jamming, 0, "nothing is credited to jamming without jammers");
        }
        let base = run(inputs.jammers.clone());
        let aim = match &inputs.targets[0].shape {
            Shape::Point(p) => *p,
            Shape::Area(a) => a[0][0][0],
        };
        let node = bp_world::archetype("jammer-omni-4band").unwrap();
        let fake = bp_store::RfNode { id: String::new(), name: "test".into(), archetype: None, position: aim, spec: serde_json::to_value(&node).unwrap() };
        let mut strong = inputs.jammers.clone();
        strong.extend(jammers_of(&[fake]).unwrap().0);
        let jammed = run(strong);
        eprintln!("P(protect) {:.2} → {:.2}; residual {:.2} → {:.2}", base.p_protect, jammed.p_protect, base.mean_residual, jammed.mean_residual);
        for (b, j) in base.by_profile.iter().zip(&jammed.by_profile) {
            eprintln!(
                "{:7} leaked {:2} → {:2}   neutralised {:2} → {:2}   held off {:2} → {:2}   by jamming {:2} → {:2}",
                b.profile, b.leaked, j.leaked, b.neutralised, j.neutralised, b.held_off, j.held_off, b.by_jamming, j.by_jamming
            );
        }
        assert!(jammed.mean_leaked <= base.mean_leaked);
        assert_eq!(jammed.mean_residual, base.mean_residual, "jamming cannot touch the fibre drone");
    }
}
