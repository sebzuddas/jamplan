// Opening a project: show it, read what is cached, fetch what is missing.
import { app } from './stores/app.svelte'
import { restore, setSourceStatus, snapshot, type SavedTree } from './stores/layers.svelte'
import { getLayerState, layerSummary, loadLayers, onLayerProgress, setLayerState } from './ipc'
import { rememberProject } from './session'
import { loadFeatures } from './stores/features.svelte'
import { computeVisibleBands, loadAssets } from './stores/assets.svelte'
import { loadRuns } from './stores/opt.svelte'
import { loadSimRuns } from './stores/sim.svelte'
import type { BBox, FetchedLayer, LayerSummary, Project } from './types'
import { DEM_MARGIN_KM, expandKm } from './map/siteEdit'

const covers = (outer: BBox, inner: BBox) =>
  outer.west <= inner.west && outer.south <= inner.south && outer.east >= inner.east && outer.north >= inner.north

function applySummary(s: LayerSummary) {
  app.summary = s
  if (s.dem) {
    const r = s.dem.resolution_m
    setSourceStatus('dem', 'ready', r ? `GLO-30, ${r[0].toFixed(0)} × ${r[1].toFixed(0)} m` : 'GLO-30')
  }
  const o = s.osm
  if (o.roads + o.buildings + o.power + o.vegetation > 0)
    setSourceStatus('osm', 'ready', `${o.roads} roads, ${o.buildings} buildings, ${o.power} power, ${o.vegetation} vegetation`)
  if (s.imagery) setSourceStatus('imagery', 'ready', `Sentinel-2 ${s.imagery.acquired_at.slice(0, 10)}, ${s.imagery.cloud_cover?.toFixed(0) ?? '?'} % cloud`)
}

/**
 * Layers to fetch: never fetched, or fetched for an area that no longer covers the site (the
 * site grew, or a fetch was interrupted). Fetching replaces the layer for the whole site.
 */
function missing(s: LayerSummary, p: Project): FetchedLayer[] {
  const out: FetchedLayer[] = []
  const site = p.bbox
  const dem = s.extents.dem ?? s.dem?.bounds
  if (!s.dem || !dem || !covers(dem, expandKm(site, DEM_MARGIN_KM * 0.8))) out.push('dem')
  if (!s.extents.osm || !covers(s.extents.osm, site)) out.push('osm')
  if (!s.imagery || !s.extents.imagery || !covers(s.extents.imagery, site)) out.push('imagery')
  return out
}

export async function setProject(p: Project | null) {
  app.project = p
  app.summary = null
  app.elevation = null
  app.selection = { kind: 'none' }
  app.tool = 'select'
  restoring = true
  restore(p ? ((await getLayerState(p.id).catch(() => null)) as SavedTree | null) : null)
  restoring = false
  void loadFeatures(p?.id ?? null).catch((e) => console.error(`loading features: ${e}`))
  void loadAssets(p?.id ?? null).catch((e) => console.error(`loading RF nodes: ${e}`))
  void loadRuns(p?.id ?? null).catch((e) => console.error(`loading optimiser runs: ${e}`))
  void loadSimRuns(p?.id ?? null).catch((e) => console.error(`loading simulation runs: ${e}`))
  for (const src of ['dem', 'osm', 'imagery'] as const) setSourceStatus(src, 'empty', p ? 'not fetched' : undefined)
  if (!p) return
  rememberProject(p.id)
  const s = await layerSummary(p.id)
  if (app.project?.id !== p.id) return
  applySummary(s)
  const todo = missing(s, p)
  if (todo.length && !app.status?.offline) await loadLayers(p.id, todo)
  else for (const l of todo) setSourceStatus(l, 'offline', 'offline and not cached')
}

/** The site was resized: re-fetch every layer for the new area (DEM tiles come from the cache). */
export async function extentChanged(p: Project) {
  app.project = p
  if (app.status?.offline) return
  for (const src of ['dem', 'osm', 'imagery'] as const) setSourceStatus(src, 'loading', 'extent changed')
  await loadLayers(p.id)
}

export async function refreshLayer(layer: FetchedLayer) {
  if (app.project) await loadLayers(app.project.id, [layer], true)
}

/** Bumped whenever a fetch finishes, so the map reloads that layer's tiles. */
export const reloads = $state({ dem: 0, osm: 0, imagery: 0 })

export function listenProgress() {
  return onLayerProgress(async (p) => {
    if (p.project_id !== app.project?.id) return
    const progress = p.total ? p.done / p.total : undefined
    setSourceStatus(p.layer, p.state === 'ready' ? 'ready' : p.state, p.message, progress)
    if (p.state === 'ready') {
      reloads[p.layer]++
      // New buildings or terrain change the RF result: recompute the visible band layers.
      if (p.layer === 'osm' || p.layer === 'dem') computeVisibleBands()
      const s = await layerSummary(p.project_id)
      if (app.project?.id === p.project_id) app.summary = s
    }
  })
}

// ---- saving the layer tree (built-in part) per project, debounced

let restoring = false
let saveTimer: ReturnType<typeof setTimeout> | undefined

/** Call from an effect that reads the tree; saves its state a moment after the last change. */
export function scheduleTreeSave(json: string) {
  const p = app.project
  if (!p || restoring) return
  clearTimeout(saveTimer)
  saveTimer = setTimeout(() => void setLayerState(p.id, JSON.parse(json)).catch((e) => console.warn(`saving layers: ${e}`)), 600)
}

export const treeJson = () => JSON.stringify(snapshot())
