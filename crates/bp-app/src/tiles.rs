//! Tile serving for the map (the `bp://` protocol on the front end calls [`tile`]).
//! An empty body means "no tile"; the front end substitutes a transparent image.

use crate::state::{AppState, err};
use bp_net::sources;
use tauri::ipc::Response;

#[tauri::command]
pub async fn tile(
    state: tauri::State<'_, AppState>,
    layer: String,
    project: String,
    z: u8,
    x: u32,
    y: u32,
) -> Result<Response, String> {
    let bytes = match layer.as_str() {
        "basemap" => cached_or_fetch(&state, "basemap", (z, x, y), true, sources::basemap_url).await?,
        "dem" => match state.dem(&project).await? {
            Some(dem) => tauri::async_runtime::spawn_blocking(move || bp_terrain::terrarium::render_tile(&dem, z, x, y, 256))
                .await
                .map_err(err)?,
            None => Vec::new(),
        },
        "hillshade" => match state.dem(&project).await? {
            Some(dem) => tauri::async_runtime::spawn_blocking(move || bp_terrain::terrarium::render_hillshade(&dem, z, x, y, 256))
                .await
                .map_err(err)?,
            None => Vec::new(),
        },
        "vector" => state.store().await?.vector_tile(&project, z, x, y).await.map_err(err)?,
        "imagery" => match state.store().await?.imagery_scene(&project).await.map_err(err)? {
            Some(scene) => {
                let key = format!("s2/{}", scene.item_id);
                cached_or_fetch(&state, &key, (z, x, y), false, |z, x, y| sources::fill(&scene.tile_template, z, x, y)).await?
            }
            None => Vec::new(),
        },
        other => return Err(format!("unknown tile layer {other}")),
    };
    Ok(Response::new(bytes))
}

/// Serve from the cache; on a miss download (unless offline), store and serve.
/// Download failures give an empty tile rather than an error, so one bad tile does not break the map.
pub async fn cached_or_fetch(
    state: &AppState,
    key: &str,
    (z, x, y): (u8, u32, u32),
    basemap: bool,
    url: impl Fn(u8, u32, u32) -> String,
) -> Result<Vec<u8>, String> {
    let store = state.store().await?;
    if let Some((bytes, _)) = store.get_tile(key, z, x, y).await.map_err(err)? {
        return Ok(bytes);
    }
    if state.net.is_offline() {
        return Ok(Vec::new());
    }
    let _slot = if basemap { state.basemap_slots.acquire().await } else { state.fetch_slots.acquire().await }.map_err(err)?;
    let url = url(z, x, y);
    match state.net.get_bytes(&url).await {
        Ok(bytes) => {
            store.put_tile(key, (z, x, y), &bytes, "image/png", &url).await.map_err(err)?;
            Ok(bytes)
        }
        Err(e) => {
            tracing::warn!("tile {key}/{z}/{x}/{y}: {e}");
            Ok(Vec::new())
        }
    }
}

/// Elevation of the project's DEM at a point, if loaded.
#[tauri::command]
pub async fn elevation_at(state: tauri::State<'_, AppState>, project: String, lon: f64, lat: f64) -> Result<Option<f32>, String> {
    Ok(state.dem(&project).await?.and_then(|d| d.sample(bp_geo::LonLat { lon, lat })))
}
