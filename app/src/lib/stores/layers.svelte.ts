// The layer tree (QGIS-style): groups of layers, top of the list drawn on top.
// Built-in layers come from fetched data; the Drawn and Imported groups hold user layers.
// Built-in visibility, opacity, order and collapsed state are saved per project.
import type { FetchedLayer, UserLayer } from '../types'

export type LayerStatus = 'ready' | 'loading' | 'failed' | 'offline' | 'empty'

export interface LayerNode {
  id: string
  name: string
  visible: boolean
  opacity: number
  status: LayerStatus
  /** Short status text shown under the name. */
  note?: string
  /** Progress 0..1 while loading, when known. */
  progress?: number
  /** Which backend fetch fills this layer (for refresh). */
  source?: FetchedLayer
  /** Set for user layers (drawn or imported). */
  user?: UserLayer
}

export interface GroupNode {
  id: string
  name: string
  visible: boolean
  collapsed: boolean
  children: LayerNode[]
  /** Groups whose children are user layers of this kind. */
  dynamic?: 'drawn' | 'imported' | 'aoi' | 'asset' | 'launch'
}

const L = (id: string, name: string, extra: Partial<LayerNode> = {}): LayerNode => ({
  id, name, visible: true, opacity: 1, status: 'empty', ...extra,
})
const osm = { source: 'osm' as const }

function defaultTree(): GroupNode[] {
  return [
    // Generated RF layers: nodes, then one coverage raster per frequency band (added at run time).
    { id: 'g-rf', name: 'RF analysis', visible: true, collapsed: false, children: [L('rf-nodes', 'RF nodes', { status: 'ready' })] },
    // Mission layers: drawn or imported layers given a role; they drive the simulation.
    { id: 'g-aoi', name: 'Areas of interest', visible: true, collapsed: false, children: [], dynamic: 'aoi' },
    { id: 'g-asset', name: 'Important assets', visible: true, collapsed: false, children: [], dynamic: 'asset' },
    { id: 'g-launch', name: 'Drone launch sites', visible: true, collapsed: false, children: [], dynamic: 'launch' },
    { id: 'g-drawn', name: 'Drawn', visible: true, collapsed: false, children: [], dynamic: 'drawn' },
    { id: 'g-imported', name: 'Imported', visible: true, collapsed: false, children: [], dynamic: 'imported' },
    { id: 'g-site', name: 'Site', visible: true, collapsed: false, children: [
      L('site', 'Site extent', { note: 'no site open' }),
      L('keepout', 'Keep-out zones', { status: 'ready', note: 'buffers around AoIs and assets' }),
    ] },
    {
      id: 'g-power', name: 'Power network', visible: true, collapsed: false, children: [
        L('power-transmission', 'Transmission lines (≥ 132 kV)', osm),
        L('power-distribution', 'Distribution lines', osm),
        L('power-substations', 'Substations and transformers', osm),
        L('power-plants', 'Plants and generators', osm),
        L('power-towers', 'Towers and poles', osm),
      ],
    },
    {
      id: 'g-infra', name: 'Infrastructure', visible: true, collapsed: false, children: [
        L('buildings', 'Buildings', osm),
        L('roads', 'Roads', osm),
      ],
    },
    { id: 'g-env', name: 'Environment', visible: true, collapsed: false, children: [L('vegetation', 'Vegetation (OSM)', osm)] },
    { id: 'g-imagery', name: 'Imagery', visible: true, collapsed: true, children: [L('imagery', 'Sentinel-2', { source: 'imagery', visible: false })] },
    {
      id: 'g-terrain', name: 'Terrain', visible: true, collapsed: false, children: [
        L('elevation', 'Elevation colour', { source: 'dem', visible: false, opacity: 0.6 }),
        L('hillshade', 'Hillshade (GLO-30)', { source: 'dem' }),
      ],
    },
    {
      id: 'g-base', name: 'Base', visible: true, collapsed: true, children: [
        L('basemap', 'Basemap (OSM)', { status: 'ready', note: 'cached as viewed' }),
        L('background', 'Background', { status: 'ready' }),
      ],
    },
  ]
}

export const tree = $state<GroupNode[]>(defaultTree())

export const allLayers = () => tree.flatMap((g) => g.children)
export const layerById = (id: string) => allLayers().find((l) => l.id === id)
export const groupOf = (id: string) => tree.find((g) => g.children.some((l) => l.id === id))
/** Shown on the map: the layer and its group are both visible. */
export const effectiveVisible = (l: LayerNode) => l.visible && !!groupOf(l.id)?.visible

export function moveGroup(id: string, delta: -1 | 1) {
  const i = tree.findIndex((g) => g.id === id)
  const j = i + delta
  if (i < 0 || j < 0 || j >= tree.length) return
  ;[tree[i], tree[j]] = [tree[j], tree[i]]
}

/** Move a layer within its group. Returns the group, so callers can persist user-layer order. */
export function moveLayer(id: string, delta: -1 | 1): GroupNode | undefined {
  const g = groupOf(id)
  if (!g) return
  const i = g.children.findIndex((l) => l.id === id)
  const j = i + delta
  if (j < 0 || j >= g.children.length) return
  ;[g.children[i], g.children[j]] = [g.children[j], g.children[i]]
  return g
}

/** Set status on every built-in layer filled by a backend fetch. */
export function setSourceStatus(source: FetchedLayer, status: LayerStatus, note?: string, progress?: number) {
  for (const l of allLayers()) if (l.source === source) Object.assign(l, { status, note, progress })
}

/** Replace the children of the Drawn and Imported groups from the backend's user layers. */
export function setUserLayers(list: UserLayer[]) {
  for (const g of tree) {
    if (!g.dynamic) continue
    g.children = list
      .filter((u) => u.kind === g.dynamic)
      .sort((a, b) => a.sort - b.sort)
      .map((u) => ({
        id: `user:${u.id}`, name: u.name, visible: u.visible, opacity: u.opacity, status: 'ready' as const,
        note: u.kind === 'imported' ? `${u.feature_count} features${u.source ? ` · ${u.source}` : ''}`
          : u.buffer_m > 0 ? `keep-out ${u.buffer_m} m` : undefined, user: u,
      }))
  }
}

// ---- persistence of the built-in part of the tree (per project)

/** Bump when the default group order changes in a way old saves must not override. */
const TREE_VERSION = 2

export interface SavedTree {
  v?: number
  groups?: string[]
  group?: Record<string, { visible: boolean; collapsed: boolean }>
  order?: Record<string, string[]>
  layer?: Record<string, { visible: boolean; opacity: number }>
}

export function snapshot(): SavedTree {
  const s: Required<SavedTree> = { v: TREE_VERSION, groups: tree.map((g) => g.id), group: {}, order: {}, layer: {} }
  for (const g of tree) {
    s.group[g.id] = { visible: g.visible, collapsed: g.collapsed }
    if (g.dynamic) continue
    const keep = g.children.filter((l) => !l.id.startsWith('cov:'))
    s.order[g.id] = keep.map((l) => l.id)
    for (const l of keep) s.layer[l.id] = { visible: l.visible, opacity: l.opacity }
  }
  return s
}

/** Reset to defaults, then apply a saved state (unknown ids are ignored, new ones keep defaults). */
export function restore(saved: SavedTree | null) {
  const fresh = defaultTree()
  // Saved order wins for known entries; entries the save predates keep their default position
  // (appending them put new groups, e.g. RF, under the basemap).
  // Saves older than TREE_VERSION may hold a broken group order (RF under the basemap): ignore it.
  const current = (saved?.v ?? 0) >= TREE_VERSION
  const ordered = saved?.groups && current ? mergeOrder(fresh.map((g) => g.id), saved.groups) : fresh.map((g) => g.id)
  fresh.sort((a, b) => ordered.indexOf(a.id) - ordered.indexOf(b.id))
  for (const g of fresh) {
    Object.assign(g, saved?.group?.[g.id] ?? {})
    const order = saved?.order?.[g.id]
    if (order) {
      const o = mergeOrder(g.children.map((l) => l.id), order)
      g.children.sort((a, b) => o.indexOf(a.id) - o.indexOf(b.id))
    }
    for (const l of g.children) Object.assign(l, saved?.layer?.[l.id] ?? {})
  }
  tree.splice(0, tree.length, ...fresh)
}

/**
 * Order `defaults` by `saved` where saved knows an id; an id saved does not know stays right
 * after its default predecessor.
 */
export function mergeOrder(defaults: string[], saved: string[]): string[] {
  const out = saved.filter((id) => defaults.includes(id))
  defaults.forEach((id, i) => {
    if (out.includes(id)) return
    const prev = defaults.slice(0, i).reverse().find((p) => out.includes(p))
    out.splice(prev ? out.indexOf(prev) + 1 : 0, 0, id)
  })
  return out
}
