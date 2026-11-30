// RF assets of the open project, and the Sionna RT coverage state.
import { computeCoverage, previewNode, createNode, deleteNode, engineStatus, listArchetypes, listNodes, moveNode, updateNode } from '../ipc'
import type { Archetype, CoverageResult, CoverageSettings, EngineHealth, NodeSpec, Preview, RfNode } from '../types'
import { app } from './app.svelte'
import { tree, type LayerNode } from './layers.svelte'

export interface Band {
  key: string
  lo: number
  hi: number
  label: string
  comms: number
  jam: number
}

export interface BandState {
  product: 'comms' | 'jamming'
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
  /** Per band layer: product shown, last result, status. */
  bands: {} as Record<string, BandState>,
  error: null as string | null,
  /** Live Quick-model footprint of the node being placed. */
  preview: null as Preview | null,
  /** Last validation problems from an edit (rejected, nothing saved). */
  editProblems: [] as string[],
  settings: {
    engine: 'quick', product: 'comms', node: null, radio: null, rx_height_m: 1.5, cell_m: null, threshold_dbm: -90,
    max_depth: 2, samples_per_tx: 2_000_000, diffraction: true, seed: 42,
  } as CoverageSettings,
})

export async function loadAssets(project: string | null) {
  assets.nodes = project ? await listNodes(project) : []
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

/** Bands from the nodes' radios: channels [f − B/2, f + B/2] that overlap are merged. */
export function bandsOf(nodes: RfNode[]): Band[] {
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
    const st = (assets.bands[b.key] ??= { product: b.comms ? 'comms' : 'jamming', result: null, computing: false, error: null, engine: 'quick' })
    if (st.product === 'comms' && !b.comms && b.jam) st.product = 'jamming'
    if (st.product === 'jamming' && !b.jam && b.comms) st.product = 'comms'
    return prev ?? { id: b.key, name: `Coverage · ${b.label}`, visible: b.key === assets.activeBand, opacity: 0.7, status: 'empty' as const }
  })
  for (const l of layers) {
    const b = bands.find((x) => x.key === l.id)!
    const st = assets.bands[l.id]
    l.name = `Coverage · ${b.label}`
    l.status = st.computing ? 'loading' : st.error ? 'failed' : st.result ? 'ready' : 'empty'
    l.note = st.error ?? (st.result
      ? `${st.product === 'comms' ? 'signal' : 'jamming'}, ${(st.result.stats.above * 100).toFixed(0)} % ≥ ${st.result.threshold_dbm} dBm · ${st.engine === 'sionna' ? 'Sionna RT' : 'live'}`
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
    const s = $state.snapshot(assets.settings)
    st.result = await computeCoverage(p.id, { ...s, engine, product: st.product, band_mhz: [b.lo, b.hi], overrides, key, node: null, radio: null })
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
