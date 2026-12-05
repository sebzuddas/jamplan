// Hide the console window on Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod doc;
mod features;
mod import;
mod layers;
mod opt;
mod sim;
mod rf;
mod state;
mod tiles;

use bp_geo::{LonLat, extent};
use bp_net::Net;
use bp_store::Project;
use serde::Serialize;
use state::{AppState, err};
use tauri::Manager;
use tracing_subscriber::Layer as _;

#[derive(Serialize)]
struct BackendStatus {
    version: &'static str,
    db_ok: bool,
    db_error: Option<String>,
    offline: bool,
}

#[tauri::command]
async fn backend_status(state: tauri::State<'_, AppState>) -> Result<BackendStatus, String> {
    let db = state.store().await;
    Ok(BackendStatus {
        version: env!("CARGO_PKG_VERSION"),
        db_ok: db.is_ok(),
        db_error: db.err(),
        offline: state.net.is_offline(),
    })
}

/// Front-end errors and warnings, forwarded so they appear in the terminal log.
#[tauri::command]
fn frontend_log(level: String, message: String) {
    match level.as_str() {
        "error" => tracing::error!(target: "frontend", "{message}"),
        "warn" => tracing::warn!(target: "frontend", "{message}"),
        _ => tracing::info!(target: "frontend", "{message}"),
    }
}

/// Create a site (MAP-001): a square extent around a centre, persisted as a project.
/// Invalid input is rejected with a stated reason, never clamped.
#[tauri::command]
async fn create_site(
    state: tauri::State<'_, AppState>,
    name: String,
    lon: f64,
    lat: f64,
    extent_km: f64,
) -> Result<Project, String> {
    let center = LonLat { lon, lat };
    extent::validate_site(center, extent_km)?;
    let name = name.trim();
    let name = if name.is_empty() { format!("Site {lat:.4}, {lon:.4}") } else { name.to_owned() };
    let bbox = extent::square_bbox(center, extent_km);
    let store = state.store().await?;
    store.create_project(&name, center, bbox, extent_km).await.map_err(err)
}

/// Resize a site (drag handles on the map). Each side 0.5 to 25 km; rejected, not clamped.
#[tauri::command]
async fn set_site_extent(
    state: tauri::State<'_, AppState>,
    id: String,
    west: f64,
    south: f64,
    east: f64,
    north: f64,
) -> Result<Project, String> {
    let b = bp_geo::BBox { west, south, east, north };
    let (w, h) = extent::validate_bbox(b)?;
    state.store().await?.set_extent(&id, b, w, h).await.map_err(err)
}

#[tauri::command]
async fn list_projects(state: tauri::State<'_, AppState>) -> Result<Vec<Project>, String> {
    state.store().await?.list_projects().await.map_err(err)
}

#[tauri::command]
async fn open_project(state: tauri::State<'_, AppState>, id: String) -> Result<Project, String> {
    state
        .store()
        .await?
        .get_project(&id)
        .await
        .map_err(err)?
        .ok_or_else(|| format!("no project with id {id}"))
}

/// Log to stderr; debug builds also append to `<temp>/bullet-proof-dev.log`, so the log
/// (including forwarded front-end errors) can be read without the terminal.
fn init_logging() {
    use tracing_subscriber::{EnvFilter, fmt, layer::SubscriberExt, util::SubscriberInitExt};
    let filter = || EnvFilter::try_from_default_env().unwrap_or_else(|_| "info,sqlx=warn".into());
    let file = cfg!(debug_assertions)
        .then(|| std::fs::OpenOptions::new().create(true).append(true).open(std::env::temp_dir().join("bullet-proof-dev.log")).ok())
        .flatten()
        .map(|f| fmt::layer().with_ansi(false).with_writer(std::sync::Mutex::new(f)).with_filter(filter()));
    tracing_subscriber::registry().with(fmt::layer().with_filter(filter())).with(file).init();
}

fn main() {
    init_logging();

    let net = Net::from_env().expect("building HTTP client");
    tauri::Builder::default()
        .setup(move |app| {
            app.manage(AppState::new(net));
            // Warm the database connection (and run migrations) without blocking the window.
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                match handle.state::<AppState>().store().await {
                    Ok(_) => tracing::info!("PostGIS connected, migrations applied"),
                    Err(e) => tracing::warn!("PostGIS unavailable: {e}"),
                }
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            backend_status,
            frontend_log,
            create_site,
            set_site_extent,
            list_projects,
            open_project,
            tiles::tile,
            tiles::elevation_at,
            layers::layer_summary,
            layers::load_layers,
            features::list_user_layers,
            features::update_user_layer,
            features::delete_user_layer,
            features::update_osm_feature,
            features::get_layer_state,
            features::set_layer_state,
            import::import_layer,
            rf::list_archetypes,
            rf::list_nodes,
            rf::create_node,
            rf::update_node,
            rf::move_node,
            rf::building_height_at,
            rf::delete_node,
            rf::engine_status,
            rf::compute_coverage,
            rf::coverage_at,
            rf::preview_node,
            rf::cross_section,
            rf::list_bands,
            rf::create_band,
            rf::delete_band,
            rf::set_layer_role,
            rf::keepout_zones,
            rf::update_keepout,
            rf::regenerate_keepout,
            opt::optimise_placement,
            opt::cancel_optimisation,
            opt::list_runs,
            opt::run_iterations,
            opt::delete_run,
            opt::save_layout_as_nodes,
            opt::score_layout,
            sim::simulate,
            doc::export_scenario,
            doc::export_layout,
            doc::import_scenario,
            doc::save_download,
            doc::scenario_settings,
            sim::cancel_simulation,
            sim::list_sim_runs,
            sim::sim_trace,
            sim::drone_profiles,
            features::list_features,
            features::create_feature,
            features::update_feature,
            features::delete_feature,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Bullet Proof");
}

