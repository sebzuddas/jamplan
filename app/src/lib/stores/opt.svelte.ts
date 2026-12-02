// Placement optimisation: settings, the running optimiser's progress, and past runs read back
// from the store (SIM-013).
import { cancelOptimisation, deleteRun, listNodes, listRuns, onOptProgress, optimisePlacement, runIterations, saveLayoutAsNodes } from '../ipc'
import type { OptIteration, OptProgress, OptSettings, RunSummary, Site } from '../types'
import { app } from './app.svelte'
import { assets, autoCoverage } from './assets.svelte'

export const opt = $state({
  settings: {
    archetype: 'relay-uhf', radio: 0, k: 3, a1: 0.9, a2: 0.1, threshold_dbm: -90, rx_height_m: 1.5, points_per_side: 30,
    pso: { swarm: 30, iterations: 100, w_max: 0.9, w_min: 0.4, c1: 1.05, c2: 1.05, v_max: 0.2, seed: 1 },
  } as OptSettings,
  running: false,
  /** Project the running optimiser works on. */
  runningProject: null as string | null,
  /** Latest progress of the running optimiser. */
  progress: null as OptProgress | null,
  /** Iterations received from the running optimiser (for the live plot). */
  live: [] as OptIteration[],
  runs: [] as RunSummary[],
  /** Run shown in the panel and on the map. */
  selected: null as string | null,
  iterations: [] as OptIteration[],
  error: null as string | null,
})

/** The layout drawn on the map: live while running, else the selected run's best. */
export function shownLayout(): Site[] {
  if (opt.running) return opt.runningProject === app.project?.id ? (opt.progress?.best_layout ?? []) : []
  return opt.runs.find((r) => r.id === opt.selected)?.result?.best ?? []
}

export async function loadRuns(project: string | null) {
  opt.runs = project ? await listRuns(project).catch(() => []) : []
  if (!opt.runs.some((r) => r.id === opt.selected)) await selectRun(null)
}

export async function selectRun(id: string | null) {
  opt.selected = id
  opt.iterations = []
  if (!id) return
  try {
    const its = await runIterations(id)
    if (opt.selected === id) opt.iterations = its
  } catch (e) {
    opt.error = String(e)
  }
}

export async function runOptimiser() {
  const p = app.project
  if (!p || opt.running) return
  opt.error = null
  opt.running = true
  opt.runningProject = p.id
  opt.progress = null
  opt.live = []
  const unlisten = await onOptProgress((pr) => {
    opt.progress = pr
    opt.live.push(pr)
  })
  try {
    const run = await optimisePlacement(p.id, $state.snapshot(opt.settings))
    if (app.project?.id === p.id) {
      await loadRuns(p.id)
      await selectRun(run.id)
    }
  } catch (e) {
    opt.error = String(e)
    if (app.project?.id === p.id) await loadRuns(p.id)
  } finally {
    unlisten()
    opt.running = false
    opt.runningProject = null
    opt.progress = null
    opt.live = []
  }
}

export function cancelOptimiser() {
  void cancelOptimisation()
}

export async function removeRun(id: string) {
  opt.error = null
  try {
    await deleteRun(id)
    if (app.project) await loadRuns(app.project.id)
  } catch (e) {
    opt.error = String(e)
  }
}

export async function saveRunAsNodes(id: string) {
  const p = app.project
  if (!p) return
  opt.error = null
  try {
    const n = await saveLayoutAsNodes(p.id, id)
    assets.nodes = await listNodes(p.id)
    autoCoverage()
    app.notice = `${n} RF node${n === 1 ? '' : 's'} created from the optimised layout`
  } catch (e) {
    opt.error = String(e)
  }
}
