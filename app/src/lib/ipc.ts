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
import type { Archetype, CoverageResult, CoverageSettings, CrossSection, EngineHealth, LonLat, NodeSpec, Preview, RfNode } from './types'
export const listArchetypes = () => invoke<Archetype[]>('list_archetypes')
export const listNodes = (project: string) => invoke<RfNode[]>('list_nodes', { project })
export const createNode = (project: string, archetype: string, lon: number, lat: number) =>
  invoke<RfNode>('create_node', { project, archetype, lon, lat })
export const updateNode = (id: string, patch: { name?: string; spec?: NodeSpec }) => invoke<RfNode>('update_node', { id, ...patch })
export const moveNode = (id: string, lon: number, lat: number) => invoke<RfNode>('move_node', { id, lon, lat })
/** Height of the OSM building under a point [m] (9 m when untagged), or null off buildings. */
export const buildingHeightAt = (project: string, lon: number, lat: number) => invoke<number | null>('building_height_at', { project, lon, lat })
export const deleteNode = (id: string) => invoke<void>('delete_node', { id })
export const engineStatus = () => invoke<EngineHealth>('engine_status')
export const computeCoverage = (project: string, settings: CoverageSettings) =>
  invoke<CoverageResult>('compute_coverage', { project, settings })
/** Coverage along a line at every height (vertical cross-section); Quick model. */
export const crossSection = (project: string, settings: CoverageSettings, a: LonLat, b: LonLat, aboveM?: number, dzM?: number) =>
  invoke<CrossSection>('cross_section', { project, settings, a, b, aboveM, dzM })
export const coverageAt = (project: string, key: string | null, lon: number, lat: number) => invoke<number | null>('coverage_at', { project, key, lon, lat })
export const onRfProgress = (cb: (p: { stage: string; message: string }) => void) =>
  listen<{ stage: string; message: string }>('rf_progress', (e) => cb(e.payload))
export const previewNode = (project: string, archetype: string, lon: number, lat: number, thresholdDbm: number, rxHeightM: number) =>
  invoke<Preview>('preview_node', { project, archetype, lon, lat, thresholdDbm, rxHeightM })

import type { StoredBand } from './types'
export const listBands = (project: string) => invoke<StoredBand[]>('list_bands', { project })
export const createBand = (project: string, name: string, loMhz: number, hiMhz: number) => invoke<StoredBand>('create_band', { project, name, loMhz, hiMhz })
export const deleteBand = (id: string) => invoke<void>('delete_band', { id })
/** `force` replaces keep-out zones the user edited by hand (otherwise the change is refused). */
export const setLayerRole = (id: string, kind: string, bufferM: number, force = false) =>
  invoke<void>('set_layer_role', { id, kind, bufferM, force })
export const updateKeepout = (id: string, geometry: import('geojson').Polygon | import('geojson').MultiPolygon) =>
  invoke<void>('update_keepout', { id, geometry })
export const regenerateKeepout = (id: string) => invoke<void>('regenerate_keepout', { id })
export const keepoutZones = (project: string) => invoke<import('geojson').FeatureCollection>('keepout_zones', { project })

// ---- Placement optimisation
import type { LayoutScore, OptIteration, OptProgress, OptSettings, RunSummary, Site } from './types'
export const optimisePlacement = (project: string, settings: OptSettings) => invoke<RunSummary>('optimise_placement', { project, settings })
export const cancelOptimisation = () => invoke<void>('cancel_optimisation')
export const listRuns = (project: string) => invoke<RunSummary[]>('list_runs', { project })
export const runIterations = (run: string) => invoke<OptIteration[]>('run_iterations', { run })
export const deleteRun = (run: string) => invoke<void>('delete_run', { run })
/** Creates RF nodes at the run's switched-on sites, or at `layout`'s when edited by hand (all or none); returns how many. */
export const saveLayoutAsNodes = (project: string, run: string, layout: Site[] | null = null) =>
  invoke<number>('save_layout_as_nodes', { project, run, layout })
/** Scores a hand-edited layout with the run's settings; nothing is stored. */
export const scoreLayout = (project: string, run: string, layout: Site[]) => invoke<LayoutScore>('score_layout', { project, run, layout })
export const onOptProgress = (cb: (p: OptProgress) => void) => listen<OptProgress>('opt_progress', (e) => cb(e.payload))

// ---- Drone-wave simulation
import type { DroneProfile, SimProgress, SimRun, SimSettings, SimTrace } from './types'
export const simulate = (project: string, settings: SimSettings) => invoke<SimRun>('simulate', { project, settings })
export const cancelSimulation = () => invoke<void>('cancel_simulation')
export const listSimRuns = (project: string) => invoke<SimRun[]>('list_sim_runs', { project })
export const simTrace = (run: string, trial: number) => invoke<SimTrace>('sim_trace', { run, trial })
export const droneProfiles = () => invoke<DroneProfile[]>('drone_profiles')
export const onSimProgress = (cb: (p: SimProgress) => void) => listen<SimProgress>('sim_progress', (e) => cb(e.payload))

// ---- Scenario documents (SCN-009, INT-007 to INT-014)
import type { ScenarioImport, Site as OptSite } from './types'
/** The project as a scenario document (GeoJSON text); nodes alone with `placementOnly`. */
export const exportScenario = (project: string, placementOnly: boolean, simulation: SimSettings | null) =>
  invoke<string>('export_scenario', { project, placementOnly, simulation, optimiser: null })
/** An optimised layout (edited or not) as a placement document. */
export const exportLayout = (project: string, run: string, layout: OptSite[] | null) => invoke<string>('export_layout', { project, run, layout })
export const importScenario = (project: string, text: string, replace: boolean) => invoke<ScenarioImport>('import_scenario', { project, text, replace })
/** Save text into Downloads; returns the path written. */
/** The simulation settings of a scenario document, validated, without importing anything else. */
export const scenarioSettings = (text: string) => invoke<SimSettings>('scenario_settings', { text })
export const saveDownload = (filename: string, text: string) => invoke<string>('save_download', { filename, text })
