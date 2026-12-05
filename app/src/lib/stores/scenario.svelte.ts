// Scenario documents (SCN-009, SCN-010, INT-007 to INT-014): export the project, its placement or
// an optimised layout as GeoJSON into Downloads, and import a document into the project. The
// toolbar's Import and Export menus call these; outcomes are shown with `toast`.
import { exportLayout, exportScenario, importScenario, listNodes, saveDownload, scenarioSettings } from '../ipc'
import { app, toast } from './app.svelte'
import { assets, autoCoverage } from './assets.svelte'
import { loadFeatures } from './features.svelte'
import { opt } from './opt.svelte'
import { chooseOrigin, sim } from './sim.svelte'

const slug = (s: string) => s.replace(/[^\p{L}\p{N}]+/gu, '-').replace(/^-|-$/g, '').toLowerCase() || 'site'
const stamp = () => new Date().toISOString().slice(0, 16).replace(/[-:]/g, '').replace('T', '-')

async function save(kind: string, ext: string, text: string) {
  const p = app.project!
  const path = await saveDownload(`${slug(p.name)}-${kind}-${stamp()}.${ext}`, text)
  toast(`Saved ${path}`)
}

async function attempt(what: string, f: () => Promise<void>) {
  try {
    await f()
  } catch (e) {
    toast(`${what} failed: ${e}`, false)
  }
}

/** The whole scenario (nodes, mission layers, launch sites, simulation settings), or the placement alone. */
export async function exportProject(placementOnly: boolean) {
  const p = app.project
  if (!p) return
  await attempt('Export', async () => {
    const settings = placementOnly ? null : $state.snapshot(sim.settings)
    await save(placementOnly ? 'placement' : 'scenario', 'geojson', await exportScenario(p.id, placementOnly, settings))
  })
}

/** An optimised layout, with any hand edits, as a placement document. */
export async function exportRunLayout(run: string) {
  const p = app.project
  if (!p) return
  await attempt('Export', async () => {
    const edited = opt.edited?.run === run ? $state.snapshot(opt.edited.layout) : null
    await save('layout', 'geojson', await exportLayout(p.id, run, edited))
  })
}

/** The Simulate panel's settings as JSON, the form `bp export --settings` and batch `params` take. */
export async function exportSimSettings() {
  if (!app.project) return
  await attempt('Export', () => save('sim-settings', 'json', JSON.stringify($state.snapshot(sim.settings), null, 2)))
}

function takeSettings(s: typeof sim.settings) {
  sim.settings = s
  for (const w of sim.settings.scenario.waves) chooseOrigin(w, w.origin)
}

/** Import a scenario document: its nodes, mission layers and launch sites are added to the project
 *  (with `replace`, the project's own are deleted first), and its simulation settings replace the
 *  Simulate panel's. */
export async function importScenarioFile(file: File, replace = false) {
  const p = app.project
  if (!p) return
  await attempt('Scenario import', async () => {
    const r = await importScenario(p.id, await file.text(), replace)
    await loadFeatures(p.id)
    assets.nodes = await listNodes(p.id)
    autoCoverage()
    if (r.simulation) takeSettings(r.simulation)
    for (const n of r.notes) console.warn(`scenario import: ${n}`)
    const parts = [`${r.nodes} node${r.nodes === 1 ? '' : 's'}`, `${r.areas} area${r.areas === 1 ? '' : 's'}`, `${r.launch_sites} launch site${r.launch_sites === 1 ? '' : 's'}`]
    toast(`${replace ? 'Replaced the site with' : 'Imported'} ${parts.join(', ')}${r.simulation ? ' and the simulation settings' : ''} from ${file.name}` + (r.notes.length ? ` (${r.notes.join('; ')})` : ''))
  })
}

/** Take only the simulation settings: from a scenario document, or a bare settings JSON file. */
export async function importSettingsFile(file: File) {
  if (!app.project) return
  await attempt('Settings import', async () => {
    takeSettings(await scenarioSettings(await file.text()))
    toast(`Simulation settings taken from ${file.name}`)
  })
}
