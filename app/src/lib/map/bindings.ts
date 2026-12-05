// The map style and how each Layers-panel entry maps onto MapLibre style layers.
import type { LayerSpecification, SourceSpecification, StyleSpecification } from 'maplibre-gl'
import type { Project } from '../types'
import { tileUrl } from './protocol'
import { DEM_MARGIN_KM, expandKm, handlesGeoJson, siteGeoJson } from './siteEdit'

type PaintProp =
  | 'background-opacity' | 'fill-opacity' | 'line-opacity' | 'raster-opacity'
  | 'hillshade-exaggeration' | 'fill-extrusion-opacity' | 'circle-opacity' | 'color-relief-opacity'

export interface MapLayerPart {
  id: string
  /** Paint property scaled by the panel opacity, and its value at opacity 1. */
  opacityProp: PaintProp
  baseOpacity: number
  /** Only shown in this view mode. */
  only?: '2d' | '3d'
}

const part = (id: string, opacityProp: PaintProp, baseOpacity = 1, only?: '2d' | '3d'): MapLayerPart => ({
  id, opacityProp, baseOpacity, only,
})

export const bindings: Record<string, MapLayerPart[]> = {
  background: [part('background', 'background-opacity')],
  basemap: [part('basemap', 'raster-opacity')],
  hillshade: [part('hillshade', 'raster-opacity', 0.8)],
  elevation: [part('elevation', 'color-relief-opacity')],
  imagery: [part('imagery', 'raster-opacity')],
  roads: [part('roads-casing', 'line-opacity'), part('roads', 'line-opacity')],
  buildings: [part('buildings', 'fill-opacity', 0.85, '2d'), part('buildings-3d', 'fill-extrusion-opacity', 0.9, '3d')],
  'power-transmission': [part('pw-trans-casing', 'line-opacity', 0.55), part('pw-trans', 'line-opacity')],
  'power-distribution': [part('pw-dist-casing', 'line-opacity', 0.55), part('pw-dist', 'line-opacity')],
  'power-substations': [part('pw-sub-area', 'fill-opacity', 0.55), part('pw-sub-point', 'circle-opacity')],
  'power-plants': [part('pw-plant-area', 'fill-opacity', 0.55), part('pw-plant-point', 'circle-opacity')],
  'power-towers': [part('pw-tower', 'circle-opacity')],
  vegetation: [part('vegetation', 'fill-opacity', 0.55, '2d'), part('vegetation-3d', 'fill-extrusion-opacity', 0.6, '3d')],
  // User groups: per-layer opacity is in the feature data; these parts follow the group only.
  'g-drawn': userParts('drawn'),
  'g-imported': userParts('imported'),
  'g-aoi': userParts('aoi'),
  'g-asset': userParts('asset'),
  'g-launch': userParts('launch'),
  keepout: [part('keepout-fill', 'fill-opacity', 0.14), part('keepout-line', 'line-opacity')],
  'rf-nodes': [part('rf-node-ring', 'circle-opacity'), part('rf-node', 'circle-opacity')],
  site: [part('site-fill', 'fill-opacity', 0.06), part('site-line', 'line-opacity'), part('site-handles', 'circle-opacity', 1, '2d')],
}

/** Style parts of a tree entry: static bindings, or a generated band coverage layer (`cov:…`). */
export const partsFor = (id: string): MapLayerPart[] => bindings[id] ?? (id.startsWith('cov:') ? [part(id, 'raster-opacity')] : [])

/** Map style layer id -> Layers-panel id, for clicks. */
export const panelIdOf = (mapLayerId: string) =>
  Object.entries(bindings).find(([, parts]) => parts.some((p) => p.id === mapLayerId))?.[0]

/** Sketch layers (and the optimised layout) are always drawn on top of everything. */
export const SKETCH_LAYERS = ['sim-track', 'sim-operator', 'sim-drone', 'opt-site', 'section-line', 'section-end', 'sketch-fill', 'sketch-line', 'sketch-vertex', 'vertex-edit-fill', 'vertex-edit-line', 'vertex-edit-mid', 'vertex-edit-vertex']

const USER_IDS = (g: string) => [`${g}-point`, `${g}-line`, `${g}-outline`, `${g}-area`]
/** 1x1 transparent PNG: the coverage image before anything is computed. */
export const BLANK_PNG = 'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg=='

/** Image corners (NW, NE, SE, SW) of a box. */
export const corners = (b: { west: number; south: number; east: number; north: number }) =>
  [[b.west, b.north], [b.east, b.north], [b.east, b.south], [b.west, b.south]] as [[number, number], [number, number], [number, number], [number, number]]

export const CLICKABLE = ['rf-node', ...USER_IDS('aoi'), ...USER_IDS('asset'), ...USER_IDS('launch'), ...USER_IDS('drawn'), ...USER_IDS('imported'), 'site-fill', 'buildings', 'buildings-3d', 'vegetation', 'vegetation-3d', 'roads', 'pw-trans', 'pw-dist', 'pw-sub-area', 'pw-sub-point', 'pw-plant-area', 'pw-plant-point', 'pw-tower']

const OSM = '© OpenStreetMap contributors'

/** Offline style: every source is local or served over `bp://` (UI-008). No glyphs, so no labels yet. */
export function buildStyle(p: Project | null): StyleSpecification {
  const sources: Record<string, SourceSpecification> = {
    basemap: { type: 'raster', tiles: [tileUrl('basemap', '-')], tileSize: 256, maxzoom: 19, attribution: OSM },
  }
  const layers: LayerSpecification[] = [
    { id: 'background', type: 'background', paint: { 'background-color': '#dfe3e8' } },
    { id: 'basemap', type: 'raster', source: 'basemap' },
  ]
  if (!p) return { version: 8, sources, layers }

  const { west, south, east, north } = p.bbox
  const bounds: [number, number, number, number] = [west, south, east, north]
  const d = expandKm(p.bbox, DEM_MARGIN_KM)
  const demBounds: [number, number, number, number] = [d.west, d.south, d.east, d.north]
  Object.assign(sources, {
    dem: { type: 'raster-dem', tiles: [tileUrl('dem', p.id)], tileSize: 256, maxzoom: 14, encoding: 'terrarium', bounds: demBounds,
           attribution: 'Copernicus DEM GLO-30 © DLR, Airbus' },
    'dem-hs': { type: 'raster-dem', tiles: [tileUrl('dem', p.id)], tileSize: 256, maxzoom: 14, encoding: 'terrarium', bounds: demBounds },
    // Hillshade rendered by the backend from the whole DEM: no seams at tile borders.
    hillshade: { type: 'raster', tiles: [tileUrl('hillshade', p.id)], tileSize: 256, maxzoom: 15, bounds: demBounds },
    imagery: { type: 'raster', tiles: [tileUrl('imagery', p.id)], tileSize: 256, maxzoom: 16, bounds,
               attribution: 'Contains modified Copernicus Sentinel data' },
    osm: { type: 'vector', tiles: [tileUrl('vector', p.id)], minzoom: 10, maxzoom: 16, bounds, attribution: OSM },
    site: { type: 'geojson', data: siteGeoJson(p) },
    'site-handles': { type: 'geojson', data: handlesGeoJson(p.bbox) },
    'user-features': { type: 'geojson', data: { type: 'FeatureCollection', features: [] } },
    'draw-sketch': { type: 'geojson', data: { type: 'FeatureCollection', features: [] } },
    'vertex-edit': { type: 'geojson', data: { type: 'FeatureCollection', features: [] } },
    'rf-nodes': { type: 'geojson', data: { type: 'FeatureCollection', features: [] } },
    keepout: { type: 'geojson', data: { type: 'FeatureCollection', features: [] } },
    'opt-layout': { type: 'geojson', data: { type: 'FeatureCollection', features: [] } },
    'section-line': { type: 'geojson', data: { type: 'FeatureCollection', features: [] } },
    'sim-tracks': { type: 'geojson', data: { type: 'FeatureCollection', features: [] } },
    'sim-drones': { type: 'geojson', data: { type: 'FeatureCollection', features: [] } },
    'rf-preview': { type: 'image', url: BLANK_PNG, coordinates: corners(p.bbox) },
  } satisfies Record<string, SourceSpecification>)

  const roadWidth = ['match', ['get', 'class'],
    ['motorway', 'trunk'], 4, ['primary', 'secondary'], 3, ['tertiary', 'residential', 'unclassified'], 2, 1] as const

  layers.push(
    { id: 'elevation', type: 'color-relief', source: 'dem-hs', paint: { 'color-relief-color': elevationRamp(0, 200) } },
    { id: 'hillshade', type: 'raster', source: 'hillshade', paint: { 'raster-fade-duration': 0 } },
    { id: 'imagery', type: 'raster', source: 'imagery' },
    { id: 'roads-casing', type: 'line', source: 'osm', 'source-layer': 'roads',
      paint: { 'line-color': '#7a6f62', 'line-width': ['+', 1.5, roadWidth] as never }, layout: { 'line-cap': 'round' } },
    { id: 'roads', type: 'line', source: 'osm', 'source-layer': 'roads',
      paint: { 'line-color': ['match', ['get', 'class'], ['motorway', 'trunk', 'primary'], '#f6c26b', '#ffffff'],
               'line-width': roadWidth as never }, layout: { 'line-cap': 'round' } },
    { id: 'vegetation', type: 'fill', source: 'osm', 'source-layer': 'vegetation',
      paint: { 'fill-color': ['match', ['get', 'class'], 'scrub', '#9cbf6b', '#5f9e4f'], 'fill-outline-color': '#3f6e33' } },
    { id: 'vegetation-3d', type: 'fill-extrusion', source: 'osm', 'source-layer': 'vegetation',
      paint: { 'fill-extrusion-color': ['match', ['get', 'class'], 'scrub', '#9cbf6b', '#4f8a42'],
               'fill-extrusion-height': extrusionHeight(10, 1), 'fill-extrusion-base': 0 } },
    { id: 'buildings', type: 'fill', source: 'osm', 'source-layer': 'buildings',
      paint: { 'fill-color': ['case', ['get', 'height_estimated'], '#c4b5a5', '#a8927c'], 'fill-outline-color': '#7c6a58' } },
    { id: 'buildings-3d', type: 'fill-extrusion', source: 'osm', 'source-layer': 'buildings',
      paint: { 'fill-extrusion-color': ['case', ['get', 'height_estimated'], '#c4b5a5', '#a8927c'],
               'fill-extrusion-height': extrusionHeight(9, 1), 'fill-extrusion-base': 0 } },
    ...powerLayers(),
    { id: 'site-fill', type: 'fill', source: 'site', paint: { 'fill-color': '#4c9aff' } },
    { id: 'site-line', type: 'line', source: 'site', paint: { 'line-color': '#1f6fe5', 'line-width': 2, 'line-dasharray': [3, 2] } },
    { id: 'rf-preview', type: 'raster', source: 'rf-preview', paint: { 'raster-opacity': 0.75, 'raster-fade-duration': 0 } },
    { id: 'rf-node-ring', type: 'circle', source: 'rf-nodes',
      paint: { 'circle-radius': ['case', ['get', 'selected'], 13, 10], 'circle-color': 'rgba(0,0,0,0)',
               'circle-stroke-width': ['case', ['get', 'selected'], 3, 2],
               'circle-stroke-color': ['case', ['get', 'invalid'], '#ff4d4d', ['get', 'selected'], DRAWN_SEL, '#ffffff'] } },
    { id: 'rf-node', type: 'circle', source: 'rf-nodes',
      paint: { 'circle-radius': 7, 'circle-stroke-color': '#111', 'circle-stroke-width': 1,
               'circle-color': ['match', ['get', 'mix'], 'comms', '#2e86de', 'jam', '#e74c3c', 'mixed', '#8e44ad', '#7f8c8d'] } },
    { id: 'keepout-fill', type: 'fill', source: 'keepout', paint: { 'fill-color': '#e74c3c' } },
    { id: 'keepout-line', type: 'line', source: 'keepout', paint: { 'line-color': '#e74c3c', 'line-width': 1.5, 'line-dasharray': [3, 2] } },
    ...userLayers('drawn'),
    ...userLayers('imported'),
    ...userLayers('aoi'),
    ...userLayers('asset'),
    ...userLayers('launch'),
    // Simulation replay: drone tracks, operators (at the launch points) and drones coloured by state.
    { id: 'sim-track', type: 'line', source: 'sim-tracks', filter: ['==', ['get', 'part'], 'track'],
      paint: { 'line-color': '#d0d0d0', 'line-width': 1, 'line-opacity': 0.6, 'line-dasharray': [2, 2] } },
    { id: 'sim-operator', type: 'circle', source: 'sim-tracks', filter: ['==', ['get', 'part'], 'operator'],
      paint: { 'circle-radius': 4, 'circle-color': '#ffffff', 'circle-stroke-color': '#ff3b30', 'circle-stroke-width': 2 } },
    { id: 'sim-drone', type: 'circle', source: 'sim-drones',
      paint: { 'circle-radius': 6, 'circle-stroke-color': ['case', ['get', 'inertial'], '#ff9500', '#111111'], 'circle-stroke-width': 1.5,
               'circle-color': ['match', ['get', 'state'], 'flying', '#30d158', 'jammed', '#bf5af2', 'autonomous', '#ff9500',
                                'holding', '#ffd400', 'leaked', '#ff3b30', '#8e8e93'] } },
    // Vertical cross-section line (A to B).
    { id: 'section-line', type: 'line', source: 'section-line', filter: ['==', ['get', 'part'], 'line'],
      paint: { 'line-color': '#ffffff', 'line-width': 2.5, 'line-dasharray': [3, 1.5] } },
    // No glyphs offline, so A is a filled white marker and B a dark one (as in the panel).
    { id: 'section-end', type: 'circle', source: 'section-line', filter: ['==', ['get', 'part'], 'end'],
      paint: { 'circle-radius': 6, 'circle-color': ['match', ['get', 'label'], 'A', '#ffffff', '#111111'],
               'circle-stroke-color': ['match', ['get', 'label'], 'A', '#111111', '#ffffff'], 'circle-stroke-width': 2 } },
    // Optimised layout (not yet saved as nodes): hollow amber markers.
    { id: 'opt-site', type: 'circle', source: 'opt-layout',
      paint: { 'circle-radius': 8, 'circle-color': 'rgba(255,170,0,0.25)', 'circle-stroke-color': '#ffaa00', 'circle-stroke-width': 2.5 } },
    { id: 'sketch-fill', type: 'fill', source: 'draw-sketch', filter: ['==', ['get', 'part'], 'fill'],
      paint: { 'fill-color': DRAWN, 'fill-opacity': 0.15 } },
    { id: 'sketch-line', type: 'line', source: 'draw-sketch', filter: ['==', ['get', 'part'], 'line'],
      paint: { 'line-color': DRAWN, 'line-width': 2, 'line-dasharray': [2, 1] } },
    { id: 'sketch-vertex', type: 'circle', source: 'draw-sketch', filter: ['==', ['get', 'part'], 'vertex'],
      paint: { 'circle-radius': 4, 'circle-color': '#ffffff', 'circle-stroke-color': DRAWN, 'circle-stroke-width': 2 } },
    // Vertex editor (vertexEdit.ts): the shape, midpoint handles (add) and vertex handles.
    { id: 'vertex-edit-fill', type: 'fill', source: 'vertex-edit', filter: ['==', ['get', 'part'], 'shape'],
      paint: { 'fill-color': DRAWN_SEL, 'fill-opacity': 0.12 } },
    { id: 'vertex-edit-line', type: 'line', source: 'vertex-edit', filter: ['==', ['get', 'part'], 'shape'],
      paint: { 'line-color': DRAWN_SEL, 'line-width': 2 } },
    { id: 'vertex-edit-mid', type: 'circle', source: 'vertex-edit', filter: ['==', ['get', 'part'], 'mid'],
      paint: { 'circle-radius': 4, 'circle-color': '#ffffff', 'circle-opacity': 0.7, 'circle-stroke-color': DRAWN_SEL, 'circle-stroke-width': 1.5 } },
    { id: 'vertex-edit-vertex', type: 'circle', source: 'vertex-edit', filter: ['==', ['get', 'part'], 'vertex'],
      paint: { 'circle-radius': selected(7, 5.5), 'circle-color': selected(DRAWN_SEL, '#ffffff'), 'circle-stroke-color': '#111111', 'circle-stroke-width': 1.5 } },
    { id: 'site-handles', type: 'circle', source: 'site-handles',
      paint: { 'circle-radius': ['match', ['get', 'kind'], 'corner', 6, 5], 'circle-color': '#ffffff',
               'circle-stroke-color': '#1f6fe5', 'circle-stroke-width': 2 } },
  )
  return { version: 8, sources, layers }
}

/** Feature height [m] times the vertical exaggeration, so buildings and trees scale with terrain. */
export const extrusionHeight = (fallback: number, exaggeration: number) =>
  ['*', ['coalesce', ['get', 'height_m'], fallback], exaggeration] as never

/** Colour stops of the elevation ramp, low to high (also drawn as the legend). */
export const RAMP_COLOURS = ['#2c7bb6', '#abd9e9', '#a6d96a', '#fee08b', '#d7a35a', '#8c5a2b', '#f5f5f5']

/** Elevation colour ramp spread over [lo, hi] metres. */
export function elevationRamp(lo: number, hi: number) {
  const span = Math.max(hi - lo, 1)
  const stops = RAMP_COLOURS.flatMap((c, i) => [lo + (span * i) / (RAMP_COLOURS.length - 1), c])
  return ['interpolate', ['linear'], ['elevation'], ...stops] as never
}

const DRAWN = '#d633c4'
const DRAWN_SEL = '#ffd400'
/** Paint value that differs for the selected drawn feature. */
const selected = (on: unknown, off: unknown) => ['case', ['get', 'selected'], on, off] as never

type UserGroup = 'drawn' | 'imported' | 'aoi' | 'asset' | 'launch'
const USER_COLOUR: Record<UserGroup, string> = { drawn: '#d633c4', imported: '#1f9bd6', aoi: '#2ecc71', asset: '#f39c12', launch: '#ff3b30' }

function userParts(g: UserGroup): MapLayerPart[] {
  return [part(`${g}-area`, 'fill-opacity', 1), part(`${g}-outline`, 'line-opacity'), part(`${g}-line`, 'line-opacity'), part(`${g}-point`, 'circle-opacity')]
}

/** Style layers for one user group. Opacity per user layer comes from the feature's `opacity`. */
function userLayers(g: UserGroup): LayerSpecification[] {
  const colour = USER_COLOUR[g]
  const inGroup = ['==', ['get', 'group'], g]
  const kind = (k: string) => ['all', inGroup, ['==', ['get', 'kind'], k]] as never
  const op = (base: number) => ['*', base, ['coalesce', ['get', 'opacity'], 1]] as never
  return [
    { id: `${g}-area`, type: 'fill', source: 'user-features', filter: kind('area'),
      layout: { 'fill-sort-key': ['get', 'sort'] }, paint: { 'fill-color': colour, 'fill-opacity': op(0.25) } },
    { id: `${g}-outline`, type: 'line', source: 'user-features', filter: kind('area'),
      layout: { 'line-sort-key': ['get', 'sort'] },
      paint: { 'line-color': selected(DRAWN_SEL, colour), 'line-width': selected(3.5, 2), 'line-opacity': op(1) } },
    { id: `${g}-line`, type: 'line', source: 'user-features', filter: kind('line'),
      layout: { 'line-cap': 'round', 'line-join': 'round', 'line-sort-key': ['get', 'sort'] },
      paint: { 'line-color': selected(DRAWN_SEL, colour), 'line-width': selected(4, 2.5), 'line-opacity': op(1) } },
    { id: `${g}-point`, type: 'circle', source: 'user-features', filter: kind('point'),
      layout: { 'circle-sort-key': ['get', 'sort'] },
      paint: { 'circle-color': selected(DRAWN_SEL, colour), 'circle-radius': selected(8, 6), 'circle-opacity': op(1),
               'circle-stroke-color': '#ffffff', 'circle-stroke-width': 2, 'circle-stroke-opacity': op(1) } },
  ]
}


/** OpenInfraMap's voltage colour scale (same OSM data, styled their way for readability). */
const KV_COLOURS: [number, string][] = [[0, '#7a7a85'], [10, '#6e97b8'], [25, '#55b555'], [52, '#b59f10'],
  [132, '#b55d00'], [220, '#c73030'], [330, '#b54eb2'], [550, '#00c1cf']]

/** Power network from OSM, split by role; lines coloured by voltage (`kv`, highest circuit). */
function powerLayers(): LayerSpecification[] {
  const src = { source: 'osm', 'source-layer': 'power' } as const
  const cls = (...c: string[]) => ['in', ['get', 'class'], ['literal', c]]
  const geom = (t: string) => ['==', ['geometry-type'], t]
  const line = ['all', geom('LineString'), cls('line', 'minor_line', 'cable')]
  const kv = ['coalesce', ['get', 'kv'], 0]
  const colour = ['step', kv, ...KV_COLOURS.flatMap(([v, c], i) => (i === 0 ? [c] : [v, c]))] as never
  // Width grows with zoom and voltage.
  const width = (k: number, extra = 0) => ['interpolate', ['linear'], ['zoom'], 10, 1 * k + extra, 14, 2.5 * k + extra, 18, 5 * k + extra] as never
  const trans = ['all', line, ['>=', kv, 132]] as never
  const dist = ['all', line, ['<', kv, 132]] as never
  const casing = (id: string, filter: never, k: number): LayerSpecification => ({
    id, type: 'line', ...src, filter, layout: { 'line-cap': 'round', 'line-join': 'round' },
    paint: { 'line-color': '#101114', 'line-opacity': 0.55, 'line-width': width(k, 2) },
  })
  return [
    casing('pw-dist-casing', dist, 0.8),
    { id: 'pw-dist', type: 'line', ...src, filter: dist, layout: { 'line-cap': 'round', 'line-join': 'round' },
      paint: { 'line-color': colour, 'line-width': width(0.8) } },
    casing('pw-trans-casing', trans, 1.4),
    { id: 'pw-trans', type: 'line', ...src, filter: trans, layout: { 'line-cap': 'round', 'line-join': 'round' },
      paint: { 'line-color': colour, 'line-width': width(1.4) } },
    { id: 'pw-sub-area', type: 'fill', ...src, filter: ['all', geom('Polygon'), cls('substation')] as never,
      paint: { 'fill-color': '#f0b429', 'fill-outline-color': '#5c3d00' } },
    { id: 'pw-sub-point', type: 'circle', ...src, filter: ['all', geom('Point'), cls('substation', 'transformer')] as never,
      paint: { 'circle-color': '#f0b429', 'circle-radius': ['interpolate', ['linear'], ['zoom'], 10, 4, 16, 8] as never,
               'circle-stroke-color': '#2a1c00', 'circle-stroke-width': 1.5 } },
    { id: 'pw-plant-area', type: 'fill', ...src, filter: ['all', geom('Polygon'), cls('plant', 'generator')] as never,
      paint: { 'fill-color': '#9b59b6', 'fill-outline-color': '#3b1f47' } },
    { id: 'pw-plant-point', type: 'circle', ...src, filter: ['all', geom('Point'), cls('plant', 'generator')] as never,
      paint: { 'circle-color': '#9b59b6', 'circle-radius': ['interpolate', ['linear'], ['zoom'], 10, 5, 16, 9] as never,
               'circle-stroke-color': '#ffffff', 'circle-stroke-width': 1.5 } },
    { id: 'pw-tower', type: 'circle', ...src, minzoom: 13, filter: ['all', geom('Point'), cls('tower', 'pole', 'portal')] as never,
      paint: { 'circle-color': '#ffffff', 'circle-stroke-color': '#333', 'circle-stroke-width': 1,
               'circle-radius': ['interpolate', ['linear'], ['zoom'], 13, 1.5, 17, 4] as never } },
  ]
}

/** Legend entries for the power network group. */
export const POWER_LEGEND: [string, string][] = [
  ['#00c1cf', '≥ 550 kV'], ['#b54eb2', '330 kV'], ['#c73030', '220 kV'], ['#b55d00', '132 kV'], ['#b59f10', '52 kV'],
  ['#55b555', '25 kV'], ['#6e97b8', '10 kV'], ['#7a7a85', '< 10 kV / unknown'], ['#f0b429', 'substation'], ['#9b59b6', 'plant / generator'],
]

/** Coverage legend: matches RAMP in bp-app (threshold − 30 dB to threshold + 30 dB). */
export const COVERAGE_RAMP = ['#313695', '#4575b4', '#74add1', '#fee090', '#f46d43', '#a50026']
