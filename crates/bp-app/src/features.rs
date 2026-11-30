//! Commands for user layers and features, OSM feature edits and the layer tree state.

use crate::state::{AppState, err};
use bp_store::{UserFeature, UserLayer};
use serde::Serialize;
use serde_json::Value;

#[derive(Serialize)]
pub struct Drawn {
    layer: UserLayer,
    feature: UserFeature,
}

#[tauri::command]
pub async fn list_user_layers(state: tauri::State<'_, AppState>, project: String) -> Result<Vec<UserLayer>, String> {
    state.store().await?.list_user_layers(&project).await.map_err(err)
}

#[tauri::command]
pub async fn update_user_layer(
    state: tauri::State<'_, AppState>,
    id: String,
    name: Option<String>,
    visible: Option<bool>,
    opacity: Option<f64>,
    sort: Option<i32>,
) -> Result<UserLayer, String> {
    state.store().await?.update_user_layer(&id, name.as_deref(), visible, opacity, sort).await.map_err(err)
}

#[tauri::command]
pub async fn delete_user_layer(state: tauri::State<'_, AppState>, id: String) -> Result<(), String> {
    state.store().await?.delete_user_layer(&id).await.map_err(err)
}

#[tauri::command]
pub async fn list_features(state: tauri::State<'_, AppState>, project: String) -> Result<Vec<UserFeature>, String> {
    state.store().await?.list_features(&project).await.map_err(err)
}

#[tauri::command]
pub async fn create_feature(
    state: tauri::State<'_, AppState>,
    project: String,
    kind: String,
    name: String,
    geometry: Value,
) -> Result<Drawn, String> {
    let (layer, feature) = state.store().await?.create_feature(&project, &kind, &name, &geometry).await.map_err(err)?;
    Ok(Drawn { layer, feature })
}

#[tauri::command]
pub async fn update_feature(
    state: tauri::State<'_, AppState>,
    id: String,
    name: Option<String>,
    geometry: Option<Value>,
    properties: Option<Value>,
) -> Result<UserFeature, String> {
    state.store().await?.update_feature(&id, name.as_deref(), geometry.as_ref(), properties.as_ref()).await.map_err(err)
}

#[tauri::command]
pub async fn delete_feature(state: tauri::State<'_, AppState>, id: String) -> Result<(), String> {
    state.store().await?.delete_feature(&id).await.map_err(err)
}

/// Edit a generated (OSM) feature: height and/or tags.
#[tauri::command]
pub async fn update_osm_feature(state: tauri::State<'_, AppState>, id: i64, height_m: Option<f64>, tags: Option<Value>) -> Result<(), String> {
    state.store().await?.update_osm_feature(id, height_m, tags.as_ref()).await.map_err(err)
}

#[tauri::command]
pub async fn get_layer_state(state: tauri::State<'_, AppState>, project: String) -> Result<Value, String> {
    state.store().await?.layer_state(&project).await.map_err(err)
}

#[tauri::command]
pub async fn set_layer_state(state: tauri::State<'_, AppState>, project: String, layer_state: Value) -> Result<(), String> {
    state.store().await?.set_layer_state(&project, &layer_state).await.map_err(err)
}
