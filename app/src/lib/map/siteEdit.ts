// Resizing the site box by dragging its corner and edge handles (2D only).
// The front end only proposes an extent; the backend validates it (0.5 to 25 km a side).
import type { GeoJSONSource, Map as MlMap, MapMouseEvent } from 'maplibre-gl'
import type { Feature, FeatureCollection } from 'geojson'
import type { BBox, Project } from '../types'

export const MAX_SIDE_KM = 25
export const MIN_SIDE_KM = 0.5

type Handle = 'nw' | 'n' | 'ne' | 'e' | 'se' | 's' | 'sw' | 'w'

const CURSORS: Record<Handle, string> = {
  nw: 'nwse-resize', se: 'nwse-resize', ne: 'nesw-resize', sw: 'nesw-resize',
  n: 'ns-resize', s: 'ns-resize', e: 'ew-resize', w: 'ew-resize',
}

// WGS84 radii of curvature, matching bp-geo's extent maths.
const A = 6_378_137
const E2 = 6.694379990141316e-3
export function sizeKm(b: BBox): [number, number] {
  const lat = ((b.north + b.south) / 2) * (Math.PI / 180)
  const w = Math.sqrt(1 - E2 * Math.sin(lat) ** 2)
  const m = (A * (1 - E2)) / w ** 3
  const n = A / w
  const rad = Math.PI / 180
  return [((b.east - b.west) * rad * n * Math.cos(lat)) / 1000, ((b.north - b.south) * rad * m) / 1000]
}

/** Terrain is fetched this far beyond the site (matches DEM_MARGIN_KM in bp-app). */
export const DEM_MARGIN_KM = 5

/** `b` grown by `km` on every side. */
export function expandKm(b: BBox, km: number): BBox {
  const lat = ((b.north + b.south) / 2) * (Math.PI / 180)
  const w = Math.sqrt(1 - E2 * Math.sin(lat) ** 2)
  const dlat = ((km * 1000) / ((A * (1 - E2)) / w ** 3)) * (180 / Math.PI)
  const dlon = ((km * 1000) / ((A / w) * Math.cos(lat))) * (180 / Math.PI)
  return { west: b.west - dlon, south: b.south - dlat, east: b.east + dlon, north: b.north + dlat }
}

export function siteGeoJson(p: Project, b: BBox = p.bbox): Feature {
  const { west: w, south: s, east: e, north: n } = b
  const [wk, hk] = sizeKm(b)
  return {
    type: 'Feature',
    geometry: { type: 'Polygon', coordinates: [[[w, s], [e, s], [e, n], [w, n], [w, s]]] },
    properties: {
      name: p.name,
      'centre lat': ((s + n) / 2).toFixed(6),
      'centre lon': ((w + e) / 2).toFixed(6),
      'width (km)': wk.toFixed(2),
      'height (km)': hk.toFixed(2),
      created: p.created_at,
    },
  }
}

export function handlesGeoJson(b: BBox): FeatureCollection {
  const mx = (b.west + b.east) / 2
  const my = (b.south + b.north) / 2
  const pts: [Handle, number, number][] = [
    ['nw', b.west, b.north], ['n', mx, b.north], ['ne', b.east, b.north], ['e', b.east, my],
    ['se', b.east, b.south], ['s', mx, b.south], ['sw', b.west, b.south], ['w', b.west, my],
  ]
  return {
    type: 'FeatureCollection',
    features: pts.map(([h, lon, lat]) => ({
      type: 'Feature',
      geometry: { type: 'Point', coordinates: [lon, lat] },
      properties: { handle: h, kind: h.length === 2 ? 'corner' : 'edge' },
    })),
  }
}

/** Move the dragged edges to the cursor, keeping each side within the limits. */
function resize(b: BBox, h: Handle, lon: number, lat: number): BBox {
  const next = { ...b }
  if (h.includes('w')) next.west = Math.min(lon, b.east - 1e-6)
  if (h.includes('e')) next.east = Math.max(lon, b.west + 1e-6)
  if (h.includes('n')) next.north = Math.max(lat, b.south + 1e-6)
  if (h.includes('s')) next.south = Math.min(lat, b.north - 1e-6)
  const [wk, hk] = sizeKm(next)
  // Reject (keep the previous value of) any side that leaves the limits.
  if (wk > MAX_SIDE_KM || wk < MIN_SIDE_KM) ((next.west = b.west), (next.east = b.east))
  if (hk > MAX_SIDE_KM || hk < MIN_SIDE_KM) ((next.south = b.south), (next.north = b.north))
  return next
}

/**
 * Wire handle dragging onto the map. `project()` returns the open project; `commit` is called
 * with the new extent on release. Returns a function that removes the listeners.
 */
export function enableSiteEdit(
  map: MlMap,
  project: () => Project | null,
  commit: (b: BBox) => void,
  onSize: (km: [number, number] | null) => void,
) {
  let drag: { handle: Handle; bbox: BBox } | null = null

  const show = (p: Project, b: BBox) => {
    ;(map.getSource('site') as GeoJSONSource | undefined)?.setData(siteGeoJson(p, b))
    ;(map.getSource('site-handles') as GeoJSONSource | undefined)?.setData(handlesGeoJson(b))
  }

  const down = (e: MapMouseEvent & { features?: { properties: Record<string, unknown> }[] }) => {
    const p = project()
    const h = e.features?.[0]?.properties.handle as Handle | undefined
    if (!p || !h) return
    e.preventDefault()
    map.dragPan.disable()
    drag = { handle: h, bbox: { ...p.bbox } }
    map.getCanvas().style.cursor = CURSORS[h]
  }
  const move = (e: MapMouseEvent) => {
    const p = project()
    if (!drag || !p) return
    drag.bbox = resize(drag.bbox, drag.handle, e.lngLat.lng, e.lngLat.lat)
    show(p, drag.bbox)
    onSize(sizeKm(drag.bbox))
  }
  const up = () => {
    if (!drag) return
    const b = drag.bbox
    drag = null
    map.dragPan.enable()
    map.getCanvas().style.cursor = ''
    onSize(null)
    commit(b)
  }
  const enter = (e: MapMouseEvent & { features?: { properties: Record<string, unknown> }[] }) => {
    const h = e.features?.[0]?.properties.handle as Handle | undefined
    if (h && !drag) map.getCanvas().style.cursor = CURSORS[h]
  }
  const leave = () => {
    if (!drag) map.getCanvas().style.cursor = ''
  }

  map.on('mousedown', 'site-handles', down)
  map.on('mouseenter', 'site-handles', enter)
  map.on('mouseleave', 'site-handles', leave)
  map.on('mousemove', move)
  map.on('mouseup', up)
  return () => {
    map.off('mousedown', 'site-handles', down)
    map.off('mouseenter', 'site-handles', enter)
    map.off('mouseleave', 'site-handles', leave)
    map.off('mousemove', move)
    map.off('mouseup', up)
  }
}
