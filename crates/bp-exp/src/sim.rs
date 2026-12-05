//! Drone-wave simulation runs (THR, MIS-001, SIM-004, SIM-013): build the simulation from the
//! project's protected assets (or areas of interest), the jam radios of its RF nodes and the
//! terrain, or from a scenario document; run the Monte Carlo trials on blocking threads; store
//! the summary in the run and the traces of the recorded trials in `sim_sample` and `sim_event`.

use crate::err;
use bp_doc::{Document, Properties};
use bp_geo::LonLat;
use bp_sim::{Jammer, LaunchSite, Scenario, Shape, SimSettings, Sim, Target, Trial};
use bp_store::{RunSummary, SimEvent, SimSample, Store};
use bp_terrain::Dem;
use bp_world::{Function, Node, Pattern};
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

/// Run kind of simulation runs in the store.
pub const KIND: &str = "simulation";

/// What a simulation is built from.
#[derive(Debug, Clone)]
pub struct Inputs {
    pub targets: Vec<Target>,
    /// `asset` or `aoi`: which layers the targets came from.
    pub target_kind: &'static str,
    pub jammers: Vec<Jammer>,
    /// Drone launch sites (layers with the launch role), all inside the site.
    pub launch_sites: Vec<LaunchSite>,
    /// Nodes carrying at least one enabled jam radio.
    pub nodes: usize,
}

/// GeoJSON geometry as protected targets: points, or polygons as one area.
pub fn shapes(g: &Value) -> Vec<Shape> {
    let pt = |c: &Value| Some(LonLat { lon: c.get(0)?.as_f64()?, lat: c.get(1)?.as_f64()? });
    let ring = |r: &Value| -> Vec<LonLat> { r.as_array().into_iter().flatten().filter_map(pt).collect() };
    let poly = |p: &Value| -> Vec<Vec<LonLat>> { p.as_array().into_iter().flatten().map(ring).collect() };
    match g["type"].as_str() {
        Some("Point") => pt(&g["coordinates"]).map(Shape::Point).into_iter().collect(),
        Some("MultiPoint") => g["coordinates"].as_array().into_iter().flatten().filter_map(pt).map(Shape::Point).collect(),
        Some("Polygon") => vec![Shape::Area(vec![poly(&g["coordinates"])])],
        Some("MultiPolygon") => vec![Shape::Area(g["coordinates"].as_array().into_iter().flatten().map(poly).collect())],
        _ => vec![],
    }
}

/// Where drones launch from a launch-site geometry: the point, or the mean of an area's outer ring.
fn launch_points(name: &str, g: &Value) -> Result<Vec<LonLat>, String> {
    shapes(g)
        .into_iter()
        .map(|shape| match shape {
            Shape::Point(p) => Ok(p),
            Shape::Area(polys) => {
                let ring = polys.first().and_then(|p| p.first()).filter(|r| !r.is_empty()).ok_or_else(|| format!("{name}: empty launch area"))?;
                let n = ring.len() as f64;
                Ok(LonLat { lon: ring.iter().map(|p| p.lon).sum::<f64>() / n, lat: ring.iter().map(|p| p.lat).sum::<f64>() / n })
            }
        })
        .collect()
}

/// Every enabled jam radio of every node, as an emitter, and the number of nodes that carry one.
pub fn jammers_from<'a>(nodes: impl IntoIterator<Item = (LonLat, &'a Node)>) -> (Vec<Jammer>, usize) {
    let mut out = Vec::new();
    let mut used = 0;
    for (at, spec) in nodes {
        let before = out.len();
        for r in spec.radios.iter().filter(|r| r.enabled && r.function == Function::Jam) {
            let Some(strategy) = r.strategy else { continue };
            out.push(Jammer {
                at,
                height_agl_m: spec.antenna_agl_m(), // on its roof, if mounted
                freq_mhz: r.freq_mhz,
                bandwidth_mhz: r.bandwidth_mhz,
                eirp_dbm: r.power_dbm() + r.gain_dbi,
                beam: match r.pattern {
                    Pattern::Omni => bp_rf::Beam::Omni,
                    Pattern::Sector { beamwidth_deg } => bp_rf::Beam::Sector { beamwidth_deg, azimuth_deg: r.azimuth_deg },
                },
                strategy,
            });
        }
        used += usize::from(out.len() > before);
    }
    (out, used)
}

/// The jammers of stored RF nodes.
pub fn jammers_of(nodes: &[bp_store::RfNode]) -> Result<(Vec<Jammer>, usize), String> {
    let specs: Vec<(LonLat, Node)> = nodes
        .iter()
        .map(|n| serde_json::from_value(n.spec.clone()).map(|s| (n.position, s)).map_err(|e| format!("{}: {e}", n.name)))
        .collect::<Result<_, _>>()?;
    Ok(jammers_from(specs.iter().map(|(at, s)| (*at, s))))
}

/// Assets when there are any, otherwise the areas of interest.
fn pick_targets(assets: Vec<Target>, aois: Vec<Target>) -> (Vec<Target>, &'static str) {
    if assets.is_empty() { (aois, "aoi") } else { (assets, "asset") }
}

/// Protected assets (or, without any, the areas of interest) and the jammers of a project.
pub async fn load_inputs(store: &Store, project: &str) -> Result<Inputs, String> {
    let features = store.mission_features(project).await.map_err(err)?;
    let targets_of = |kind: &str| -> Vec<Target> {
        features
            .iter()
            .filter(|f| f.kind == kind)
            .flat_map(|f| shapes(&f.geometry).into_iter().map(|shape| Target { name: f.name.clone(), shape }))
            .collect()
    };
    let (targets, target_kind) = pick_targets(targets_of("asset"), targets_of("aoi"));
    let (jammers, nodes) = jammers_of(&store.list_nodes(project).await.map_err(err)?)?;
    let mut launch_sites = Vec::new();
    for f in features.iter().filter(|f| f.kind == "launch") {
        for at in launch_points(&f.name, &f.geometry)? {
            if !store.inside_site(project, at).await.map_err(err)? {
                return Err(format!("launch site {} is outside the site: use a threat direction for that wave instead", f.name));
            }
            launch_sites.push(LaunchSite { name: f.name.clone(), at });
        }
    }
    Ok(Inputs { targets, target_kind, jammers, launch_sites, nodes })
}

/// The same inputs from a scenario document alone (the CLI): no store needed. Launch sites must lie
/// inside the document's terrain extent.
pub fn inputs_from_doc(doc: &Document) -> Result<Inputs, String> {
    let (mut assets, mut aois, mut launch_sites, mut specs) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let bbox = doc.bullet_proof.as_ref().map(|b| b.terrain.bbox);
    for f in &doc.features {
        let g = f.geometry.to_value();
        match &f.properties {
            Properties::RfNode(n) => {
                let at = f.geometry.as_point().ok_or_else(|| format!("node {}: must be a Point", n.name))?;
                specs.push((at, n.to_node().map_err(|e| format!("node {}: {e}", n.name))?));
            }
            Properties::Asset(a) => assets.extend(shapes(&g).into_iter().map(|shape| Target { name: a.name.clone(), shape })),
            Properties::Aoi(a) => aois.extend(shapes(&g).into_iter().map(|shape| Target { name: a.name.clone(), shape })),
            Properties::LaunchSite(s) => {
                for at in launch_points(&s.name, &g)? {
                    if let Some([w, so, e, n]) = bbox
                        && !((w..=e).contains(&at.lon) && (so..=n).contains(&at.lat))
                    {
                        return Err(format!("launch site {} is outside the site: use a threat direction for that wave instead", s.name));
                    }
                    launch_sites.push(LaunchSite { name: s.name.clone(), at });
                }
            }
        }
    }
    let (targets, target_kind) = pick_targets(assets, aois);
    let (jammers, nodes) = jammers_from(specs.iter().map(|(at, s)| (*at, s)));
    Ok(Inputs { targets, target_kind, jammers, launch_sites, nodes })
}

/// Check settings and inputs before anything is recorded.
pub fn check(dem: &Dem, inputs: &Inputs, settings: &SimSettings, max_trials: usize) -> Result<(), String> {
    let problems = settings.problems(max_trials);
    if !problems.is_empty() {
        return Err(problems.join("\n"));
    }
    if inputs.targets.is_empty() {
        return Err("nothing to protect: give a layer the asset role (with its standoff set here), or add an area of interest".into());
    }
    Sim::new(bp_rf::Surface::terrain(dem), &inputs.targets, &inputs.launch_sites, inputs.jammers.clone(), settings.scenario.clone(), &bp_sim::profiles())
        .map(|_| ())
}

/// Run the trials (on rayon threads; call from a blocking context). Results in trial order.
pub fn compute(dem: &Dem, inputs: &Inputs, settings: &SimSettings, cancel: &AtomicBool, report: &(dyn Fn(usize) + Sync)) -> Result<Vec<(usize, Trial)>, String> {
    let profiles = bp_sim::profiles();
    let sim = Sim::new(bp_rf::Surface::terrain(dem), &inputs.targets, &inputs.launch_sites, inputs.jammers.clone(), settings.scenario.clone(), &profiles)?;
    Ok(bp_sim::run_trials(&sim, settings.trials, settings.seed, settings.record_trials, cancel, report))
}

/// The stored result of a run: summary, per-trial counts (drones of recorded trials), inputs and
/// the model card.
pub fn result_json(inputs: &Inputs, settings: &SimSettings, done: &[(usize, Trial)], timing_s: f64) -> Value {
    let summary = bp_sim::summarise(&done.iter().map(|(_, t)| t.clone()).collect::<Vec<_>>());
    let per_trial: Vec<Value> = done
        .iter()
        .map(|(i, t)| {
            let count = |f: &dyn Fn(&bp_sim::DroneResult) -> bool| t.drones.iter().filter(|d| f(d)).count();
            json!({
                "index": i,
                "seed": t.seed.to_string(),
                "recorded": *i < settings.record_trials,
                "leaked": count(&|d| !d.immune && d.outcome == bp_sim::Outcome::Leaked),
                "residual": count(&|d| d.immune && d.outcome == bp_sim::Outcome::Leaked),
                "neutralised": count(&|d| d.outcome.neutralised()),
                "drones": if *i < settings.record_trials { serde_json::to_value(&t.drones).unwrap_or_default() } else { Value::Null },
            })
        })
        .collect();
    json!({
        "summary": summary,
        "trials": per_trial,
        "target_kind": inputs.target_kind,
        "launch_sites": inputs.launch_sites.iter().map(|l| &l.name).collect::<Vec<_>>(),
        "targets": inputs.targets.iter().map(|t| t.name.clone()).collect::<Vec<_>>(),
        "jam_radios": inputs.jammers.len(),
        "nodes": inputs.nodes,
        "duration_s": settings.scenario.duration_s,
        "timing_s": timing_s,
        "model_card": model_card(&settings.scenario),
    })
}

fn to_store(index: usize, t: &Trial) -> (Vec<SimSample>, Vec<SimEvent>) {
    let trial = index as i32;
    let samples = t
        .samples
        .iter()
        .map(|s| SimSample {
            trial, drone: s.drone as i32, t_ms: s.t_ms, lon: s.lon, lat: s.lat, alt_m: s.alt_agl_m, heading_deg: s.heading_deg,
            speed_m_s: s.speed_m_s, mode: serde_json::to_value(s.mode).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default(),
            inertial: s.inertial, links: serde_json::to_value(&s.links).unwrap_or_default(),
        })
        .collect();
    let events = t.events.iter().map(|e| SimEvent { trial, t_ms: e.t_ms, drone: e.drone as i32, kind: e.kind.clone(), detail: e.detail.clone() }).collect();
    (samples, events)
}

/// Run a simulation of a store project and record it as a run. `report(run, done)` follows the
/// trials. `max_trials` is the caller's limit (the app's is lower than the CLI's).
pub async fn run_simulation(
    store: &Store,
    dem: Arc<Dem>,
    project: &str,
    settings: &SimSettings,
    max_trials: usize,
    cancel: Arc<AtomicBool>,
    report: impl Fn(&str, usize) + Send + Sync + 'static,
) -> Result<RunSummary, String> {
    let inputs = load_inputs(store, project).await?;
    run_inputs(store, dem, project, inputs, settings, max_trials, cancel, report).await
}

/// Run prepared inputs and record them as a run of `project`.
#[allow(clippy::too_many_arguments)]
pub async fn run_inputs(
    store: &Store,
    dem: Arc<Dem>,
    project: &str,
    inputs: Inputs,
    settings: &SimSettings,
    max_trials: usize,
    cancel: Arc<AtomicBool>,
    report: impl Fn(&str, usize) + Send + Sync + 'static,
) -> Result<RunSummary, String> {
    check(&dem, &inputs, settings, max_trials)?;

    store.fail_unfinished_runs(project, KIND).await.map_err(err)?;
    let mix: Vec<String> = settings.scenario.waves.iter().flat_map(|w| &w.groups).map(|g| format!("{}× {}", g.count, g.profile)).collect();
    let name = format!("{} · {} trials · {} jam radios", mix.join(", "), settings.trials, inputs.jammers.len());
    let experiment = store.create_experiment(project, KIND, &name, &serde_json::to_value(settings).map_err(err)?).await.map_err(err)?;
    let run = store.create_run(&experiment, settings.seed as i64).await.map_err(err)?;

    let t0 = std::time::Instant::now();
    let inputs = Arc::new(inputs);
    let (i2, s2, run_id) = (inputs.clone(), settings.clone(), run.clone());
    let computed = tokio::task::spawn_blocking(move || compute(&dem, &i2, &s2, &cancel, &|done| report(&run_id, done)))
        .await
        .map_err(err)
        .and_then(|r| r);
    let done = match computed {
        Ok(d) => d,
        Err(e) => {
            store.finish_run(&run, "failed", None, Some(&e)).await.map_err(err)?;
            return Err(e);
        }
    };
    let cancelled = done.len() < settings.trials;

    // Traces of the recorded trials.
    for (i, t) in done.iter().filter(|(i, _)| *i < settings.record_trials) {
        let (samples, events) = to_store(*i, t);
        let written = async {
            store.append_sim_samples(&run, &samples).await?;
            store.append_sim_events(&run, &events).await
        };
        if let Err(e) = written.await {
            let e = format!("recording the traces failed: {}", err(e));
            store.finish_run(&run, "failed", None, Some(&e)).await.map_err(err)?;
            return Err(e);
        }
    }

    let result = result_json(&inputs, settings, &done, t0.elapsed().as_secs_f64());
    store.finish_run(&run, if cancelled { "cancelled" } else { "done" }, Some(&result), None).await.map_err(err)?;
    store.get_run(&run).await.map_err(err)
}

pub fn model_card(s: &Scenario) -> Value {
    json!([
        ["Scenario", format!("{} wave(s); standoff {} m; wind {} m/s from {}°; {} s", s.waves.len(), s.standoff_m, s.wind_m_s, s.wind_from_deg, s.duration_s)],
        ["Scheduler", format!("fixed step: physics {} Hz, RF and links {} Hz; seeded, deterministic (ADR-0014)", s.physics_hz, s.rf_hz)],
        ["Vehicles", "native point-mass multirotor and fixed-wing models (VEH-007, VEH-008), height held above ground; generic parameters"],
        ["Propagation", "Quick model: free space + single knife-edge over the GLO-30 terrain profile, k = 4/3; buildings not included"],
        ["Jamming", "J/S at each victim receiver; jammers summed in linear power; barrage spreads power over its band, sweep by time in band (RF-002, RF-003)"],
        ["Links", "analog: FM capture and a quality curve; digital: processing gain, rate steps with sharp PER curves, throughput and latency; link up with probability = quality (RF-004, RF-006, RF-027, RF-028); generic curves"],
        ["Routing", "reactive: each drone weaves through seeded waypoints (default 2, up to 250 m off the line) and knows nothing of the jammers; when J/N on a receiver on the drone (command or GNSS) reaches the profile threshold (default 0 dB) it turns 60° to a random side, switches side if J/N then rises faster, goes round the area ahead (400 m) and remembers it and the side that worked. Video jamming at the operator is not sensed by the drone. Terminal homing flies straight. Terrain masking around known coverage (THR-017) and learning across waves (THR-018) are not modelled"],
        ["Receivers", "command and GNSS on the drone, video at the operator (at the launch point); antenna gains apply to signal and jamming alike; attitude-dependent gain not modelled (RF-030)"],
        ["Score", "P(protect): trials in which no RF-addressable drone came within the standoff, Wilson 95 % interval; RF-immune leakage reported separately (THR-015)"],
        ["Fidelity", "Planning; indicative, not calibrated"],
    ])
}
