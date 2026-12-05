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
  kind: 'drawn' | 'imported' | 'aoi' | 'asset' | 'launch'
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
  /** Mast: radio height above the platform's base (ground or roof) [m]; at most max_height_m. */
  height_agl_m: number
  max_height_m: number
  /** Structure the node stands on, such as a roof [m]; 0 on the ground. Antenna = mount + mast. */
  mount_m: number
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
  /** Datum of rx_height_m (VIEW-009): above the surface, or a level slice above mean sea level. */
  rx_datum: RxDatum
  /** User-set excess loss (VIEW-008). */
  attenuation: Excess
  /** The red link a `js` map is for. */
  js_link?: JsLink | null
}
export type RxDatum = 'agl' | 'amsl'
/** Excess path loss: flat dB on every path plus dB/km over the path length. Not a weather model. */
export interface Excess { flat_db: number; db_per_km: number }
/** A red drone link for the J/S map: operator at a launch site, drone at each cell. */
export interface JsLink { launch: LonLat; operator_agl_m?: number; profile: string; role: 'command' | 'gnss' }
/** A vertical cross-section ("curtain") along a line: distance × height AMSL. */
export interface CrossSection {
  product: string
  unit: 'dBm' | 'dB'
  threshold_dbm: number
  a: LonLat
  b: LonLat
  length_m: number
  nx: number
  ny: number
  z_min_m: number
  z_max_m: number
  dz_m: number
  ground_m: number[]
  /** Row-major from the top level; null below ground or where nothing arrives. */
  values: (number | null)[]
  image_png_b64: string
  model_card: [string, string][]
  warnings: string[]
  timing_s: number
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
  /** Lowest and highest terrain over the site [m AMSL]. */
  ground_m: [number, number] | null
}
export interface Preview { product: 'comms' | 'jamming'; bounds: BBox; above: number; image_png_b64: string }

/** rss: strongest comms radio; total: all emitters (linear sum); sinr: best comms / (others + noise); jamming: jammers summed. */
export type Product = 'rss' | 'total' | 'sinr' | 'jamming' | 'js'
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
  siting: SitingSettings
  /** Excess loss applied to the run (VIEW-008); taken from the RF panel's slider. */
  attenuation?: Excess
}
/** How sites are judged beyond coverage (OPT-020). */
export interface SitingSettings {
  /** Weight a3 of power near the sites. */
  power_weight: number
  /** Weight a4 of trees at the sites. */
  tree_penalty: number
  /** Power credit falls to 0 this far from a power feature [m]. */
  reach_m: number
  /** A node on a building stands on its roof. */
  use_roofs: boolean
}
/** What a site offers: roof height [m], power credit and tree cover in [0, 1]. */
export interface SiteInfo { roof_m: number; power: number; trees: number }
export interface Site { lon: number; lat: number; on: boolean }
export interface AreaScore { id: string; name: string; points: number; coverage: number; coverage_minus10: number; coverage_plus10: number }
export interface OptScore { coverage: number; coverage_minus10: number; coverage_plus10: number; per_area: AreaScore[]; nodes_on: number; in_keepout: number }
export interface OptResult {
  best: Site[]
  best_fitness: number
  score: OptScore
  /** Per site of `best` (older runs have none). */
  sites?: SiteInfo[]
  iterations: number
  points: number
  timing_s: number
  model_card: [string, string][]
}
export type RunStatus = 'running' | 'done' | 'cancelled' | 'failed'
/** A stored run: an optimisation by default, or a simulation (`SimRun`). */
/** A layout scored as a run scores its best (a hand-edited layout). */
export interface LayoutScore { fitness: number; score: OptScore; sites: SiteInfo[] }
export interface RunSummary<S = OptSettings, R = OptResult> {
  id: string
  experiment_id: string
  kind: string
  name: string
  settings: S
  seed: number
  status: RunStatus
  /** Seconds since the Unix epoch. */
  started_at: number
  finished_at: number | null
  result: R | null
  error: string | null
  iterations: number
}
export interface OptIteration { iter: number; best_fitness: number; coverage: number; nodes_on: number; best_layout: Site[] }
export interface OptProgress extends OptIteration { run: string; iterations: number }

// ---- Drone-wave simulation (bp-sim)
export interface SimGroup { profile: string; count: number }
export interface SimWave {
  groups: SimGroup[]
  /** Where the drones start: threat directions (from outside the site) or marked launch sites. */
  origin: 'directions' | 'sites'
  /** Launch sites (layer names) this wave uses; empty means all of them. */
  sites: string[]
  /** Random launch offset around a site [m]. */
  site_jitter_m: number
  start_s: number
  spacing_s: number
  /** Threat direction from the asset, degrees clockwise from north. */
  bearing_deg: number
  spread_deg: number
  bearings: number
  jitter_deg: number
  distance_m: number
  altitude_agl_m: number | null
  speed_m_s: number | null
}
export interface Scenario {
  waves: SimWave[]
  standoff_m: number
  wind_m_s: number
  wind_from_deg: number
  duration_s: number
  physics_hz: number
  rf_hz: number
  operator_agl_m: number
  /** Excess loss applied to every link (VIEW-008); taken from the RF panel's slider. */
  attenuation?: Excess
}
export interface SimSettings { scenario: Scenario; trials: number; seed: number; record_trials: number }
export type Autonomy = 'A0' | 'A1' | 'A2' | 'A3' | 'A4' | 'A5'
export type LinkRole = 'command' | 'video' | 'gnss'
export interface DroneLinkSpec {
  role: LinkRole
  freq_mhz: number
  bandwidth_mhz: number
  failsafe_s: number
  response: string
  model: { type: 'analog' | 'digital'; [k: string]: unknown }
}
export interface DroneProfile {
  id: string
  name: string
  autonomy: Autonomy
  airframe: { class: 'multirotor' | 'fixed_wing'; [k: string]: unknown }
  cruise_agl_m: number
  endurance_s: number
  drift_m_s: number
  links: DroneLinkSpec[]
  /** Reactive routing: weave, and detour on sensed jamming (none when `avoid` is null). */
  nav: DroneNav
}
export interface DroneNav {
  weave_m: number
  waypoints: number
  avoid: { detect_jn_db: number; memory_m: number; detour_deg: number; probe_s: number } | null
}
export type SimOutcome = 'leaked' | 'crashed' | 'landed' | 'returned' | 'exhausted' | 'airborne' | 'not_launched'
export type SimMode = 'pending' | 'flying' | 'autonomous' | 'hover' | 'returning' | 'landing' | 'leaked' | 'crashed' | 'landed' | 'returned' | 'exhausted'
export interface ProfileStats {
  profile: string
  autonomy: Autonomy
  immune: boolean
  drones: number
  leaked: number
  neutralised: number
  by_jamming: number
  by_range: number
  held_off: number
  not_launched: number
}
export interface SimSummary {
  trials: number
  protected: number
  p_protect: number
  ci95: [number, number]
  protected_all: number
  p_protect_all: number
  ci95_all: [number, number]
  mean_leaked: number
  mean_residual: number
  by_profile: ProfileStats[]
  outcomes: [SimOutcome, number][]
}
export interface DroneResult {
  drone: number
  profile: string
  autonomy: Autonomy
  immune: boolean
  outcome: SimOutcome
  cause: 'jamming' | 'range' | null
  t_end_s: number
  launch_s: number
  launch: { lon: number; lat: number }
  aim: { lon: number; lat: number }
}
export interface SimTrialResult { index: number; seed: string; recorded: boolean; leaked: number; residual: number; neutralised: number; drones: DroneResult[] | null }
export interface SimResult {
  summary: SimSummary
  trials: SimTrialResult[]
  target_kind: 'asset' | 'aoi'
  targets: string[]
  launch_sites?: string[]
  jam_radios: number
  nodes: number
  duration_s: number
  timing_s: number
  model_card: [string, string][]
}
export type SimRun = RunSummary<SimSettings, SimResult>
export interface SimLinkSample { role: LinkRole; q: number; js_db: number; sinr_db: number; up: boolean }
export interface SimSample {
  trial: number
  drone: number
  t_ms: number
  lon: number
  lat: number
  alt_m: number
  heading_deg: number
  speed_m_s: number
  mode: SimMode
  inertial: boolean
  links: SimLinkSample[]
}
export interface SimEvent { trial: number; t_ms: number; drone: number; kind: string; detail: string }
export interface SimTrace { samples: SimSample[]; events: SimEvent[] }
export interface SimProgress { run: string; done: number; trials: number }

/** What a scenario import created (bp_exp::doc::Imported). */
export interface ScenarioImport {
  nodes: number
  areas: number
  launch_sites: number
  layers: number
  simulation: SimSettings | null
  optimiser: unknown
  notes: string[]
}
