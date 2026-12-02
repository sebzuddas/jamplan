// Imperative access to the single MapLibre instance for toolbar and dialog actions.
import type { Map as MlMap } from 'maplibre-gl'
import type { Project } from '../types'
import { app, type EditTarget } from '../stores/app.svelte'
import { saveShape } from '../stores/features.svelte'
import type { Shape, VertexEditor } from './vertexEdit'

let map: MlMap | null = null

export const setMap = (m: MlMap | null) => (map = m)
export const getMap = () => map

export function zoomToProject(p: Project) {
  const { west, south, east, north } = p.bbox
  map?.fitBounds([[west, south], [east, north]], { padding: 40, duration: 600, pitch: map.getPitch() })
}

/** VIEW-001: switch 2D/3D keeping centre and zoom. Terrain is attached by MapView. */
export function setView3d(on: boolean) {
  map?.easeTo({ pitch: on ? 60 : 0, bearing: on ? map.getBearing() : 0, duration: 500 })
}

export const mapCenter = () => map?.getCenter()

// ---- vertex editor (one per map; MapView registers it)

let editor: VertexEditor | null = null
export const setEditor = (e: VertexEditor | null) => (editor = e)

/** Start reshaping a feature's area or keep-out zone (2D, Select tool). */
export function startEdit(t: EditTarget, g: Shape) {
  if (!editor || app.view3d) return
  editor.cancel()
  app.tool = 'select'
  app.editing = t
  editor.start(
    g,
    async (shape) => {
      try {
        await saveShape(t, shape)
        app.notice = null
      } catch (e) {
        app.notice = String(e)
        throw e
      }
    },
    () => (app.editing = null),
  )
}
export const saveEdit = () => editor?.save()
export const cancelEdit = () => editor?.cancel()
