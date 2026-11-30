// RF nodes on the map: GeoJSON for the circle layers, HTML name labels, and dragging (2D, Select).
import { Marker, type GeoJSONSource, type Map as MlMap, type MapMouseEvent } from 'maplibre-gl'
import type { FeatureCollection } from 'geojson'
import type { RfNode } from '../types'

export function nodesGeoJson(nodes: RfNode[], selected: string | null): FeatureCollection {
  return {
    type: 'FeatureCollection',
    features: nodes.map((n) => {
      const on = n.spec.radios.filter((r) => r.enabled)
      const comms = on.some((r) => r.function === 'comms')
      const jam = on.some((r) => r.function === 'jam')
      return {
        type: 'Feature',
        geometry: { type: 'Point', coordinates: [n.position.lon, n.position.lat] },
        properties: { id: n.id, name: n.name, selected: n.id === selected, invalid: n.problems.length > 0,
                      mix: comms && jam ? 'mixed' : comms ? 'comms' : jam ? 'jam' : 'off' },
      }
    }),
  }
}

/** Keeps one HTML label per node in sync (labels need no glyph fonts, so they work offline). */
export class NodeLabels {
  private markers = new Map<string, Marker>()
  constructor(private map: MlMap) {}

  sync(nodes: RfNode[], visible: boolean) {
    const keep = new Set(visible ? nodes.map((n) => n.id) : [])
    for (const [id, m] of this.markers) if (!keep.has(id)) (m.remove(), this.markers.delete(id))
    if (!visible) return
    for (const n of nodes) {
      let m = this.markers.get(n.id)
      if (!m) {
        const el = document.createElement('div')
        el.className = 'bp-label'
        m = new Marker({ element: el, anchor: 'left', offset: [12, 0] }).setLngLat([n.position.lon, n.position.lat]).addTo(this.map)
        this.markers.set(n.id, m)
      }
      m.getElement().textContent = n.name
      m.setLngLat([n.position.lon, n.position.lat])
    }
  }

  clear() {
    this.sync([], false)
  }
}

/** Drag nodes in 2D with the Select tool. `onDrop` persists the move. */
export function enableNodeDrag(
  map: MlMap,
  active: () => boolean,
  nodes: () => RfNode[],
  onDrop: (id: string, lon: number, lat: number) => void,
  onSelect: (id: string) => void,
  onDrag: (id: string, lon: number, lat: number) => void = () => {},
) {
  let drag: { id: string; moved: boolean } | null = null

  const down = (e: MapMouseEvent & { features?: { properties: Record<string, unknown> }[] }) => {
    const id = e.features?.[0]?.properties.id as string | undefined
    if (!id || !active()) return
    e.preventDefault()
    map.dragPan.disable()
    drag = { id, moved: false }
    onSelect(id)
  }
  const move = (e: MapMouseEvent) => {
    if (!drag) return
    drag.moved = true
    map.getCanvas().style.cursor = 'grabbing'
    // Draw the dragged node at the cursor; the store is updated on drop.
    const id = drag.id
    const moved = nodes().map((n) => (n.id === id ? { ...n, position: { lon: e.lngLat.lng, lat: e.lngLat.lat } } : n))
    ;(map.getSource('rf-nodes') as GeoJSONSource | undefined)?.setData(nodesGeoJson(moved, id))
    onDrag(id, e.lngLat.lng, e.lngLat.lat)
  }
  const up = (e: MapMouseEvent) => {
    if (!drag) return
    const d = drag
    drag = null
    map.dragPan.enable()
    map.getCanvas().style.cursor = ''
    if (d.moved) onDrop(d.id, e.lngLat.lng, e.lngLat.lat)
  }
  map.on('mousedown', 'rf-node', down)
  map.on('mousemove', move)
  map.on('mouseup', up)
  return () => {
    map.off('mousedown', 'rf-node', down)
    map.off('mousemove', move)
    map.off('mouseup', up)
  }
}
