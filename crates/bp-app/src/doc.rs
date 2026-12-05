//! Scenario documents (SCN-009, SCN-010, INT-007 to INT-014): export a project, its node placement
//! or an optimised layout as GeoJSON, and import a document into a project. The work is in
//! `bp_exp::doc`, shared with the `bp` CLI.

use crate::opt::run_settings;
use crate::state::{AppState, err};
use bp_exp::doc::{Imported, NodeIn, import_doc, node_features, project_doc, wrap};
use bp_geo::LonLat;
use bp_opt::Site;
use bp_sim::SimSettings;
use serde_json::Value;

/// The project as a scenario document (pretty JSON): nodes, mission layers, launch sites and the
/// given settings; or, with `placement_only`, the nodes alone (INT-014).
#[tauri::command]
pub async fn export_scenario(
    state: tauri::State<'_, AppState>,
    project: String,
    placement_only: bool,
    simulation: Option<SimSettings>,
    optimiser: Option<Value>,
) -> Result<String, String> {
    crate::layers::ensure_geoid(&state, &project).await?;
    let store = state.store().await?;
    let dem = state.dem(&project).await?.ok_or("the terrain (DEM) is not loaded yet")?;
    Ok(project_doc(store, &dem, &project, simulation, optimiser, placement_only).await?.to_pretty())
}

/// An optimised layout (INT-009) as a placement document: one node of the run's archetype per
/// switched-on site, on the roof under it when the run used roofs. `layout` is the edited layout,
/// if the sites were moved by hand.
#[tauri::command]
pub async fn export_layout(state: tauri::State<'_, AppState>, project: String, run: String, layout: Option<Vec<Site>>) -> Result<String, String> {
    crate::layers::ensure_geoid(&state, &project).await?;
    let store = state.store().await?;
    let dem = state.dem(&project).await?.ok_or("the terrain (DEM) is not loaded yet")?;
    let r = store.get_run(&run).await.map_err(err)?;
    let settings = run_settings(&r)?;
    let sites: Vec<Site> = match layout {
        Some(l) => l,
        None => serde_json::from_value(r.result.as_ref().ok_or("the run has no result")?["best"].clone()).map_err(err)?,
    };
    let mut nodes = Vec::new();
    for (i, s) in sites.iter().filter(|s| s.on).enumerate() {
        let at = LonLat { lon: s.lon, lat: s.lat };
        let mut spec = bp_world::archetype(&settings.archetype).ok_or_else(|| format!("unknown archetype {}", settings.archetype))?;
        spec.mount_m = if settings.siting.use_roofs { crate::rf::mount_at(store, &project, spec.platform, at).await? } else { 0.0 };
        nodes.push(NodeIn { id: format!("layout-{}", i + 1), name: format!("Layout node {}", i + 1), archetype: Some(settings.archetype.clone()), at, spec });
    }
    if nodes.is_empty() {
        return Err("the layout has no switched-on nodes".into());
    }
    let features = node_features(store, &dem, &project, &nodes).await?;
    Ok(wrap(store, &project, features, None, Some(r.settings.clone())).await?.placement().to_pretty())
}

/// Import a scenario document into the project: nodes, mission layers and launch sites. Nothing is
/// imported unless all of it can be. Returns what was created and the document's simulation
/// settings, which the Simulate panel takes over.
#[tauri::command]
pub async fn import_scenario(state: tauri::State<'_, AppState>, project: String, text: String, replace: bool) -> Result<Imported, String> {
    let doc = bp_doc::Document::parse(&text)?;
    import_doc(state.store().await?, &project, &doc, replace, crate::sim::MAX_APP_TRIALS).await
}

/// Simulation settings alone, without importing anything else (the Import menu's "Simulation
/// settings"): from a scenario document, or from a bare settings file (Export ▸ Simulation settings).
#[tauri::command]
pub fn scenario_settings(text: String) -> Result<SimSettings, String> {
    let settings = match serde_json::from_str::<SimSettings>(&text) {
        Ok(s) => s,
        Err(_) => bp_doc::Document::parse(&text)?.bullet_proof.and_then(|bp| bp.simulation).ok_or("the document has no simulation settings")?,
    };
    let problems = settings.problems(crate::sim::MAX_APP_TRIALS);
    if problems.is_empty() { Ok(settings) } else { Err(problems.join("; ")) }
}

/// Save text into the user's Downloads folder under `filename` (a free name: " (2)" and so on is
/// added when it is taken); returns the path written. The webview cannot download a Blob on every
/// platform, so exports are saved here.
#[tauri::command]
pub fn save_download(app: tauri::AppHandle, filename: String, text: String) -> Result<String, String> {
    use tauri::Manager;
    let dir = app.path().download_dir().map_err(err)?;
    let name = std::path::Path::new(&filename).file_name().and_then(|n| n.to_str()).filter(|n| !n.is_empty()).ok_or("no file name")?.to_owned();
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) => (s.to_owned(), format!(".{e}")),
        None => (name.clone(), String::new()),
    };
    let mut path = dir.join(&name);
    let mut k = 2;
    while path.exists() {
        path = dir.join(format!("{stem} ({k}){ext}"));
        k += 1;
    }
    std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(path.display().to_string())
}

#[cfg(test)]
mod tests {
    use crate::state::AppState;

    /// A project whose terrain predates the geoid (ADR-0015) gets one on its first export (opt-in):
    ///   BP_GEOID_PROJECT=<project id> cargo test -p bp-app -- --ignored --nocapture geoid_backfill
    #[tokio::test]
    #[ignore]
    async fn geoid_backfill() {
        let project = std::env::var("BP_GEOID_PROJECT").expect("set BP_GEOID_PROJECT");
        let state = AppState::new(bp_net::Net::from_env().unwrap());
        crate::layers::ensure_geoid(&state, &project).await.unwrap();
        let store = state.store().await.unwrap();
        assert!(store.has_geoid(&project).await.unwrap());
        let dem = state.dem(&project).await.unwrap().expect("DEM");
        let text = bp_exp::doc::project_doc(store, &dem, &project, None, None, true).await.unwrap().to_pretty();
        eprintln!("placement export: {} bytes", text.len());
    }
}
