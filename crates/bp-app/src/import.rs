//! Vector import (INT-001, MAP-009). GeoJSON is read natively; GeoPackage, zipped Shapefile, KML,
//! GPX and anything else GDAL reads are converted with `ogr2ogr` (ADR-0005), one layer at a time.

use crate::state::{AppState, err};
use bp_store::ImportReport;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;
use tauri::ipc::{InvokeBody, Request};

/// Import a file sent as the raw request body, with `x-project` and `x-filename` headers.
#[tauri::command]
pub async fn import_layer(state: tauri::State<'_, AppState>, request: Request<'_>) -> Result<Vec<ImportReport>, String> {
    let header = |k: &str| request.headers().get(k).and_then(|v| v.to_str().ok()).map(str::to_owned);
    let project = header("x-project").ok_or("missing x-project header")?;
    let filename = header("x-filename").ok_or("missing x-filename header")?;
    let filename = percent_decode(&filename);
    let InvokeBody::Raw(bytes) = request.body() else { return Err("expected the file as a raw body".into()) };
    let bytes = bytes.clone();

    let name = filename.clone();
    let layers = tauri::async_runtime::spawn_blocking(move || read_layers(&name, &bytes)).await.map_err(err)??;
    if layers.is_empty() {
        return Err(format!("{filename}: no layers with features"));
    }
    let store = state.store().await?;
    let stem = Path::new(&filename).file_stem().and_then(|s| s.to_str()).unwrap_or("import").to_owned();
    let multi = layers.len() > 1;
    let mut reports = Vec::new();
    for (layer_name, features) in layers {
        let name = if multi { format!("{stem} / {layer_name}") } else { stem.clone() };
        reports.push(store.import_features(&project, &name, &filename, &features).await.map_err(err)?);
    }
    Ok(reports)
}

/// (layer name, [(geometry, properties)]) for every layer in the file.
type Layers = Vec<(String, Vec<(Value, Value)>)>;

fn read_layers(filename: &str, bytes: &[u8]) -> Result<Layers, String> {
    let lower = filename.to_ascii_lowercase();
    if lower.ends_with(".geojson") || lower.ends_with(".json") {
        let v: Value = serde_json::from_slice(bytes).map_err(|e| format!("{filename}: not valid JSON ({e})"))?;
        return Ok(vec![(filename.to_owned(), geojson_features(&v)?)]);
    }
    // Everything else goes through GDAL in a private temporary directory.
    let dir = TempDir::new()?;
    let input = dir.0.join(sanitize(filename));
    std::fs::write(&input, bytes).map_err(err)?;
    let source = if lower.ends_with(".zip") { format!("/vsizip/{}", input.display()) } else { input.display().to_string() };
    let mut out = Vec::new();
    for layer in ogr_layers(&source)? {
        let dst = dir.0.join(format!("layer{}.geojson", out.len()));
        let status = Command::new("ogr2ogr")
            .args(["-f", "GeoJSON", "-t_srs", "EPSG:4326", "-lco", "RFC7946=YES"])
            .arg(&dst)
            .arg(&source)
            .arg(&layer)
            .output()
            .map_err(|e| format!("running ogr2ogr (is GDAL installed?): {e}"))?;
        if !status.status.success() {
            return Err(format!("ogr2ogr failed on layer {layer}: {}", String::from_utf8_lossy(&status.stderr).trim()));
        }
        let v: Value = serde_json::from_slice(&std::fs::read(&dst).map_err(err)?).map_err(err)?;
        let features = geojson_features(&v)?;
        if !features.is_empty() {
            out.push((layer, features));
        }
    }
    Ok(out)
}

/// Layer names in a GDAL vector source, from `ogrinfo -json`.
fn ogr_layers(source: &str) -> Result<Vec<String>, String> {
    let o = Command::new("ogrinfo")
        .args(["-json", "-ro", "-so", source])
        .output()
        .map_err(|e| format!("running ogrinfo (is GDAL installed?): {e}"))?;
    if !o.status.success() {
        return Err(format!("GDAL cannot read this file: {}", String::from_utf8_lossy(&o.stderr).trim()));
    }
    let v: Value = serde_json::from_slice(&o.stdout).map_err(err)?;
    Ok(v["layers"].as_array().into_iter().flatten().filter_map(|l| l["name"].as_str().map(str::to_owned)).collect())
}

/// Features of a FeatureCollection, a single Feature, or a bare geometry.
fn geojson_features(v: &Value) -> Result<Vec<(Value, Value)>, String> {
    let empty = || Value::Object(Default::default());
    match v["type"].as_str() {
        Some("FeatureCollection") => Ok(v["features"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|f| (f["geometry"].clone(), if f["properties"].is_object() { f["properties"].clone() } else { empty() }))
            .collect()),
        Some("Feature") => Ok(vec![(v["geometry"].clone(), v["properties"].clone())]),
        Some(_) if v.get("coordinates").is_some() => Ok(vec![(v.clone(), empty())]),
        _ => Err("not a GeoJSON FeatureCollection, Feature or geometry".into()),
    }
}

fn sanitize(name: &str) -> String {
    name.chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') { c } else { '_' }).collect()
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let hex = |c: u8| (c as char).to_digit(16).map(|d| d as u8);
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && let (Some(h), Some(l)) = (b.get(i + 1).copied().and_then(hex), b.get(i + 2).copied().and_then(hex))
        {
            out.push(h * 16 + l);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A temporary directory removed on drop.
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Result<Self, String> {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        let p = std::env::temp_dir().join(format!("bp-import-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&p).map_err(err)?;
        Ok(Self(p))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
