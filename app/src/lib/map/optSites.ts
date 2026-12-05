// Optimised layout markers (amber, not yet saved as nodes): GeoJSON, and dragging them by hand
// (2D, Select) so the layout can be adjusted and rescored before it is saved.
import type { GeoJSONSource, Map as MlMap, MapMouseEvent } from 'maplibre-gl'
import type { Site } from '../types'

/** Switched-on sites as points; `i` is the site's index in the full layout (off sites included). */
export function sitesGeoJson(layout: Site[]): GeoJSON.FeatureCollection {
  return {
    type: 'FeatureCollection',
    features: layout.flatMap((x, i) =>
      x.on ? [{ type: 'Feature' as const, geometry: { type: 'Point' as const, coordinates: [x.lon, x.lat] }, properties: { i } }] : []),
  }
}

/** Drag amber markers. The marker follows the cursor; `onDrop` stores the move and rescores. */
export function enableSiteDrag(map: MlMap, active: () => boolean, layout: () => Site[], onDrop: (i: number, lon: number, lat: number) => void) {
  let drag: { i: number; moved: boolean } | null = null

  const down = (e: MapMouseEvent & { features?: { properties: Record<string, unknown> }[] }) => {
    const i = e.features?.[0]?.properties.i
    if (typeof i !== 'number' || !active()) return
    e.preventDefault()
    map.dragPan.disable()
    drag = { i, moved: false }
  }
  const move = (e: MapMouseEvent) => {
    if (!drag) return
    drag.moved = true
    map.getCanvas().style.cursor = 'grabbing'
    const i = drag.i
    const moved = layout().map((x, k) => (k === i ? { ...x, lon: e.lngLat.lng, lat: e.lngLat.lat } : x))
    ;(map.getSource('opt-layout') as GeoJSONSource | undefined)?.setData(sitesGeoJson(moved))
  }
  const up = (e: MapMouseEvent) => {
    if (!drag) return
    const d = drag
    drag = null
    map.dragPan.enable()
    map.getCanvas().style.cursor = ''
    if (d.moved) onDrop(d.i, e.lngLat.lng, e.lngLat.lat)
  }
  const enter = () => active() && !drag && (map.getCanvas().style.cursor = 'grab')
  const leave = () => !drag && (map.getCanvas().style.cursor = '')
  map.on('mousedown', 'opt-site', down)
  map.on('mousemove', move)
  map.on('mouseup', up)
  map.on('mouseenter', 'opt-site', enter)
  map.on('mouseleave', 'opt-site', leave)
  return () => {
    map.off('mousedown', 'opt-site', down)
    map.off('mousemove', move)
    map.off('mouseup', up)
    map.off('mouseenter', 'opt-site', enter)
    map.off('mouseleave', 'opt-site', leave)
  }
}
