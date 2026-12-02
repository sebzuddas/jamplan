export interface LonLat { lon: number; lat: number }
export interface BBox { west: number; south: number; east: number; north: number }

export interface Project {
  id: string
  name: string
  center: LonLat
  bbox: BBox
  /** Longest side [km]. */
  extent_km: number
  width_km: number
  height_km: number
  created_at: string
}

export interface BackendStatus { version: string; db_ok: boolean; db_error: string | null; offline: boolean }

export type FeatureKind = 'point' | 'line' | 'area'
export interface UserLayer {
  id: string
  name: string
  kind: 'drawn' | 'imported' | 'aoi' | 'asset'
  source: string | null
  visible: boolean
  opacity: number
  sort: number
  feature_count: number
  buffer_m: number
}
export interface ImportReport { layer: UserLayer; imported: number; skipped: string[]; repaired: number }

export interface UserFeature {
  id: string
  layer_id: string
  kind: FeatureKind
  name: string
  geometry: import('geojson').Point | import('geojson').LineString | import('geojson').Polygon
    | import('geojson').MultiPoint | import('geojson').MultiLineString | import('geojson').MultiPolygon
  properties: Record<string, unknown>
  length_m: number | null
  area_m2: number | null
  /** The keep-out zone of this (mission) feature was edited by hand. */
  keepout_edited: boolean
}

export interface DemSummary { source: string; tiles: number; resolution_m: [number, number] | null; bounds: BBox | null }
export interface OsmCounts { roads: number; buildings: number; power: number; vegetation: number; buildings_height_estimated: number }
export interface ImageryScene { provider: string; item_id: string; acquired_at: string; cloud_cover: number | null; tile_template: string }
export interface LayerSummary { extents: Record<string, BBox>; dem: DemSummary | null; dem_range: [number, number] | null; osm: OsmCounts; imagery: ImageryScene | null }

export type FetchedLayer = 'dem' | 'osm' | 'imagery'
export interface LayerProgress {
  project_id: string
  layer: FetchedLayer
  state: 'loading' | 'ready' | 'failed' | 'offline'
  message: string
  done: number
  total: number
}

// ---- RF assets (bp-world) and coverage (Sionna RT)
export type RadioFunction = 'comms' | 'jam'
export type Pattern = { type: 'omni' } | { type: 'sector'; beamwidth_deg: number }
export type Strategy = { type: 'spot' } | { type: 'barrage' } | { type: 'sweep'; span_mhz: number }
export type Role = 'provide_c2' | 'provide_data' | 'provide_relay' | 'deny_command' | 'deny_video' | 'deny_navigation' | 'deny_mesh' | 'unassigned'
export interface Radio {
  name: string
  function: RadioFunction
  enabled: boolean
  pattern: Pattern
  gain_dbi: number
  azimuth_deg: number
  freq_mhz: number
  bandwidth_mhz: number
  power_w: number
  power_max_w: number
  efficiency: number
  role: Role
  strategy: Strategy | null
  required_sinr_db: number | null
}
export interface NodeSpec {
  platform: 'mast' | 'vehicle' | 'airborne'
  height_agl_m: number
  max_height_m: number
  power_budget_w: number
  overhead_w: number
  radios: Radio[]
}
export interface RfNode {
  id: string
  name: string
  archetype: string | null
  position: LonLat
  spec: NodeSpec
  draw_w: number | null
  problems: string[]
}
export interface Archetype { id: string; name: string; description: string; node: NodeSpec }
export interface EngineHealth { engine: string; contract: number; sionna_rt: string; mitsuba: string; drjit: string; variant: string; backend: string }
export interface CoverageSettings {
  /** quick: native first-order model (fast, Planning); sionna: ray tracing (Engineering). */
  engine: 'quick' | 'sionna'
  product: Product
  rx_height_m: number
  cell_m: number | null
  threshold_dbm: number
  max_depth: number
  samples_per_tx: number
  diffraction: boolean
  seed: number
  band_mhz?: [number, number] | null
  overrides?: { node: string; lon: number; lat: number }[]
  key?: string | null
}
export interface CoverageResult {
  project: string
  key: string | null
  product: string
  bounds: BBox
  nx: number
  ny: number
  cell_m: [number, number]
  threshold_dbm: number
  unit: 'dBm' | 'dB'
  noise_dbm: number
  aoi: AoiStats[]
  stats: { cells: number; above: number; above_minus10: number; above_plus10: number; no_path: number; min_dbm: number; max_dbm: number }
  transmitters: number
  model_card: [string, string][]
  warnings: string[]
  timing_s: number
  image_png_b64: string
}
export interface Preview { product: 'comms' | 'jamming'; bounds: BBox; above: number; image_png_b64: string }

/** rss: strongest comms radio; total: all emitters (linear sum); sinr: best comms / (others + noise); jamming: jammers summed. */
export type Product = 'rss' | 'total' | 'sinr' | 'jamming'
export interface AoiStats { layer_id: string; name: string; cells: number; above: number; above_minus10: number; above_plus10: number; min: number }
export interface StoredBand { id: string; name: string; lo_mhz: number; hi_mhz: number }

// ---- Placement optimisation (bp-opt): settings, results and recorded iterations
export interface PsoSettings { swarm: number; iterations: number; w_max: number; w_min: number; c1: number; c2: number; v_max: number; seed: number }
export interface OptSettings {
  archetype: string
  /** Index of the archetype radio whose coverage is optimised. */
  radio: number
  k: number
  a1: number
  a2: number
  threshold_dbm: number
  rx_height_m: number
  points_per_side: number
  pso: PsoSettings
}
export interface Site { lon: number; lat: number; on: boolean }
export interface AreaScore { id: string; name: string; points: number; coverage: number; coverage_minus10: number; coverage_plus10: number }
export interface OptScore { coverage: number; coverage_minus10: number; coverage_plus10: number; per_area: AreaScore[]; nodes_on: number; in_keepout: number }
export interface OptResult {
  best: Site[]
  best_fitness: number
  score: OptScore
  iterations: number
  points: number
  timing_s: number
  model_card: [string, string][]
}
export type RunStatus = 'running' | 'done' | 'cancelled' | 'failed'
export interface RunSummary {
  id: string
  experiment_id: string
  kind: string
  name: string
  settings: OptSettings
  seed: number
  status: RunStatus
  /** Seconds since the Unix epoch. */
  started_at: number
  finished_at: number | null
  result: OptResult | null
  error: string | null
  iterations: number
}
export interface OptIteration { iter: number; best_fitness: number; coverage: number; nodes_on: number; best_layout: Site[] }
export interface OptProgress extends OptIteration { run: string; iterations: number }
