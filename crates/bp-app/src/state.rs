//! Shared backend state.

use bp_net::Net;
use bp_store::Store;
use bp_terrain::Dem;
use std::sync::Arc;
use tokio::sync::{Mutex, OnceCell, RwLock, Semaphore};

pub struct AppState {
    store: OnceCell<Result<Store, String>>,
    pub net: Net,
    /// DEM of the most recently used project, kept in memory for tiles and elevation queries.
    dem: RwLock<Option<(String, Option<Arc<Dem>>)>>,
    /// Held while a DEM is being loaded, so a burst of tile requests loads it once, not N times
    /// (N concurrent loads exhausted the database pool and made other tiles time out).
    dem_loading: Mutex<()>,
    /// Building tops rasterised for the Quick model, keyed by project and building set.
    pub buildings: Mutex<Option<(String, Arc<bp_terrain::Grid>)>>,
    /// The last coverage raster per band layer (for the value under the cursor).
    pub rf: Mutex<std::collections::HashMap<String, crate::rf::CoverageResult>>,
    /// OSM tile usage policy: at most 2 concurrent downloads.
    pub basemap_slots: Semaphore,
    /// Other tile providers.
    pub fetch_slots: Semaphore,
    /// Cancel flag of the running placement optimisation, if one is running.
    pub opt_cancel: std::sync::Mutex<Option<Arc<std::sync::atomic::AtomicBool>>>,
    /// Cancel flag of the running simulation, if one is running.
    pub sim_cancel: std::sync::Mutex<Option<Arc<std::sync::atomic::AtomicBool>>>,
}

impl AppState {
    pub fn new(net: Net) -> Self {
        Self {
            store: OnceCell::new(),
            net,
            dem: RwLock::new(None),
            dem_loading: Mutex::new(()),
            rf: Mutex::new(Default::default()),
            buildings: Mutex::new(None),
            basemap_slots: Semaphore::new(2),
            fetch_slots: Semaphore::new(6),
            opt_cancel: std::sync::Mutex::new(None),
            sim_cancel: std::sync::Mutex::new(None),
        }
    }

    /// The store, connecting (and migrating) on first use.
    pub async fn store(&self) -> Result<&Store, String> {
        self.store
            .get_or_init(|| async { Store::connect(&bp_store::database_url()).await.map_err(|e| format!("{e:#}")) })
            .await
            .as_ref()
            .map_err(Clone::clone)
    }

    /// The project's DEM, loading it from the store on first use.
    pub async fn dem(&self, project: &str) -> Result<Option<Arc<Dem>>, String> {
        let cached = || async {
            match self.dem.read().await.as_ref() {
                Some((id, dem)) if id == project => Some(dem.clone()),
                _ => None,
            }
        };
        if let Some(d) = cached().await {
            return Ok(d);
        }
        let _guard = self.dem_loading.lock().await;
        if let Some(d) = cached().await {
            return Ok(d); // loaded by whoever held the lock before us
        }
        let dem = self.store().await?.load_dem(project).await.map_err(|e| format!("{e:#}"))?.map(Arc::new);
        *self.dem.write().await = Some((project.to_owned(), dem.clone()));
        Ok(dem)
    }

    /// Drop the cached DEM so the next use reloads it (after a refresh).
    pub async fn forget_dem(&self) {
        *self.dem.write().await = None;
    }
}

pub fn err(e: impl std::fmt::Display) -> String {
    format!("{e:#}")
}

/// A one-at-a-time run slot holding the run's cancel flag.
pub type RunSlot = std::sync::Mutex<Option<Arc<std::sync::atomic::AtomicBool>>>;

/// Takes a run slot (or fails if a run is already in it) and clears it however the run ends.
pub struct Running<'a>(&'a RunSlot);

impl<'a> Running<'a> {
    pub fn take(slot: &'a RunSlot, what: &str) -> Result<(Self, Arc<std::sync::atomic::AtomicBool>), String> {
        let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let mut s = slot.lock().unwrap_or_else(|e| e.into_inner());
        if s.is_some() {
            return Err(format!("{what} is already running"));
        }
        *s = Some(cancel.clone());
        Ok((Self(slot), cancel))
    }
}

impl Drop for Running<'_> {
    fn drop(&mut self) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

/// Whether a run slot is free.
pub fn idle(slot: &RunSlot) -> bool {
    slot.lock().unwrap_or_else(|e| e.into_inner()).is_none()
}
