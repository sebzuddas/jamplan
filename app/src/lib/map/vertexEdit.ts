// Reshaping a polygon by its vertices (2D, Select tool):
//   drag a vertex to move it · drag a midpoint handle to add a vertex there ·
//   Alt-click a vertex, or select it and press Delete, to remove it (each ring keeps >= 3) ·
//   Enter saves · Esc cancels.
// The editor only proposes a shape; the backend validates it (no self-crossing rings).
import type { Feature, FeatureCollection, MultiPolygon, Polygon, Position } from 'geojson'
import type { GeoJSONSource, Map as MlMap, MapMouseEvent } from 'maplibre-gl'

export const EDIT_SOURCE = 'vertex-edit'
/** Handle layers, vertices first: a vertex wins over a midpoint under the cursor. */
export const EDIT_HANDLE_LAYERS = ['vertex-edit-vertex', 'vertex-edit-mid']

export type Shape = Polygon | MultiPolygon
/** A vertex: polygon, ring and index within the open ring. */
interface Ref { p: number; r: number; i: number }

/** Rings without their closing position, as [polygon][ring][vertex]. */
export function openRings(g: Shape): Position[][][] {
  const polys = g.type === 'Polygon' ? [g.coordinates] : g.coordinates
  return polys.map((poly) =>
    poly.map((ring) => {
      const pts = ring.map((q) => [q[0], q[1]])
      const a = pts[0]
      const b = pts[pts.length - 1]
      return pts.length > 1 && a[0] === b[0] && a[1] === b[1] ? pts.slice(0, -1) : pts
    }),
  )
}

/** Close every ring again and rebuild a geometry of the given type. */
export function closeRings(polys: Position[][][], type: Shape['type']): Shape {
  const c = polys.map((poly) => poly.map((ring) => [...ring, ring[0]]))
  return type === 'Polygon' ? { type: 'Polygon', coordinates: c[0] } : { type: 'MultiPolygon', coordinates: c }
}

export interface VertexEditor {
  /** Start editing `g`. `onSave` persists the new shape and throws to keep editing; `onEnd` runs when editing ends. */
  start(g: Shape, onSave: (g: Shape) => Promise<void>, onEnd: () => void): void
  save(): void
  cancel(): void
  /** Remove the map listeners. */
  stop(): void
}

export function enableVertexEdit(map: MlMap, notice: (msg: string) => void): VertexEditor {
  let polys: Position[][][] | null = null
  let type: Shape['type'] = 'Polygon'
  let selected: Ref | null = null
  let drag: Ref | null = null
  let saving = false
  let onSave: ((g: Shape) => Promise<void>) | null = null
  let onEnd: (() => void) | null = null

  const same = (a: Ref | null, p: number, r: number, i: number) => !!a && a.p === p && a.r === r && a.i === i

  const render = () => {
    const feats: Feature[] = []
    if (polys) {
      feats.push({ type: 'Feature', geometry: closeRings(polys, type), properties: { part: 'shape' } })
      polys.forEach((poly, p) =>
        poly.forEach((ring, r) =>
          ring.forEach((v, i) => {
            const w = ring[(i + 1) % ring.length]
            feats.push({ type: 'Feature', geometry: { type: 'Point', coordinates: v }, properties: { part: 'vertex', p, r, i, selected: same(selected, p, r, i) } })
            feats.push({ type: 'Feature', geometry: { type: 'Point', coordinates: [(v[0] + w[0]) / 2, (v[1] + w[1]) / 2] }, properties: { part: 'mid', p, r, i } })
          }),
        ),
      )
    }
    ;(map.getSource(EDIT_SOURCE) as GeoJSONSource | undefined)?.setData({ type: 'FeatureCollection', features: feats } as FeatureCollection)
  }

  const end = () => {
    const cb = onEnd
    polys = null
    selected = null
    drag = null
    onSave = null
    onEnd = null
    map.dragPan.enable()
    map.getCanvas().style.cursor = ''
    render()
    cb?.()
  }

  const remove = (ref: Ref) => {
    const ring = polys?.[ref.p]?.[ref.r]
    if (!ring) return
    if (ring.length <= 3) return notice('A ring needs at least 3 vertices')
    ring.splice(ref.i, 1)
    selected = null
    render()
  }

  const down = (e: MapMouseEvent) => {
    if (!polys) return
    const present = EDIT_HANDLE_LAYERS.filter((id) => map.getLayer(id))
    const hits = map.queryRenderedFeatures(e.point, { layers: present })
    const hit = hits.find((h) => h.properties.part === 'vertex') ?? hits[0]
    if (!hit) return
    e.preventDefault() // no map panning while a handle is dragged
    const { part, p, r, i } = hit.properties as { part: string; p: number; r: number; i: number }
    const ring = polys[p]?.[r]
    if (!ring) return
    let ref: Ref = { p, r, i }
    if (part === 'mid') {
      ring.splice(i + 1, 0, [e.lngLat.lng, e.lngLat.lat])
      ref = { p, r, i: i + 1 }
    } else if (e.originalEvent.altKey) {
      return remove(ref)
    }
    selected = ref
    drag = ref
    map.dragPan.disable()
    map.getCanvas().style.cursor = 'grabbing'
    render()
  }
  const move = (e: MapMouseEvent) => {
    if (!polys || !drag) return
    polys[drag.p][drag.r][drag.i] = [e.lngLat.lng, e.lngLat.lat]
    render()
  }
  const up = () => {
    if (!drag) return
    drag = null
    map.dragPan.enable()
    map.getCanvas().style.cursor = ''
  }
  const key = (e: KeyboardEvent) => {
    if (!polys || (e.target as HTMLElement)?.closest?.('input, textarea, select')) return
    if (e.key === 'Enter') save()
    else if (e.key === 'Escape') end()
    else if ((e.key === 'Delete' || e.key === 'Backspace') && selected) remove(selected)
    else return
    e.preventDefault()
  }
  const enter = () => !drag && polys && (map.getCanvas().style.cursor = 'pointer')
  const leave = () => !drag && polys && (map.getCanvas().style.cursor = '')

  function save() {
    if (!polys || !onSave || saving) return
    saving = true
    onSave(closeRings(polys, type))
      .then(end, () => { /* error already reported; keep editing */ })
      .finally(() => (saving = false))
  }

  map.on('mousedown', down)
  map.on('mousemove', move)
  map.on('mouseup', up)
  for (const id of EDIT_HANDLE_LAYERS) {
    map.on('mouseenter', id, enter)
    map.on('mouseleave', id, leave)
  }
  window.addEventListener('keydown', key)

  return {
    start(g, save, done) {
      if (polys) end()
      polys = openRings(g)
      type = g.type
      onSave = save
      onEnd = done
      render()
    },
    save,
    cancel: () => polys && end(),
    stop() {
      map.off('mousedown', down)
      map.off('mousemove', move)
      map.off('mouseup', up)
      for (const id of EDIT_HANDLE_LAYERS) {
        map.off('mouseenter', id, enter)
        map.off('mouseleave', id, leave)
      }
      window.removeEventListener('keydown', key)
    },
  }
}
