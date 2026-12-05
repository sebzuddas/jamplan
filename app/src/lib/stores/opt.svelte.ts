// Placement optimisation: settings, the running optimiser's progress, and past runs read back
// from the store (SIM-013).
import { cancelOptimisation, deleteRun, listNodes, listRuns, onOptProgress, optimisePlacement, runIterations, saveLayoutAsNodes, scoreLayout } from '../ipc'
import type { LayoutScore, OptIteration, OptProgress, OptSettings, RunSummary, Site } from '../types'
import { app } from './app.svelte'
import { assets, autoCoverage } from './assets.svelte'

export const opt = $state({
  settings: {
    archetype: 'relay-uhf', radio: 0, k: 3, a1: 0.9, a2: 0.1, threshold_dbm: -90, rx_height_m: 1.5, points_per_side: 30,
    pso: { swarm: 30, iterations: 100, w_max: 0.9, w_min: 0.4, c1: 1.05, c2: 1.05, v_max: 0.2, seed: 1 },
    siting: { power_weight: 0.1, tree_penalty: 0.2, reach_m: 300, use_roofs: true },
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
  /** The selected run's layout with sites moved by hand, rescored after each move. */
  edited: null as { run: string; layout: Site[]; score: LayoutScore | null; scoring: boolean } | null,
})

/** The layout drawn on the map: live while running, else the selected run's best. */
export function shownLayout(): Site[] {
  if (opt.running) return opt.runningProject === app.project?.id ? (opt.progress?.best_layout ?? []) : []
  if (opt.edited && opt.edited.run === opt.selected) return opt.edited.layout
  return opt.runs.find((r) => r.id === opt.selected)?.result?.best ?? []
}

/** Sites of the shown layout can be dragged: a finished run is selected and nothing is running. */
export const sitesEditable = () => !opt.running && !!opt.runs.find((r) => r.id === opt.selected)?.result

let scoreToken = 0

/** Move site `index` of the selected run's layout to a new position, then rescore the layout. */
export async function moveSite(index: number, lon: number, lat: number) {
  const p = app.project
  const run = opt.selected
  const best = opt.runs.find((r) => r.id === run)?.result?.best
  if (!p || !run || !best) return
  if (opt.edited?.run !== run) opt.edited = { run, layout: best.map((x) => ({ ...x })), score: null, scoring: false }
  const e = opt.edited
  e.layout[index] = { ...e.layout[index], lon, lat }
  e.scoring = true
  const token = ++scoreToken
  try {
    const score = await scoreLayout(p.id, run, $state.snapshot(e.layout))
    if (token === scoreToken && opt.edited === e) e.score = score
  } catch (err) {
    if (token === scoreToken) opt.error = String(err)
  } finally {
    if (token === scoreToken && opt.edited === e) e.scoring = false
  }
}

/** Put the selected run's layout back as the optimiser left it. */
export function resetEdits() {
  scoreToken++
  opt.edited = null
}

export async function loadRuns(project: string | null) {
  opt.runs = project ? await listRuns(project).catch(() => []) : []
  if (!opt.runs.some((r) => r.id === opt.selected)) await selectRun(null)
}

export async function selectRun(id: string | null) {
  if (opt.edited?.run !== id) resetEdits()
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
    // The RF panel's excess-loss slider applies to the run and is recorded with it (VIEW-008).
    const run = await optimisePlacement(p.id, { ...$state.snapshot(opt.settings), attenuation: $state.snapshot(assets.settings.attenuation) })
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
    const edited = opt.edited?.run === id ? $state.snapshot(opt.edited.layout) : null
    const n = await saveLayoutAsNodes(p.id, id, edited)
    assets.nodes = await listNodes(p.id)
    autoCoverage()
    app.notice = `${n} RF node${n === 1 ? '' : 's'} created from the ${edited ? 'edited' : 'optimised'} layout`
  } catch (e) {
    opt.error = String(e)
  }
}
