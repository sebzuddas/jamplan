// The open project's user layers (drawn and imported) and their features.
import type { FeatureCollection, MultiPolygon, Point, Polygon } from 'geojson'
import {
  createFeature, deleteFeature, deleteUserLayer, importLayer, keepoutZones, listFeatures, listUserLayers, regenerateKeepout,
  setLayerRole, updateFeature, updateKeepout, updateUserLayer,
} from '../ipc'
import type { FeatureKind, UserFeature, UserLayer } from '../types'
import { app, type EditTarget } from './app.svelte'
import { setUserLayers, tree } from './layers.svelte'

export const features = $state({
  list: [] as UserFeature[],
  layers: [] as UserLayer[],
  /** Keep-out zones per mission feature (properties: layer_id, feature_id, edited). */
  keepout: { type: 'FeatureCollection', features: [] } as import('geojson').FeatureCollection,
})

function sync() {
  setUserLayers(features.layers)
}

export async function loadFeatures(project: string | null) {
  if (!project) {
    features.list = []
    features.layers = []
    features.keepout = { type: 'FeatureCollection', features: [] }
  } else {
    const [layers, list, keepout] = await Promise.all([listUserLayers(project), listFeatures(project), keepoutZones(project)])
    features.layers = layers
    features.list = list
    features.keepout = keepout
  }
  sync()
}

const NAMES: Record<FeatureKind, string> = { point: 'Point', line: 'Line', area: 'Area' }

export async function addFeature(kind: FeatureKind, geometry: UserFeature['geometry']) {
  const p = app.project
  if (!p) return
  const n = features.list.filter((f) => f.kind === kind).length + 1
  try {
    const { layer, feature } = await createFeature(p.id, kind, `${NAMES[kind]} ${n}`, geometry)
    features.layers.unshift(layer)
    features.list.push(feature)
    sync()
    app.selection = { kind: 'drawn', id: feature.id }
    app.notice = null
  } catch (e) {
    app.notice = String(e)
  }
}

export async function renameFeature(id: string, name: string) {
  const f = await updateFeature(id, { name })
  const i = features.list.findIndex((x) => x.id === id)
  if (i >= 0) features.list[i] = f
  const l = features.layers.find((x) => x.id === f.layer_id && x.kind === 'drawn')
  if (l) l.name = name
  sync()
}

export async function removeFeature(id: string) {
  const f = features.list.find((x) => x.id === id)
  await deleteFeature(id)
  features.list = features.list.filter((x) => x.id !== id)
  if (f) {
    const l = features.layers.find((x) => x.id === f.layer_id)
    if (l?.kind === 'drawn') features.layers = features.layers.filter((x) => x.id !== l.id)
    else if (l) l.feature_count--
  }
  sync()
  if (app.selection.kind === 'drawn' && app.selection.id === id) app.selection = { kind: 'none' }
}

/** Patch a user layer (visibility, opacity, name) and persist it. */
export async function patchUserLayer(id: string, patch: { name?: string; visible?: boolean; opacity?: number }) {
  const l = await updateUserLayer(id, patch)
  const i = features.layers.findIndex((x) => x.id === id)
  if (i >= 0) features.layers[i] = l
  if (patch.name && l.kind === 'drawn') for (const f of features.list) if (f.layer_id === id) f.name = patch.name
  sync()
}

export async function removeUserLayer(id: string) {
  await deleteUserLayer(id)
  features.layers = features.layers.filter((x) => x.id !== id)
  features.list = features.list.filter((f) => f.layer_id !== id)
  sync()
  app.selection = { kind: 'none' }
}

/** Persist the order of a user group's layers after it was reordered in the panel. */
export async function persistUserOrder(groupId: string) {
  const g = tree.find((x) => x.id === groupId)
  if (!g?.dynamic) return
  await Promise.all(g.children.map((c, i) => (c.user ? updateUserLayer(c.user.id, { sort: i }) : null)))
  for (const [i, c] of g.children.entries()) {
    const l = features.layers.find((x) => x.id === c.user?.id)
    if (l) l.sort = i
  }
}

/** Import a file; returns a one-line summary. */
export async function importFile(file: File): Promise<string> {
  const p = app.project
  if (!p) throw new Error('open a site first')
  const reports = await importLayer(p.id, file.name, new Uint8Array(await file.arrayBuffer()))
  await loadFeatures(p.id)
  const n = reports.reduce((a, r) => a + r.imported, 0)
  const rep = reports.reduce((a, r) => a + r.repaired, 0)
  const skip = reports.reduce((a, r) => a + r.skipped.length, 0)
  for (const r of reports) for (const s of r.skipped.slice(0, 20)) console.warn(`import ${r.layer.name}: ${s}`)
  return `Imported ${n} features into ${reports.length} layer${reports.length > 1 ? 's' : ''}` +
    (rep ? `, ${rep} repaired` : '') + (skip ? `, ${skip} skipped (see log)` : '')
}

/**
 * Features of visible user layers as GeoJSON for the map. Each feature carries its layer's
 * group, opacity and draw order, so one set of style layers serves any number of user layers.
 */
export function featuresGeoJson(selectedId: string | null): FeatureCollection {
  const info = new Map<string, { group: string; opacity: number; sort: number }>()
  for (const g of tree) {
    if (!g.dynamic || !g.visible) continue
    const n = g.children.length
    g.children.forEach((c, i) => {
      if (c.user && c.visible) info.set(c.user.id, { group: g.dynamic!, opacity: c.opacity, sort: n - i })
    })
  }
  return {
    type: 'FeatureCollection',
    features: features.list
      .filter((f) => info.has(f.layer_id))
      .map((f) => ({
        type: 'Feature',
        geometry: f.geometry,
        properties: { id: f.id, layer_id: f.layer_id, kind: f.kind, name: f.name, selected: f.id === selectedId, ...info.get(f.layer_id) },
      })),
  }
}

/** Human-readable length and area. */
export const fmtLength = (m: number) => (m >= 1000 ? `${(m / 1000).toFixed(2)} km` : `${m.toFixed(0)} m`)
export const fmtArea = (m2: number) => (m2 >= 1e6 ? `${(m2 / 1e6).toFixed(3)} km²` : `${m2.toFixed(0)} m²`)

export type Role = 'plain' | 'aoi' | 'asset' | 'launch'

/**
 * Give a user layer a mission role: area of interest (needs coverage; statistics per area) or
 * important asset (to protect). A buffer [m] makes a keep-out zone where RF nodes cannot go.
 * `force` replaces keep-out zones edited by hand (see `hasEditedZone`); without it the backend
 * refuses the change.
 */
export async function setRole(layerId: string, role: Role, bufferM: number, force = false) {
  const l = features.layers.find((x) => x.id === layerId)
  if (!l || !app.project) return
  const kind = role === 'plain' ? (l.source ? 'imported' : 'drawn') : role
  await setLayerRole(layerId, kind, bufferM, force)
  await loadFeatures(app.project.id)
}

/** Some keep-out zone of the layer was edited by hand. */
export const hasEditedZone = (layerId: string) => features.list.some((f) => f.layer_id === layerId && f.keepout_edited)

/** The stored keep-out zone of a feature, if it has one. */
export const zoneOf = (featureId: string) =>
  features.keepout.features.find((z) => z.properties?.feature_id === featureId)?.geometry as MultiPolygon | undefined

/** Create an area of interest from a drawn polygon, named "AoI n", with no buffer yet. */
export async function addAoi(geometry: Polygon) {
  const p = app.project
  if (!p) return
  const used = features.layers.map((l) => Number(/^AoI (\d+)$/.exec(l.name)?.[1] ?? 0))
  const name = `AoI ${Math.max(0, ...used) + 1}`
  try {
    const { layer, feature } = await createFeature(p.id, 'area', name, geometry)
    try {
      await setLayerRole(layer.id, 'aoi', 0)
    } finally {
      await loadFeatures(p.id)
    }
    app.selection = { kind: 'drawn', id: feature.id }
    app.notice = null
  } catch (e) {
    app.notice = String(e)
  }
}

/** Mark a drone launch site at a clicked point, named "Launch n" (THR-008). */
export async function addLaunchSite(geometry: Point) {
  const p = app.project
  if (!p) return
  const used = features.layers.map((l) => Number(/^Launch (\d+)$/.exec(l.name)?.[1] ?? 0))
  const name = `Launch ${Math.max(0, ...used) + 1}`
  try {
    const { layer, feature } = await createFeature(p.id, 'point', name, geometry)
    try {
      await setLayerRole(layer.id, 'launch', 0)
    } finally {
      await loadFeatures(p.id)
    }
    app.selection = { kind: 'drawn', id: feature.id }
    app.notice = null
  } catch (e) {
    app.notice = String(e)
  }
}

/** Save a shape from the vertex editor: a feature's area, or its keep-out zone (marked edited). */
export async function saveShape(t: EditTarget, g: Polygon | MultiPolygon) {
  if (t.kind === 'area') await updateFeature(t.featureId, { geometry: g })
  else await updateKeepout(t.featureId, g)
  if (app.project) await loadFeatures(app.project.id)
}

/** Discard hand edits to a feature's keep-out zone and regenerate it from the buffer. */
export async function regenerateZone(featureId: string) {
  await regenerateKeepout(featureId)
  if (app.project) await loadFeatures(app.project.id)
}
