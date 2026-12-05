// Drone-wave simulation: settings, the running simulation's progress, past runs, and the replay
// of a recorded trial. Everything shown comes from the store (SIM-013); the replay interpolates
// positions between stored samples (VIEW-005).
import { cancelSimulation, deleteRun, droneProfiles, listSimRuns, onSimProgress, simTrace, simulate } from '../ipc'
import type { DroneProfile, SimEvent, SimProgress, SimRun, SimSample, SimSettings, SimWave } from '../types'
import { app } from './app.svelte'
import { assets } from './assets.svelte'

/** Waves whose origin the user chose by hand; every other wave follows the launch sites. */
const originChosen = new WeakSet<SimWave>()

/** The user picks a wave's origin: it is no longer changed for them. */
export function chooseOrigin(wave: SimWave, origin: SimWave['origin']) {
  wave.origin = origin
  originChosen.add(wave)
}

/** Launch sites are the default origin whenever the project has any; threat directions otherwise. */
export function defaultOrigins(hasSites: boolean) {
  for (const w of sim.settings.scenario.waves) {
    if (!originChosen.has(w)) w.origin = hasSites ? 'sites' : 'directions'
  }
}

/** A new wave: threat directions unless launch sites are given. */
export function newWave(origin: SimWave['origin'] = 'directions'): SimWave {
  return {
    groups: [{ profile: 'fpv-a0', count: 2 }, { profile: 'fpv-a4', count: 1 }, { profile: 'fw-a2', count: 1 }],
    origin, sites: [], site_jitter_m: 30,
    start_s: 0, spacing_s: 10, bearing_deg: 0, spread_deg: 90, bearings: 2, jitter_deg: 10, distance_m: 3000,
    altitude_agl_m: null, speed_m_s: null,
  }
}

export const sim = $state({
  settings: {
    scenario: {
      waves: [newWave()],
      standoff_m: 100, wind_m_s: 0, wind_from_deg: 270, duration_s: 600, physics_hz: 20, rf_hz: 2, operator_agl_m: 2,
    },
    trials: 100, seed: 1, record_trials: 1,
  } as SimSettings,
  profiles: [] as DroneProfile[],
  running: false,
  runningProject: null as string | null,
  progress: null as SimProgress | null,
  runs: [] as SimRun[],
  /** Run shown in the panel and replayed on the map. */
  selected: null as string | null,
  /** Recorded trial being replayed. */
  trial: 0,
  events: [] as SimEvent[],
  /** Replay clock [ms of simulated time]. */
  t_ms: 0,
  end_ms: 0,
  playing: false,
  speed: 4,
  error: null as string | null,
})

/** Samples per drone in time order (not reactive per element: replaced as a whole). */
let tracks = $state.raw<Map<number, SimSample[]>>(new Map())
export const simTracks = () => tracks

export async function loadProfiles() {
  if (!sim.profiles.length) sim.profiles = await droneProfiles().catch(() => [])
}

export async function loadSimRuns(project: string | null) {
  sim.runs = project ? await listSimRuns(project).catch(() => []) : []
  if (!sim.runs.some((r) => r.id === sim.selected)) await selectSimRun(null)
}

export async function selectSimRun(id: string | null, trial = 0) {
  sim.selected = id
  sim.trial = trial
  sim.playing = false
  sim.events = []
  sim.t_ms = 0
  sim.end_ms = 0
  tracks = new Map()
  if (!id) return
  try {
    const t = await simTrace(id, trial)
    if (sim.selected !== id || sim.trial !== trial) return
    const m = new Map<number, SimSample[]>()
    for (const s of t.samples) {
      const list = m.get(s.drone)
      if (list) list.push(s)
      else m.set(s.drone, [s])
    }
    tracks = m
    sim.events = t.events
    sim.end_ms = t.samples.reduce((a, s) => Math.max(a, s.t_ms), 0)
  } catch (e) {
    sim.error = String(e)
  }
}

/** A drone's state at time t: interpolated position, the mode and links of the last sample. */
export function droneAt(list: SimSample[], t: number): SimSample | null {
  if (!list.length || t < list[0].t_ms) return null
  if (t >= list[list.length - 1].t_ms) return list[list.length - 1]
  let lo = 0
  let hi = list.length - 1
  while (hi - lo > 1) {
    const mid = (lo + hi) >> 1
    if (list[mid].t_ms <= t) lo = mid
    else hi = mid
  }
  const a = list[lo]
  const b = list[hi]
  const k = (t - a.t_ms) / Math.max(1, b.t_ms - a.t_ms)
  return { ...a, lon: a.lon + (b.lon - a.lon) * k, lat: a.lat + (b.lat - a.lat) * k, alt_m: a.alt_m + (b.alt_m - a.alt_m) * k }
}

export async function runSimulation() {
  const p = app.project
  if (!p || sim.running) return
  sim.error = null
  sim.running = true
  sim.runningProject = p.id
  sim.progress = null
  const unlisten = await onSimProgress((pr) => {
    if (!sim.progress || pr.done > sim.progress.done) sim.progress = pr
  })
  try {
    // The RF panel's excess-loss slider applies to every link and is recorded with the run (VIEW-008).
    const settings = $state.snapshot(sim.settings)
    settings.scenario.attenuation = $state.snapshot(assets.settings.attenuation)
    const run = await simulate(p.id, settings)
    if (app.project?.id === p.id) {
      await loadSimRuns(p.id)
      await selectSimRun(run.id)
    }
  } catch (e) {
    sim.error = String(e)
    if (app.project?.id === p.id) await loadSimRuns(p.id)
  } finally {
    unlisten()
    sim.running = false
    sim.runningProject = null
    sim.progress = null
  }
}

export function cancelSim() {
  void cancelSimulation()
}

export async function removeSimRun(id: string) {
  sim.error = null
  try {
    await deleteRun(id)
    if (app.project) await loadSimRuns(app.project.id)
  } catch (e) {
    sim.error = String(e)
  }
}
