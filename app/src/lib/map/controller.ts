// Imperative access to the single MapLibre instance for toolbar and dialog actions.
import type { Map as MlMap } from 'maplibre-gl'
import type { Project } from '../types'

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
