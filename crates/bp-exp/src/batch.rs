//! Manifest batches (SCN-013, SIM-016, SIM-018): many scenario documents, each with optional
//! parameter overrides, run headless on a bounded thread pool. Output order is fixed by sample
//! index, and each trial's seed comes from the sample's seed and the trial index alone, so the
//! results are identical at any thread count.
//!
//! The manifest:
//! ```json
//! { "method": "list", "seed": 7,
//!   "samples": [ { "index": 0, "config": "base.geojson", "params": { "trials": 500, "scenario": { "standoff_m": 150 } } } ] }
//! ```
//! `config` is relative to the manifest. `params` is merged into the document's
//! `bullet_proof.simulation` (objects merged key by key, anything else replaced). A sample's seed is
//! its `params.seed`, else the manifest's (so samples share common random numbers), else the
//! document's.

use crate::sim::{Inputs, compute, inputs_from_doc, result_json};
use bp_doc::Document;
use bp_sim::SimSettings;
use bp_terrain::Dem;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

/// Most trials per sample in a batch.
pub const MAX_BATCH_TRIALS: usize = 1_000_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Manifest {
    /// Only `list` in this slice (SCN-013 sampling methods later).
    pub method: String,
    #[serde(default)]
    pub seed: Option<u64>,
    /// Hash of the base config the samples vary, when the manifest was generated from one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_config_hash: Option<String>,
    pub samples: Vec<Sample>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Sample {
    pub index: usize,
    pub config: PathBuf,
    #[serde(default)]
    pub params: Option<Value>,
}

/// A sample ready to run: its document and its settings after the overrides.
pub struct Prepared {
    pub index: usize,
    pub config: PathBuf,
    pub doc: Document,
    pub settings: SimSettings,
    /// The local project whose terrain it runs on.
    pub project: String,
}

/// Merge `patch` into `base`: objects key by key, anything else replaced.
pub fn merge(base: &mut Value, patch: &Value) {
    match (base, patch) {
        (Value::Object(b), Value::Object(p)) => {
            for (k, v) in p {
                merge(b.entry(k.clone()).or_insert(Value::Null), v);
            }
        }
        (b, p) => *b = p.clone(),
    }
}

impl Manifest {
    pub fn read(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let m: Manifest = serde_json::from_str(&text).map_err(|e| format!("{}: not a batch manifest: {e}", path.display()))?;
        if m.method != "list" {
            return Err(format!("manifest method {:?} is not supported yet; use \"list\"", m.method));
        }
        let mut seen = std::collections::BTreeSet::new();
        if let Some(i) = m.samples.iter().find(|s| !seen.insert(s.index)) {
            return Err(format!("sample index {} is used twice", i.index));
        }
        Ok(m)
    }

    /// Read every sample's document and apply its overrides. `project` replaces the documents'
    /// own `terrain.project_id`. Every problem of every sample is stated together.
    pub fn prepare(&self, dir: &Path, project: Option<&str>) -> Result<Vec<Prepared>, String> {
        let mut cache: HashMap<PathBuf, Document> = HashMap::new();
        let (mut out, mut problems) = (Vec::new(), Vec::new());
        for s in &self.samples {
            let path = dir.join(&s.config);
            let doc = match cache.get(&path) {
                Some(d) => d.clone(),
                None => match std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|t| Document::parse(&t)) {
                    Ok(d) => {
                        cache.insert(path.clone(), d.clone());
                        d
                    }
                    Err(e) => {
                        problems.push(format!("sample {}: {}: {e}", s.index, path.display()));
                        continue;
                    }
                },
            };
            match prepare_one(s, &doc, self.seed, project) {
                Ok((settings, project)) => out.push(Prepared { index: s.index, config: s.config.clone(), doc, settings, project }),
                Err(e) => problems.push(format!("sample {}: {e}", s.index)),
            }
        }
        if problems.is_empty() { Ok(out) } else { Err(problems.join("\n")) }
    }
}

fn prepare_one(s: &Sample, doc: &Document, manifest_seed: Option<u64>, project: Option<&str>) -> Result<(SimSettings, String), String> {
    let bp = doc.bullet_proof.as_ref().ok_or("the document has no `bullet_proof` member (a placement-only export cannot be simulated)")?;
    let mut v = match &bp.simulation {
        Some(sim) => serde_json::to_value(sim).map_err(|e| e.to_string())?,
        None => return Err("the document has no simulation settings".into()),
    };
    if let Some(seed) = manifest_seed {
        v["seed"] = json!(seed);
    }
    if let Some(p) = &s.params {
        merge(&mut v, p);
    }
    let settings: SimSettings = serde_json::from_value(v).map_err(|e| format!("params: {e}"))?;
    let problems = settings.problems(MAX_BATCH_TRIALS);
    if !problems.is_empty() {
        return Err(problems.join("; "));
    }
    let project = project.map(str::to_owned).or_else(|| bp.terrain.project_id.clone()).ok_or("no terrain: give --project or a document with terrain.project_id")?;
    Ok((settings, project))
}

/// One sample's outcome.
pub struct Outcome {
    pub index: usize,
    pub config: PathBuf,
    pub settings: SimSettings,
    /// The input document with `results` and `provenance` added.
    pub doc: Document,
    pub summary: bp_sim::Summary,
    pub timing_s: f64,
}

/// Run prepared samples on `threads` threads (0: one per core). `dems` holds each project's
/// terrain. `progress(done_samples)` follows the samples.
pub fn run(prepared: Vec<Prepared>, dems: &HashMap<String, Arc<Dem>>, threads: usize, progress: &(dyn Fn(usize) + Sync)) -> Result<Vec<Outcome>, String> {
    let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build().map_err(|e| e.to_string())?;
    let done = std::sync::atomic::AtomicUsize::new(0);
    let cancel = AtomicBool::new(false);
    pool.install(|| {
        prepared
            .into_par_iter()
            .map(|p| {
                let dem = dems.get(&p.project).ok_or_else(|| format!("sample {}: no terrain for project {}", p.index, p.project))?;
                let inputs: Inputs = inputs_from_doc(&p.doc).map_err(|e| format!("sample {}: {e}", p.index))?;
                crate::sim::check(dem, &inputs, &p.settings, MAX_BATCH_TRIALS).map_err(|e| format!("sample {}: {e}", p.index))?;
                let t0 = std::time::Instant::now();
                let trials = compute(dem, &inputs, &p.settings, &cancel, &|_| {})?;
                let timing_s = t0.elapsed().as_secs_f64();
                let mut result = result_json(&inputs, &p.settings, &trials, timing_s);
                let summary = bp_sim::summarise(&trials.iter().map(|(_, t)| t.clone()).collect::<Vec<_>>());
                // Drop per-trial drone details: documents stay small (score only, STO-005).
                if let Some(Value::Array(ts)) = result.get_mut("trials") {
                    ts.iter_mut().for_each(|t| t["drones"] = Value::Null);
                }
                let mut doc = p.doc;
                if let Some(bp) = doc.bullet_proof.as_mut() {
                    bp.simulation = Some(p.settings.clone());
                }
                doc = Document::new(doc.features, doc.bullet_proof, doc.properties);
                doc.results = Some(result);
                doc.provenance = Some(json!({
                    "software": crate::software(),
                    "sample_index": p.index,
                    "config": p.config,
                    "terrain_project": p.project,
                    "seed": p.settings.seed.to_string(),
                    "generated_at": chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
                }));
                progress(done.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1);
                Ok(Outcome { index: p.index, config: p.config, settings: p.settings, doc, summary, timing_s })
            })
            .collect::<Result<Vec<_>, String>>()
    })
    .map(|mut v| {
        v.sort_by_key(|o| o.index);
        v
    })
}

/// The batch summary, one row per sample in index order. Timings are left out so the file is
/// identical at any thread count.
pub fn summary_csv(outcomes: &[Outcome]) -> String {
    let mut s = String::from("index,config,trials,seed,p_protect,ci95_lo,ci95_hi,p_protect_all,mean_leaked,mean_residual\n");
    for o in outcomes {
        let m = &o.summary;
        let config = o.config.display().to_string().replace('"', "\"\"");
        s.push_str(&format!(
            "{},\"{}\",{},{},{:.6},{:.6},{:.6},{:.6},{:.6},{:.6}\n",
            o.index, config, m.trials, o.settings.seed, m.p_protect, m.ci95[0], m.ci95[1], m.p_protect_all, m.mean_leaked, m.mean_residual
        ));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merge_overrides_nested_keys() {
        let mut base = json!({ "trials": 10, "scenario": { "standoff_m": 100, "wind_m_s": 3 } });
        merge(&mut base, &json!({ "trials": 500, "scenario": { "standoff_m": 150 } }));
        assert_eq!(base, json!({ "trials": 500, "scenario": { "standoff_m": 150, "wind_m_s": 3 } }));
    }
}
