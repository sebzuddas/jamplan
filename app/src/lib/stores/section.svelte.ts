// Vertical cross-section ("curtain") along a line drawn on the map: the active band's product at
// every height. The backend returns all levels at once, so scrolling through heights is free.
import { crossSection } from '../ipc'
import type { CrossSection, LonLat } from '../types'
import { app } from './app.svelte'
import { assets, bandSettings, computeVisibleBands } from './assets.svelte'

export const section = $state({
  /** End points A and B of the line; null until drawn. */
  line: null as [LonLat, LonLat] | null,
  result: null as CrossSection | null,
  computing: false,
  error: null as string | null,
})

/** Start drawing a cross-section line with the Line tool (first and last vertex are used). */
export function drawSection() {
  if (!app.project) return
  app.drawingSection = true
  app.tool = 'line'
}

export function setSectionLine(coords: number[][]) {
  if (coords.length < 2) return
  const [a, b] = [coords[0], coords[coords.length - 1]]
  section.line = [{ lon: a[0], lat: a[1] }, { lon: b[0], lat: b[1] }]
  void computeSection()
}

export function closeSection() {
  section.line = null
  section.result = null
  section.error = null
}

let pending = false
/** Compute the curtain for the active band; a request made while one runs is run once after it. */
export async function computeSection() {
  const p = app.project
  const key = assets.activeBand
  if (!p || !section.line || !key) return
  if (section.computing) return void (pending = true)
  const st = assets.bands[key]
  const settings = st ? bandSettings(key, st.product) : null
  if (!settings) {
    section.error = st?.product === 'js' ? 'add a drone launch site to map J/S against a drone link' : 'choose a band in RF analysis first'
    return
  }
  section.computing = true
  try {
    section.result = await crossSection(p.id, { ...settings, engine: 'quick' }, section.line[0], section.line[1])
    section.error = null
  } catch (e) {
    section.error = String(e).replace(/^Error: /, '')
  } finally {
    section.computing = false
    if (pending) {
      pending = false
      void computeSection()
    }
  }
}

/** Show a height of the curtain on the map: switches the map to an AMSL slice at that level. */
export function showLevelOnMap(z: number) {
  const s = assets.settings
  if (s.rx_datum === 'amsl' && s.rx_height_m === z) return
  s.rx_datum = 'amsl'
  s.rx_height_m = z
  computeVisibleBands()
}
