// RF assets of the open project, and the Sionna RT coverage state.
import { createBand, deleteBand, listBands } from '../ipc'
import type { Product, StoredBand } from '../types'
import { computeCoverage, previewNode, createNode, deleteNode, engineStatus, listArchetypes, listNodes, moveNode, updateNode } from '../ipc'
import type { Archetype, CoverageResult, CoverageSettings, EngineHealth, JsLink, LonLat, NodeSpec, Preview, RfNode } from '../types'
import { app } from './app.svelte'
import { features } from './features.svelte'
import { tree, type LayerNode } from './layers.svelte'

export interface Band {
  key: string
  lo: number
  hi: number
  label: string
  comms: number
  jam: number
  /** Set for user-defined bands (stored), absent for bands derived from the radios. */
  custom?: StoredBand
}

export interface BandState {
  product: Product
  result: CoverageResult | null
  computing: boolean
  error: string | null
  engine: 'quick' | 'sionna'
}

export const assets = $state({
  nodes: [] as RfNode[],
  archetypes: [] as Archetype[],
  /** Archetype to place with the Node tool. */
  placing: null as string | null,
  /** Expanded node and selected radio in the panel. */
  openNode: null as string | null,
  openRadio: null as number | null,
  engine: null as EngineHealth | null,
  engineError: null as string | null,
  computing: false,
  progress: '',
  /** Frequency band under analysis (layer id `cov:<lo>-<hi>`). */
  activeBand: null as string | null,
  /** User-defined bands of the project. */
  customBands: [] as StoredBand[],
  /** Per band layer: product shown, last result, status. */
  bands: {} as Record<string, BandState>,
  error: null as string | null,
  /** Live Quick-model footprint of the node being placed. */
  preview: null as Preview | null,
  /** Last validation problems from an edit (rejected, nothing saved). */
  editProblems: [] as string[],
  /** SINR threshold [dB] (power products use settings.threshold_dbm). */
  sinrThreshold: 10,
  settings: {
    engine: 'quick', product: 'rss', rx_height_m: 1.5, cell_m: null, threshold_dbm: -90,
    max_depth: 2, samples_per_tx: 2_000_000, diffraction: true, seed: 42,
    rx_datum: 'agl', attenuation: { flat_db: 0, db_per_km: 0 }, js_link: null,
  } as CoverageSettings,
  /** Z slider step [m] for [ and ] (VIEW-009). */
  zStep: 10,
  /** Which attenuation the slider sets: a flat loss or a specific attenuation per km (VIEW-008). */
  attMode: 'flat' as 'flat' | 'per_km',
  /** J/S map: launch site feature, drone profile and the link on the drone. */
  js: { site: null as string | null, profile: 'fpv-a0', role: 'command' as 'command' | 'gnss', threshold: null as number | null },
  /** Bumped on every node change; cached levels from before are dropped. */
  nodesRev: 0,
  /** Lowest and highest terrain over the site [m AMSL], from the last map. */
  ground: null as [number, number] | null,
})

// ---- per-level cache (VIEW-009): scrolling back through Z levels is immediate

const CACHE_MAX = 40
const levelCache = new Map<string, CoverageResult>()

function nodesChanged() {
  assets.nodesRev++
  levelCache.clear()
}

function cacheKey(key: string, settings: CoverageSettings) {
  return JSON.stringify([key, assets.nodesRev, settings.product, settings.band_mhz, settings.rx_datum, settings.rx_height_m,
    settings.attenuation, settings.threshold_dbm, settings.cell_m, settings.js_link])
}

function remember(k: string, r: CoverageResult) {
  levelCache.delete(k)
  levelCache.set(k, r)
  while (levelCache.size > CACHE_MAX) levelCache.delete(levelCache.keys().next().value!)
}

/** Launch sites of the project: point (or area centre) of each feature in a launch-role layer. */
export function launchSites(): { id: string; name: string; at: LonLat }[] {
  const layers = new Set(features.layers.filter((l) => l.kind === 'launch').map((l) => l.id))
  return features.list
    .filter((f) => layers.has(f.layer_id))
    .map((f) => {
      const g = f.geometry
      const pts: number[][] = g.type === 'Point' ? [g.coordinates] : g.type === 'Polygon' ? g.coordinates[0] : g.type === 'MultiPolygon' ? g.coordinates[0][0]
        : g.type === 'LineString' || g.type === 'MultiPoint' ? g.coordinates : g.coordinates[0]
      const at = { lon: pts.reduce((s, p) => s + p[0], 0) / pts.length, lat: pts.reduce((s, p) => s + p[1], 0) / pts.length }
      return { id: f.id, name: f.name, at }
    })
}

/** The J/S link from the panel's choices, or null when no launch site is chosen. */
export function jsLink(): JsLink | null {
  const sites = launchSites()
  const site = sites.find((s) => s.id === assets.js.site) ?? sites[0]
  return site ? { launch: site.at, profile: assets.js.profile, role: assets.js.role } : null
}

/** Range of the Z slider for the current datum [m]. AMSL spans the site's ground up to 500 m above it. */
export function zRange(): [number, number] {
  if (assets.settings.rx_datum === 'agl') return [0, 500]
  const [g0, g1] = assets.ground ?? [0, 0]
  return [Math.floor(g0 / 10) * 10, Math.ceil((g1 + 500) / 10) * 10]
}

/** Move the receiver height by one step up (+1) or down (−1) and recompute (cached levels are instant). */
export function stepZ(dir: 1 | -1) {
  const [lo, hi] = zRange()
  const z = Math.min(hi, Math.max(lo, Math.round((assets.settings.rx_height_m + dir * assets.zStep) * 10) / 10))
  if (z === assets.settings.rx_height_m) return
  assets.settings.rx_height_m = z
  computeVisibleBands()
}

/** Switch the receiver datum, keeping roughly the same height in the air. */
export function setDatum(d: 'agl' | 'amsl') {
  const s = assets.settings
  if (s.rx_datum === d) return
  const ground = assets.ground ? (assets.ground[0] + assets.ground[1]) / 2 : 0
  s.rx_height_m = Math.round(d === 'amsl' ? s.rx_height_m + ground : Math.min(500, Math.max(0, s.rx_height_m - ground)))
  s.rx_datum = d
  computeVisibleBands()
}

export async function loadAssets(project: string | null) {
  assets.nodes = project ? await listNodes(project) : []
  nodesChanged()
  assets.customBands = project ? await listBands(project).catch(() => []) : []
  assets.bands = {}
  assets.activeBand = null
  syncBandLayers()
  computeVisibleBands()
  assets.openNode = null
  assets.openRadio = null
  if (!assets.archetypes.length) assets.archetypes = await listArchetypes().catch(() => [])
}

export async function refreshEngine() {
  try {
    assets.engine = await engineStatus()
    assets.engineError = null
  } catch (e) {
    assets.engine = null
    assets.engineError = String(e)
  }
}

export async function placeNode(lon: number, lat: number) {
  const p = app.project
  if (!p || !assets.placing) return
  try {
    const n = await createNode(p.id, assets.placing, lon, lat)
    assets.nodes.push(n)
    nodesChanged()
    assets.openNode = n.id
    app.notice = null
    autoCoverage()
  } catch (e) {
    app.notice = String(e)
  }
}

function replace(n: RfNode) {
  const i = assets.nodes.findIndex((x) => x.id === n.id)
  if (i >= 0) assets.nodes[i] = n
}

export async function relocateNode(id: string, lon: number, lat: number) {
  try {
    replace(await moveNode(id, lon, lat))
    nodesChanged()
    app.notice = null
    autoCoverage()
  } catch (e) {
    app.notice = String(e)
    assets.nodes = [...assets.nodes] // redraw at the stored position
  }
}

/** Save a node's name and/or spec. Invalid specs are rejected by the backend with reasons. */
export async function saveNode(id: string, patch: { name?: string; spec?: NodeSpec }) {
  try {
    replace(await updateNode(id, patch))
    nodesChanged()
    assets.editProblems = []
    autoCoverage()
    return true
  } catch (e) {
    assets.editProblems = String(e).split('\n')
    return false
  }
}

export async function removeNode(id: string) {
  await deleteNode(id)
  assets.nodes = assets.nodes.filter((n) => n.id !== id)
  nodesChanged()
  if (assets.openNode === id) assets.openNode = null
  autoCoverage()
}


/** With the Quick engine, coverage follows node changes automatically (it takes well under a second). */
let autoTimer: ReturnType<typeof setTimeout> | undefined
export function autoCoverage() {
  clearTimeout(autoTimer)
  autoTimer = setTimeout(() => computeVisibleBands(), 150)
}

// Placement preview: one request in flight, the latest cursor position wins.
let previewBusy = false
let previewNext: { lon: number; lat: number } | null = null
export async function updatePreview(lon: number, lat: number) {
  const p = app.project
  if (!p || !assets.placing || app.tool !== 'node') return
  if (previewBusy) return void (previewNext = { lon, lat })
  previewBusy = true
  try {
    assets.preview = await previewNode(p.id, assets.placing, lon, lat, assets.settings.threshold_dbm, assets.settings.rx_height_m)
  } catch {
    assets.preview = null
  } finally {
    previewBusy = false
    const n = previewNext
    previewNext = null
    if (n && app.tool === 'node') void updatePreview(n.lon, n.lat)
  }
}

// ---- frequency bands and their coverage layers

const fmtF = (f: number) => (f >= 1000 ? `${+(f / 1000).toFixed(3)} GHz` : `${+f.toFixed(3)} MHz`)

/** Radios of the nodes (enabled) overlapping [lo, hi]: comms and jam counts. */
function countIn(nodes: RfNode[], lo: number, hi: number) {
  let comms = 0
  let jam = 0
  for (const n of nodes)
    for (const r of n.spec.radios)
      if (r.enabled && r.freq_mhz + r.bandwidth_mhz / 2 > lo && r.freq_mhz - r.bandwidth_mhz / 2 < hi) r.function === 'comms' ? comms++ : jam++
  return { comms, jam }
}

/** All analysis bands: those derived from the radios, then the user's custom bands. */
export function bandsOf(nodes: RfNode[]): Band[] {
  const custom = assets.customBands.map((c) => ({
    key: `cov:c:${c.id}`, lo: c.lo_mhz, hi: c.hi_mhz, custom: c,
    label: `${c.name} (${fmtF(c.lo_mhz)}–${fmtF(c.hi_mhz)})`, ...countIn(nodes, c.lo_mhz, c.hi_mhz),
  }))
  return [...autoBands(nodes), ...custom]
}

/** Default bands from the nodes' radios: channels [f − B/2, f + B/2] that overlap are merged. */
export function autoBands(nodes: RfNode[]): Band[] {
  const iv = nodes.flatMap((n) => n.spec.radios.map((r) => ({ lo: r.freq_mhz - r.bandwidth_mhz / 2, hi: r.freq_mhz + r.bandwidth_mhz / 2, r })))
  iv.sort((a, b) => a.lo - b.lo)
  const out: { lo: number; hi: number; comms: number; jam: number }[] = []
  for (const { lo, hi, r } of iv) {
    const last = out[out.length - 1]
    if (last && lo <= last.hi) last.hi = Math.max(last.hi, hi)
    else out.push({ lo, hi, comms: 0, jam: 0 })
    const b = out[out.length - 1]
    if (r.enabled) r.function === 'comms' ? b.comms++ : b.jam++
  }
  return out.map((b) => {
    const mid = (b.lo + b.hi) / 2
    const width = b.hi - b.lo
    return { ...b, key: `cov:${b.lo.toFixed(4)}-${b.hi.toFixed(4)}`,
      label: width >= 1 ? `${fmtF(mid)} (${fmtF(b.lo)}–${fmtF(b.hi)})` : fmtF(mid) }
  })
}

/** Keep one raster layer per band in the RF analysis group (generated, not saved in the tree). */
export function syncBandLayers() {
  const g = tree.find((x) => x.id === 'g-rf')
  if (!g) return
  const bands = bandsOf(assets.nodes)
  if (!assets.activeBand || !bands.some((b) => b.key === assets.activeBand)) assets.activeBand = bands[0]?.key ?? null
  const old = new Map(g.children.map((l) => [l.id, l]))
  const layers: LayerNode[] = bands.map((b) => {
    const prev = old.get(b.key)
    const st = (assets.bands[b.key] ??= { product: b.comms ? 'rss' : 'jamming', result: null, computing: false, error: null, engine: 'quick' })
    if ((st.product === 'rss' || st.product === 'sinr') && !b.comms && b.jam) st.product = 'jamming'
    if ((st.product === 'jamming' || st.product === 'js') && !b.jam && b.comms) st.product = 'rss'
    return prev ?? { id: b.key, name: `Coverage · ${b.label}`, visible: b.key === assets.activeBand, opacity: 0.7, status: 'empty' as const }
  })
  for (const l of layers) {
    const b = bands.find((x) => x.key === l.id)!
    const st = assets.bands[l.id]
    l.name = `Coverage · ${b.label}`
    l.status = st.computing ? 'loading' : st.error ? 'failed' : st.result ? 'ready' : 'empty'
    l.note = st.error ?? (st.result
      ? `${PRODUCT_SHORT[st.product]}, ${(st.result.stats.above * 100).toFixed(0)} % ≥ ${st.result.threshold_dbm} ${st.result.unit} · ${st.engine === 'sionna' ? 'Sionna RT' : 'live'}`
      : `${b.comms} comms, ${b.jam} jam radios`)
  }
  const nodesLayer = old.get('rf-nodes')
  g.children = [...(nodesLayer ? [nodesLayer] : []), ...layers]
}

/** Analyse a band: show its layer (and hide the other bands) and compute it. */
export function selectBand(key: string) {
  assets.activeBand = key
  const g = tree.find((x) => x.id === 'g-rf')
  for (const l of g?.children ?? []) if (l.id.startsWith('cov:')) l.visible = l.id === key
  void computeBand(key)
}

const inflight = new Map<string, { next: NodeAt[] | null }>()
interface NodeAt { node: string; lon: number; lat: number }

/**
 * Compute one band's coverage. Quick (live) by default; `sionna` for an engineering refinement.
 * While a request for the band is in flight, the newest request waits and runs next (drag-safe).
 */
export async function computeBand(key: string, overrides: NodeAt[] = [], engine: 'quick' | 'sionna' = 'quick') {
  const p = app.project
  const b = bandsOf(assets.nodes).find((x) => x.key === key)
  const st = assets.bands[key]
  if (!p || !b || !st) return
  const busy = inflight.get(key)
  if (busy && engine === 'quick') return void (busy.next = overrides)
  inflight.set(key, { next: null })
  st.computing = true
  syncBandLayers()
  try {
    const settings = bandSettings(key, st.product, overrides, engine)
    if (!settings) throw new Error('add a drone launch site (Simulate panel) to map J/S against a drone link')
    const cached = !overrides.length && engine === 'quick' ? levelCache.get(cacheKey(key, settings)) : undefined
    st.result = cached ?? (await computeCoverage(p.id, settings))
    if (!overrides.length && engine === 'quick') remember(cacheKey(key, settings), st.result)
    if (st.result.ground_m) assets.ground = st.result.ground_m
    st.engine = engine
    st.error = null
  } catch (e) {
    st.error = String(e).replace(/^Error: /, '')
  } finally {
    st.computing = false
    const next = inflight.get(key)?.next
    inflight.delete(key)
    syncBandLayers()
    if (next) void computeBand(key, next)
  }
}

/** The settings a band's map is computed with: the panel's settings, the band and its product. */
export function bandSettings(key: string, product: Product, overrides: NodeAt[] = [], engine: 'quick' | 'sionna' = 'quick'): CoverageSettings | null {
  const b = bandsOf(assets.nodes).find((x) => x.key === key)
  if (!b) return null
  const s = $state.snapshot(assets.settings) as CoverageSettings
  const js = product === 'js' ? jsLink() : null
  if (product === 'js' && !js) return null
  const threshold_dbm = product === 'sinr' ? assets.sinrThreshold : product === 'js' ? (assets.js.threshold ?? 0) : s.threshold_dbm
  return { ...s, threshold_dbm, engine, product, band_mhz: [b.lo, b.hi], overrides, key, js_link: js }
}

/** Recompute every visible band layer (after node changes). */
export function computeVisibleBands(overrides: NodeAt[] = []) {
  syncBandLayers()
  const g = tree.find((x) => x.id === 'g-rf')
  for (const l of g?.children ?? []) if (l.id.startsWith('cov:') && l.visible) void computeBand(l.id, overrides)
}

/** Live update while a node is dragged (position not saved yet). */
export function dragPreview(id: string, lon: number, lat: number) {
  computeVisibleBands([{ node: id, lon, lat }])
}

export const PRODUCT_SHORT: Record<Product, string> = { rss: 'signal', total: 'total power', sinr: 'SINR', jamming: 'jamming', js: 'J/S' }

/** Add a user-defined analysis band and analyse it. */
export async function addCustomBand(name: string, lo: number, hi: number) {
  const p = app.project
  if (!p) return
  const b = await createBand(p.id, name, lo, hi)
  assets.customBands.push(b)
  syncBandLayers()
  selectBand(`cov:c:${b.id}`)
}

export async function removeCustomBand(id: string) {
  await deleteBand(id)
  assets.customBands = assets.customBands.filter((b) => b.id !== id)
  delete assets.bands[`cov:c:${id}`]
  syncBandLayers()
}
