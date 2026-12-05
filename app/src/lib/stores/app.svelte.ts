import type { BackendStatus, LayerSummary, LonLat, Project } from '../types'

export type Tool = 'select' | 'point' | 'line' | 'area' | 'node'

/** A polygon being reshaped with the vertex editor: a feature's area or its keep-out zone. */
export interface EditTarget {
  kind: 'area' | 'keepout'
  featureId: string
  /** Shown while editing, e.g. "AoI 1 keep-out". */
  label: string
}

export type Selection =
  | { kind: 'none' }
  | { kind: 'drawn'; id: string }
  | { kind: 'layer'; layerId: string }
  | { kind: 'feature'; layerId: string; properties: Record<string, unknown>; osm?: OsmEditable }

/** Editable fields of a clicked OSM feature. */
export interface OsmEditable {
  id: number
  layerId: string
  height_m: number | null
  height_estimated: boolean
  edited: boolean
  name: string
}

/** Global UI state. Mutate the fields directly; Svelte 5 runes track them. */
export const app = $state({
  status: null as BackendStatus | null,
  statusError: null as string | null,
  project: null as Project | null,
  summary: null as LayerSummary | null,
  cursor: null as LonLat | null,
  elevation: null as number | null,
  zoom: 0,
  view3d: false,
  /** Vertical exaggeration of terrain and extrusions in 3D. */
  exaggeration: 2,
  /** 3D diagnostics: whether terrain is attached and the rendered height at the map centre. */
  terrain: null as null | { on: boolean; centre_m: number | null },
  /** Width and height [km] while the site box is being dragged. */
  dragSizeKm: null as [number, number] | null,
  selection: { kind: 'none' } as Selection,
  dialog: null as null | 'new-site' | 'open-project',
  tool: 'select' as Tool,
  /** In-progress sketch: vertex count and length [m] (area: perimeter so far). */
  sketch: null as null | { vertices: number; length_m: number },
  /** Coverage value [dBm] under the cursor. */
  coverage: null as number | null,
  /** Last user-facing error from a map action, shown in the status bar. */
  notice: null as string | null,
  /** Result of an import or export, shown over the map until dismissed (successes fade). */
  toast: null as null | { text: string; ok: boolean; at: number },
  /** The area being drawn with the area tool becomes a new area of interest. */
  drawingAoi: false,
  /** The point placed with the point tool becomes a drone launch site. */
  drawingLaunch: false,
  /** The line drawn with the line tool becomes a vertical cross-section. */
  drawingSection: false,
  /** Polygon being reshaped with the vertex editor (2D, Select tool). */
  editing: null as EditTarget | null,
})

/** Show the outcome of an action over the map. */
export function toast(text: string, ok = true) {
  app.toast = { text, ok, at: Date.now() }
}
