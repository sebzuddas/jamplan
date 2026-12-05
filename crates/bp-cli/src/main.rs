//! `bp`: Bullet Proof without the desktop app (SIM-014 to SIM-018, SCN-013).
//!
//! The terrain comes from a project in the local store (the document's `terrain.project_id`, or
//! `--project`); the database is the app's (`BP_DATABASE_URL`, or `BP_DB_PORT`). Results match the
//! app's for the same document and seed: both run `bp_exp`.

use bp_doc::Document;
use bp_exp::{batch, doc, sim};
use bp_store::Store;
use bp_terrain::Dem;
use clap::{Parser, Subcommand};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

#[derive(Parser)]
#[command(name = "bp", version, about = "Bullet Proof, headless: run scenario documents and batches, export and import scenarios")]
struct Cli {
    /// Worker threads for the trials (0: one per core). The results do not depend on it.
    #[arg(long, global = true, default_value_t = 0)]
    threads: usize,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Run the simulation of one scenario document.
    Simulate {
        config: PathBuf,
        /// Project whose terrain to use (default: the document's terrain.project_id).
        #[arg(long)]
        project: Option<String>,
        #[arg(long)]
        trials: Option<usize>,
        #[arg(long)]
        seed: Option<u64>,
        /// Trials that keep full traces (with --store, for replay in the app).
        #[arg(long)]
        record: Option<usize>,
        /// Write the document with results and provenance here.
        #[arg(long)]
        out: Option<PathBuf>,
        /// Also record the run in the project, so the app lists it.
        #[arg(long)]
        store: bool,
    },
    /// Run a batch manifest: one output document per sample and summary.csv.
    Batch {
        manifest: PathBuf,
        /// Output directory (default: next to the manifest, `<name>-out`).
        #[arg(long)]
        out: Option<PathBuf>,
        /// Project whose terrain every sample uses (default: each document's terrain.project_id).
        #[arg(long)]
        project: Option<String>,
    },
    /// Export a project as a scenario document.
    Export {
        project: String,
        /// Node placement only (INT-014).
        #[arg(long)]
        placement: bool,
        /// Simulation settings (JSON) to include.
        #[arg(long)]
        settings: Option<PathBuf>,
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Import a scenario document into a project.
    Import {
        project: String,
        config: PathBuf,
        /// Delete the project's nodes, mission layers and launch sites first.
        #[arg(long)]
        replace: bool,
    },
    /// Print the scenario document's JSON Schema.
    Schema,
}

/// Most trials `bp simulate` accepts.
const MAX_CLI_TRIALS: usize = batch::MAX_BATCH_TRIALS;

fn read_doc(path: &Path) -> Result<Document, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    Document::parse(&text).map_err(|e| format!("{}: {e}", path.display()))
}

fn write(path: Option<&Path>, text: &str) -> Result<(), String> {
    match path {
        Some(p) => std::fs::write(p, text).map_err(|e| format!("{}: {e}", p.display())),
        None => {
            println!("{text}");
            Ok(())
        }
    }
}

async fn connect() -> Result<Store, String> {
    Store::connect(&bp_store::database_url()).await.map_err(|e| format!("cannot reach the database ({}): {e:#}", bp_store::database_url()))
}

async fn load_dem(store: &Store, project: &str) -> Result<Arc<Dem>, String> {
    Ok(Arc::new(
        store.load_dem(project).await.map_err(bp_exp::err)?.ok_or_else(|| format!("project {project} has no terrain loaded: open it in the app and load the terrain"))?,
    ))
}

fn print_summary(s: &bp_sim::Summary, timing_s: f64) {
    eprintln!(
        "P(protect) {:.3} [{:.3}, {:.3}] over {} trials; mean leaked {:.2}, residual (RF-immune) {:.2}; {:.1} s ({:.0} trials/s)",
        s.p_protect,
        s.ci95[0],
        s.ci95[1],
        s.trials,
        s.mean_leaked,
        s.mean_residual,
        timing_s,
        s.trials as f64 / timing_s.max(1e-9)
    );
}

async fn run(cli: Cli) -> Result<(), String> {
    match cli.command {
        Command::Simulate { config, project, trials, seed, record, out, store: record_run } => {
            let doc = read_doc(&config)?;
            let bp = doc.bullet_proof.as_ref().ok_or("the document has no `bullet_proof` member (a placement-only export cannot be simulated)")?;
            let mut settings = bp.simulation.clone().ok_or("the document has no simulation settings")?;
            settings.trials = trials.unwrap_or(settings.trials);
            settings.seed = seed.unwrap_or(settings.seed);
            settings.record_trials = record.unwrap_or(if record_run { settings.record_trials } else { 0 });
            let project = project.or_else(|| bp.terrain.project_id.clone()).ok_or("no terrain: give --project")?;
            let store = connect().await?;
            let dem = load_dem(&store, &project).await?;
            let inputs = sim::inputs_from_doc(&doc)?;

            if record_run {
                let r = sim::run_inputs(&store, dem, &project, inputs, &settings, MAX_CLI_TRIALS, Arc::new(AtomicBool::new(false)), |_, _| {}).await?;
                let result = r.result.clone().unwrap_or_default();
                let s = &result["summary"];
                eprintln!("P(protect) {} [{}, {}] over {} trials", s["p_protect"], s["ci95"][0], s["ci95"][1], s["trials"]);
                eprintln!("recorded as run {} in project {project}", r.id);
                let mut d = doc.clone();
                d.results = Some(result);
                return write(out.as_deref(), &d.to_pretty());
            }

            sim::check(&dem, &inputs, &settings, MAX_CLI_TRIALS)?;
            let t0 = std::time::Instant::now();
            let s2 = settings.clone();
            let i2 = inputs.clone();
            let trials = tokio::task::spawn_blocking(move || sim::compute(&dem, &i2, &s2, &AtomicBool::new(false), &|_| {})).await.map_err(bp_exp::err)??;
            let timing_s = t0.elapsed().as_secs_f64();
            let summary = bp_sim::summarise(&trials.iter().map(|(_, t)| t.clone()).collect::<Vec<_>>());
            print_summary(&summary, timing_s);
            let mut d = doc.clone();
            d.results = Some(sim::result_json(&inputs, &settings, &trials, timing_s));
            d.provenance = Some(serde_json::json!({
                "software": bp_exp::software(),
                "config": config,
                "terrain_project": project,
                "seed": settings.seed.to_string(),
                "generated_at": chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
            }));
            match out {
                Some(p) => write(Some(&p), &d.to_pretty()),
                None => Ok(()),
            }
        }
        Command::Batch { manifest, out, project } => {
            let m = batch::Manifest::read(&manifest)?;
            let dir = manifest.parent().unwrap_or(Path::new("."));
            let prepared = m.prepare(dir, project.as_deref())?;
            let store = connect().await?;
            let mut dems = HashMap::new();
            for p in &prepared {
                if !dems.contains_key(&p.project) {
                    dems.insert(p.project.clone(), load_dem(&store, &p.project).await?);
                }
            }
            let n = prepared.len();
            let total: usize = prepared.iter().map(|p| p.settings.trials).sum();
            eprintln!("{n} samples, {total} trials");
            let t0 = std::time::Instant::now();
            let threads = cli.threads;
            let outcomes = tokio::task::spawn_blocking(move || batch::run(prepared, &dems, threads, &|done| eprint!("\r{done}/{n} samples"))).await.map_err(bp_exp::err)??;
            let secs = t0.elapsed().as_secs_f64();
            eprintln!("\r{n} samples, {total} trials in {secs:.1} s ({:.0} trials/s)", total as f64 / secs.max(1e-9));

            let stem = manifest.file_stem().and_then(|s| s.to_str()).unwrap_or("batch");
            let out = out.unwrap_or_else(|| dir.join(format!("{stem}-out")));
            std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
            for o in &outcomes {
                write(Some(&out.join(format!("sample-{:05}.geojson", o.index))), &o.doc.to_pretty())?;
            }
            write(Some(&out.join("summary.csv")), &batch::summary_csv(&outcomes))?;
            eprintln!("written to {}", out.display());
            Ok(())
        }
        Command::Export { project, placement, settings, out } => {
            let simulation = match settings {
                Some(p) => Some(serde_json::from_str(&std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?).map_err(|e| format!("{}: {e}", p.display()))?),
                None => None,
            };
            let store = connect().await?;
            let dem = load_dem(&store, &project).await?;
            write(out.as_deref(), &doc::project_doc(&store, &dem, &project, simulation, None, placement).await?.to_pretty())
        }
        Command::Import { project, config, replace } => {
            let d = read_doc(&config)?;
            let store = connect().await?;
            let r = doc::import_doc(&store, &project, &d, replace, MAX_CLI_TRIALS).await?;
            eprintln!("imported {} nodes, {} areas, {} launch sites in {} layers", r.nodes, r.areas, r.launch_sites, r.layers);
            for n in r.notes {
                eprintln!("note: {n}");
            }
            Ok(())
        }
        Command::Schema => write(None, &serde_json::to_string_pretty(&bp_doc::schema()).unwrap_or_default()),
    }
}

fn main() {
    let cli = Cli::parse();
    if cli.threads > 0 {
        let _ = rayon::ThreadPoolBuilder::new().num_threads(cli.threads).build_global();
    }
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("tokio runtime");
    if let Err(e) = rt.block_on(run(cli)) {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}
