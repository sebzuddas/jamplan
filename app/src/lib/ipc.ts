// Typed wrappers over Tauri commands. The front end holds no simulation logic (A31).
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import type {
  BackendStatus, FeatureKind, FetchedLayer, ImportReport, LayerProgress, LayerSummary, Project, UserFeature, UserLayer,
} from './types'

export const backendStatus = () => invoke<BackendStatus>('backend_status')
export const createSite = (args: { name: string; lon: number; lat: number; extentKm: number }) =>
  invoke<Project>('create_site', args)
export const setSiteExtent = (id: string, b: { west: number; south: number; east: number; north: number }) =>
  invoke<Project>('set_site_extent', { id, ...b })
export const listProjects = () => invoke<Project[]>('list_projects')
export const openProject = (id: string) => invoke<Project>('open_project', { id })

export const layerSummary = (project: string) => invoke<LayerSummary>('layer_summary', { project })
/** `full`: fetch the whole site again (refresh); otherwise only what is missing (e.g. strips after a resize). */
export const loadLayers = (project: string, layers?: FetchedLayer[], full = false) => invoke<void>('load_layers', { project, layers, full })
export const elevationAt = (project: string, lon: number, lat: number) =>
  invoke<number | null>('elevation_at', { project, lon, lat })
export const fetchTile = (layer: string, project: string, z: number, x: number, y: number) =>
  invoke<ArrayBuffer>('tile', { layer, project, z, x, y })

export const onLayerProgress = (cb: (p: LayerProgress) => void) => listen<LayerProgress>('layer_progress', (e) => cb(e.payload))

export const listFeatures = (project: string) => invoke<UserFeature[]>('list_features', { project })
export const createFeature = (project: string, kind: FeatureKind, name: string, geometry: UserFeature['geometry']) =>
  invoke<{ layer: UserLayer; feature: UserFeature }>('create_feature', { project, kind, name, geometry })
export const updateFeature = (id: string, patch: { name?: string; geometry?: UserFeature['geometry']; properties?: Record<string, unknown> }) =>
  invoke<UserFeature>('update_feature', { id, ...patch })
export const deleteFeature = (id: string) => invoke<void>('delete_feature', { id })

export const listUserLayers = (project: string) => invoke<UserLayer[]>('list_user_layers', { project })
export const updateUserLayer = (id: string, patch: { name?: string; visible?: boolean; opacity?: number; sort?: number }) =>
  invoke<UserLayer>('update_user_layer', { id, ...patch })
export const deleteUserLayer = (id: string) => invoke<void>('delete_user_layer', { id })
export const updateOsmFeature = (id: number, patch: { heightM?: number; tags?: Record<string, string> }) =>
  invoke<void>('update_osm_feature', { id, ...patch })
export const getLayerState = (project: string) => invoke<unknown>('get_layer_state', { project })
export const setLayerState = (project: string, layerState: unknown) => invoke<void>('set_layer_state', { project, layerState })
/** Send a file's bytes as the raw request body (fast for large files). */
export const importLayer = (project: string, filename: string, bytes: Uint8Array) =>
  invoke<ImportReport[]>('import_layer', bytes, { headers: { 'x-project': project, 'x-filename': encodeURIComponent(filename) } })

// ---- RF
import type { Archetype, CoverageResult, CoverageSettings, EngineHealth, NodeSpec, Preview, RfNode } from './types'
export const listArchetypes = () => invoke<Archetype[]>('list_archetypes')
export const listNodes = (project: string) => invoke<RfNode[]>('list_nodes', { project })
export const createNode = (project: string, archetype: string, lon: number, lat: number) =>
  invoke<RfNode>('create_node', { project, archetype, lon, lat })
export const updateNode = (id: string, patch: { name?: string; spec?: NodeSpec }) => invoke<RfNode>('update_node', { id, ...patch })
export const moveNode = (id: string, lon: number, lat: number) => invoke<RfNode>('move_node', { id, lon, lat })
export const deleteNode = (id: string) => invoke<void>('delete_node', { id })
export const engineStatus = () => invoke<EngineHealth>('engine_status')
export const computeCoverage = (project: string, settings: CoverageSettings) =>
  invoke<CoverageResult>('compute_coverage', { project, settings })
export const coverageAt = (project: string, key: string | null, lon: number, lat: number) => invoke<number | null>('coverage_at', { project, key, lon, lat })
export const onRfProgress = (cb: (p: { stage: string; message: string }) => void) =>
  listen<{ stage: string; message: string }>('rf_progress', (e) => cb(e.payload))
export const previewNode = (project: string, archetype: string, lon: number, lat: number, thresholdDbm: number, rxHeightM: number) =>
  invoke<Preview>('preview_node', { project, archetype, lon, lat, thresholdDbm, rxHeightM })

import type { StoredBand } from './types'
export const listBands = (project: string) => invoke<StoredBand[]>('list_bands', { project })
export const createBand = (project: string, name: string, loMhz: number, hiMhz: number) => invoke<StoredBand>('create_band', { project, name, loMhz, hiMhz })
export const deleteBand = (id: string) => invoke<void>('delete_band', { id })
export const setLayerRole = (id: string, kind: string, bufferM: number) => invoke<void>('set_layer_role', { id, kind, bufferM })
export const keepoutZones = (project: string) => invoke<import('geojson').FeatureCollection>('keepout_zones', { project })
