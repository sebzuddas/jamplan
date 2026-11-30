// Digitising points, lines and areas on the map (QGIS-style).
//   Point: click.  Line/area: click to add vertices; double-click or Enter to finish;
//   Backspace removes the last vertex; Esc cancels.
import type { Feature, FeatureCollection, Position } from 'geojson'
import type { GeoJSONSource, Map as MlMap, MapMouseEvent } from 'maplibre-gl'
import type { Tool } from '../stores/app.svelte'
import type { FeatureKind, UserFeature } from '../types'

export const SKETCH_SOURCE = 'draw-sketch'

/** Haversine length of a path [m]; for live feedback only (stored lengths come from PostGIS). */
export function pathLength(pts: Position[]): number {
  let d = 0
  for (let i = 1; i < pts.length; i++) {
    const [lon1, lat1] = pts[i - 1].map((v) => (v * Math.PI) / 180)
    const [lon2, lat2] = pts[i].map((v) => (v * Math.PI) / 180)
    const h = Math.sin((lat2 - lat1) / 2) ** 2 + Math.cos(lat1) * Math.cos(lat2) * Math.sin((lon2 - lon1) / 2) ** 2
    d += 2 * 6_371_008.8 * Math.asin(Math.sqrt(h))
  }
  return d
}

interface Options {
  tool: () => Tool
  onFinish: (kind: FeatureKind, geometry: UserFeature['geometry']) => void
  onSketch: (s: null | { vertices: number; length_m: number }) => void
}

export function enableDrawing(map: MlMap, opts: Options) {
  let pts: Position[] = []
  let cursor: Position | null = null

  const render = () => {
    const tool = opts.tool()
    const feats: Feature[] = []
    const path = cursor ? [...pts, cursor] : pts
    if (tool === 'area' && path.length >= 3) {
      feats.push({ type: 'Feature', geometry: { type: 'Polygon', coordinates: [[...path, path[0]]] }, properties: { part: 'fill' } })
    }
    if (path.length >= 2) {
      const ring = tool === 'area' && path.length >= 3 ? [...path, path[0]] : path
      feats.push({ type: 'Feature', geometry: { type: 'LineString', coordinates: ring }, properties: { part: 'line' } })
    }
    for (const p of pts) feats.push({ type: 'Feature', geometry: { type: 'Point', coordinates: p }, properties: { part: 'vertex' } })
    ;(map.getSource(SKETCH_SOURCE) as GeoJSONSource | undefined)?.setData({ type: 'FeatureCollection', features: feats } as FeatureCollection)
    const closing = tool === 'area' && pts.length >= 2 ? [...pts, pts[0]] : pts
    opts.onSketch(pts.length ? { vertices: pts.length, length_m: pathLength(cursor ? [...pts, cursor] : closing) } : null)
  }

  const reset = () => {
    pts = []
    cursor = null
    render()
  }

  const finish = () => {
    const tool = opts.tool()
    if (tool === 'line' && pts.length >= 2) opts.onFinish('line', { type: 'LineString', coordinates: pts })
    else if (tool === 'area' && pts.length >= 3) opts.onFinish('area', { type: 'Polygon', coordinates: [[...pts, pts[0]]] })
    else return // not enough vertices yet: keep drawing
    reset()
  }

  const drawingTool = () => {
    const t = opts.tool()
    return t === 'point' || t === 'line' || t === 'area' ? t : null
  }

  const click = (e: MapMouseEvent) => {
    const tool = drawingTool()
    if (!tool) return // select, node placement, etc. are handled elsewhere
    const p: Position = [e.lngLat.lng, e.lngLat.lat]
    if (tool === 'point') return opts.onFinish('point', { type: 'Point', coordinates: p })
    // A double-click fires two clicks first; ignore a repeat of the same vertex.
    const last = pts[pts.length - 1]
    if (last && Math.abs(last[0] - p[0]) < 1e-9 && Math.abs(last[1] - p[1]) < 1e-9) return
    pts.push(p)
    render()
  }
  const dblclick = (e: MapMouseEvent) => {
    if (opts.tool() === 'line' || opts.tool() === 'area') {
      e.preventDefault()
      finish()
    }
  }
  const move = (e: MapMouseEvent) => {
    if (!pts.length) return
    cursor = [e.lngLat.lng, e.lngLat.lat]
    render()
  }
  const key = (e: KeyboardEvent) => {
    if (!drawingTool() || (e.target as HTMLElement)?.closest?.('input, textarea')) return
    if (e.key === 'Escape') reset()
    else if (e.key === 'Enter') finish()
    else if (e.key === 'Backspace' && pts.length) {
      pts.pop()
      render()
    }
  }

  map.on('click', click)
  map.on('dblclick', dblclick)
  map.on('mousemove', move)
  window.addEventListener('keydown', key)
  return {
    /** Call when the tool changes: drops any unfinished sketch. */
    reset,
    stop() {
      map.off('click', click)
      map.off('dblclick', dblclick)
      map.off('mousemove', move)
      window.removeEventListener('keydown', key)
    },
  }
}
