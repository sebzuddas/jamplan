//! Fetching a project's layers into the local store, with progress events for the Layers panel.

use crate::state::{AppState, err};
use crate::tiles::cached_or_fetch;
use bp_geo::BBox;
use bp_net::sources;
use bp_store::{DemSummary, ImageryScene, OsmCounts, Project, SceneRef};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

/// Layers the backend fetches. The basemap is fetched on demand only (OSM tile policy).
pub const FETCHED: [&str; 3] = ["dem", "osm", "imagery"];

/// Terrain is fetched this far beyond the site on every side: no edge wall in 3D, and the RF
/// engine sees hills outside the site that can block or reflect signals.
pub const DEM_MARGIN_KM: f64 = 5.0;

/// Imagery is pre-fetched over the site for these zooms so it is available offline (MAP-002).
const IMAGERY_PREFETCH_ZOOMS: std::ops::RangeInclusive<u8> = 10..=15;

#[derive(Clone, Serialize)]
struct Progress<'a> {
    project_id: &'a str,
    layer: &'a str,
    /// loading | ready | failed | offline
    state: &'a str,
    message: String,
    done: u32,
    total: u32,
}

fn emit(app: &AppHandle, project: &str, layer: &str, state: &str, message: impl Into<String>, done: u32, total: u32) {
    let p = Progress { project_id: project, layer, state, message: message.into(), done, total };
    if let Err(e) = app.emit("layer_progress", p) {
        tracing::warn!("emitting progress: {e}");
    }
}

#[derive(Serialize)]
pub struct LayerSummary {
    /// Area each layer was last fetched for (absent: unknown, fetch again).
    extents: std::collections::BTreeMap<String, bp_geo::BBox>,
    dem: Option<DemSummary>,
    /// Lowest and highest valid DEM height [m], for the elevation colour ramp.
    dem_range: Option<(f32, f32)>,
    osm: OsmCounts,
    imagery: Option<ImageryScene>,
}

/// What is already cached for a project.
#[tauri::command]
pub async fn layer_summary(state: tauri::State<'_, AppState>, project: String) -> Result<LayerSummary, String> {
    let store = state.store().await?;
    let dem_range = state.dem(&project).await?.and_then(|d| {
        let mut it = d.grids.iter().flat_map(|g| g.data.iter().copied()).filter(|v| !v.is_nan());
        let first = it.next()?;
        Some(it.fold((first, first), |(lo, hi), v| (lo.min(v), hi.max(v))))
    });
    Ok(LayerSummary {
        extents: store.layer_extents(&project).await.map_err(err)?,
        dem_range,
        dem: store.dem_summary(&project).await.map_err(err)?,
        osm: store.osm_counts(&project).await.map_err(err)?,
        imagery: store.imagery_scene(&project).await.map_err(err)?,
    })
}

/// Start fetching the given layers (default: all) in the background. Progress arrives as
/// `layer_progress` events; the command returns immediately.
#[tauri::command]
pub async fn load_layers(
    app: AppHandle,
    state: tauri::State<'_, AppState>,
    project: String,
    layers: Option<Vec<String>>,
    full: Option<bool>,
) -> Result<(), String> {
    let full = full.unwrap_or(false);
    let p = state.store().await?.get_project(&project).await.map_err(err)?.ok_or_else(|| format!("no project {project}"))?;
    let layers = layers.unwrap_or_else(|| FETCHED.iter().map(|s| s.to_string()).collect());
    for layer in layers {
        let (app, p) = (app.clone(), p.clone());
        tauri::async_runtime::spawn(async move {
            let state = app.state::<AppState>();
            if state.net.is_offline() {
                emit(&app, &p.id, &layer, "offline", "offline: using cached data only", 0, 0);
                return;
            }
            emit(&app, &p.id, &layer, "loading", "starting", 0, 0);
            let result = match layer.as_str() {
                "dem" => load_dem(&app, &state, &p).await,
                "osm" => load_osm(&app, &state, &p, full).await,
                "imagery" => load_imagery(&app, &state, &p).await,
                other => Err(format!("unknown layer {other}")),
            };
            let store = state.store().await.ok();
            match result {
                Ok(msg) => {
                    if let Some(s) = store { let _ = s.log_fetch(&p.id, &layer, "done", None).await; }
                    emit(&app, &p.id, &layer, "ready", msg, 1, 1);
                }
                Err(e) => {
                    tracing::warn!("loading {layer} for {}: {e}", p.id);
                    if let Some(s) = store { let _ = s.log_fetch(&p.id, &layer, "failed", Some(&e)).await; }
                    emit(&app, &p.id, &layer, "failed", e, 0, 0);
                }
            }
        });
    }
    Ok(())
}

async fn load_dem(app: &AppHandle, state: &AppState, p: &Project) -> Result<String, String> {
    let clip = bp_geo::extent::expand_km(p.bbox, DEM_MARGIN_KM);
    let tiles = sources::glo30_tiles(clip);
    let total = tiles.len() as u32;
    let mut got = Vec::new();
    let store = state.store().await?;
    for (i, t) in tiles.iter().enumerate() {
        if let Some(bytes) = store.get_source_file(&t.url).await.map_err(err)? {
            got.push((t.name.clone(), bytes));
            continue;
        }
        emit(app, &p.id, "dem", "loading", format!("downloading {} (~30 MB)", t.name), i as u32, total);
        match state.net.get_bytes_opt(&t.url).await.map_err(err)? {
            Some(bytes) => {
                store.put_source_file(&t.url, &bytes).await.map_err(err)?;
                got.push((t.name.clone(), bytes));
            }
            None => tracing::info!("{} does not exist (open sea); treated as 0 m", t.name),
        }
    }
    emit(app, &p.id, "dem", "loading", "clipping and storing", total, total);
    store.replace_dem(&p.id, clip, &got).await.map_err(err)?;
    store.set_layer_extent(&p.id, "dem", clip).await.map_err(err)?;
    state.forget_dem().await;
    // The geoid comes with the terrain: GLO-30 heights are above EGM2008 (A37, INT-012).
    emit(app, &p.id, "dem", "loading", "geoid (EGM2008)", total, total);
    load_geoid(state, &p.id, clip, |m| emit(app, &p.id, "dem", "loading", m, total, total)).await?;
    let res = store.dem_summary(&p.id).await.map_err(err)?.and_then(|s| s.resolution_m);
    Ok(match res {
        Some((dx, dy)) => format!("GLO-30, {dx:.0} m × {dy:.0} m cells"),
        None => "no land in extent (sea level assumed)".into(),
    })
}

/// Give the project a geoid raster if it has none: projects whose terrain was loaded before
/// ADR-0015 have the DEM but no geoid, and exports need it (INT-012). Clipped to the DEM's extent.
pub(crate) async fn ensure_geoid(state: &AppState, project: &str) -> Result<(), String> {
    let store = state.store().await?;
    if store.has_geoid(project).await.map_err(err)? {
        return Ok(());
    }
    let clip = store.layer_extents(project).await.map_err(err)?.get("dem").copied().ok_or("the terrain (DEM) is not loaded yet")?;
    tracing::info!("project {project} has no geoid raster; clipping EGM2008 now");
    load_geoid(state, project, clip, |m| tracing::info!("{m}")).await
}

/// Clip the EGM2008 grid into the project, downloading it first if it is not cached (ADR-0015).
pub(crate) async fn load_geoid(state: &AppState, project: &str, clip: bp_geo::BBox, progress: impl Fn(String)) -> Result<(), String> {
    let store = state.store().await?;
    let url = sources::egm2008_url();
    let grid = match store.get_source_file(&url).await.map_err(err)? {
        Some(b) => b,
        None => {
            if state.net.is_offline() {
                return Err("the EGM2008 geoid grid is not cached and the app is offline".into());
            }
            progress("downloading the EGM2008 geoid grid (~80 MB, once)".into());
            let b = state.net.get_bytes(&url).await.map_err(err)?;
            store.put_source_file(&url, &b).await.map_err(err)?;
            b
        }
    };
    store.replace_geoid(project, clip, &grid).await.map_err(err)
}

/// OSM for the site. When the site grew and `full` is not asked for, only the added strips are
/// fetched and merged (smaller Overpass queries; existing features and edits stay).
async fn load_osm(app: &AppHandle, state: &AppState, p: &Project, full: bool) -> Result<String, String> {
    let store = state.store().await?;
    let old = store.layer_extents(&p.id).await.map_err(err)?.get("osm").copied();
    let regions = match old {
        Some(o) if !full => bp_geo::extent::strips(p.bbox, o),
        _ => vec![p.bbox],
    };
    let replace = regions.len() == 1 && regions[0] == p.bbox;
    let n = regions.len() as u32;
    for (k, r) in regions.iter().enumerate() {
        let what = if replace { "querying Overpass".to_owned() } else { format!("querying Overpass for added strip {}/{n}", k + 1) };
        emit(app, &p.id, "osm", "loading", what, k as u32, n + 1);
        let json = sources::fetch_overpass(&state.net, *r).await.map_err(err)?;
        let features = tauri::async_runtime::spawn_blocking(move || bp_geo::osm::parse_overpass(&json))
            .await
            .map_err(err)?
            .map_err(err)?;
        if replace {
            store.replace_osm(&p.id, &features).await.map_err(err)?;
        } else {
            store.merge_osm(&p.id, &features).await.map_err(err)?;
        }
    }
    store.set_layer_extent(&p.id, "osm", p.bbox).await.map_err(err)?;
    let c = store.osm_counts(&p.id).await.map_err(err)?;
    Ok(format!("{} roads, {} buildings, {} power, {} vegetation", c.roads, c.buildings, c.power, c.vegetation))
}

async fn load_imagery(app: &AppHandle, state: &AppState, p: &Project) -> Result<String, String> {
    emit(app, &p.id, "imagery", "loading", "searching Sentinel-2 scenes", 0, 0);
    let scene = match sources::find_sentinel2(&state.net, p.bbox, 90, 20.0).await.map_err(err)? {
        Some(s) => s,
        None => match sources::find_sentinel2(&state.net, p.bbox, 365, 50.0).await.map_err(err)? {
            Some(s) => s,
            None => return Err("no Sentinel-2 scene found in the last year".into()),
        },
    };
    let store = state.store().await?;
    store
        .set_imagery_scene(&p.id, &SceneRef {
            provider: &scene.provider,
            item_id: &scene.item_id,
            acquired_at: &scene.acquired_at,
            cloud_cover: scene.cloud_cover,
            bounds: scene.bounds,
            tile_template: &scene.tile_template,
        })
        .await
        .map_err(err)?;

    store.set_layer_extent(&p.id, "imagery", p.bbox).await.map_err(err)?;
    let key = format!("s2/{}", scene.item_id);
    let tiles: Vec<(u8, u32, u32)> = IMAGERY_PREFETCH_ZOOMS
        .flat_map(|z| bp_geo::tile::tiles_covering(p.bbox, z).into_iter().map(move |(x, y)| (z, x, y)))
        .collect();
    let total = tiles.len() as u32;
    for (i, &(z, x, y)) in tiles.iter().enumerate() {
        if i % 8 == 0 {
            emit(app, &p.id, "imagery", "loading", format!("caching tiles {i}/{total}"), i as u32, total);
        }
        cached_or_fetch(state, &key, (z, x, y), false, |z, x, y| sources::fill(&scene.tile_template, z, x, y)).await?;
    }
    Ok(format!(
        "Sentinel-2 {} ({:.0} % cloud){}",
        &scene.acquired_at[..10],
        scene.cloud_cover,
        if covers(scene.bounds, p.bbox) { "" } else { ", partial cover" }
    ))
}

fn covers(s: BBox, b: BBox) -> bool {
    s.west <= b.west && s.south <= b.south && s.east >= b.east && s.north >= b.north
}
