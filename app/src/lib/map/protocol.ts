// `bp://<layer>/<project>/<z>/<x>/<y>` tiles, served by the Rust backend over IPC.
// No remote resources reach the webview (UI-008).
import { addProtocol, setWorkerUrl } from 'maplibre-gl'
// Vite bundles the worker (with its shared chunk) and gives us its URL. MapLibre's own lookup,
// relative to its module, breaks under Vite's dependency pre-bundling and in production builds.
import workerUrl from 'maplibre-gl/dist/maplibre-gl-worker.mjs?worker&url'
import { fetchTile } from '../ipc'

// 1x1 transparent PNG used when the backend has no raster tile.
const EMPTY_PNG = Uint8Array.from(
  atob('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg=='),
  (c) => c.charCodeAt(0),
).buffer

let registered = false

/** Configure MapLibre (worker and `bp://` tiles). Call before creating the map. */
export function registerProtocol() {
  if (registered) return
  registered = true
  setWorkerUrl(workerUrl)
  addProtocol('bp', async (params) => {
    const m = /^bp:\/\/([^/]+)\/([^/]+)\/(\d+)\/(\d+)\/(\d+)/.exec(params.url)
    if (!m) throw new Error(`bad tile url ${params.url}`)
    const [, layer, project, z, x, y] = m
    const data = await fetchTile(layer, project, +z, +x, +y)
    const empty = !data || data.byteLength === 0
    return { data: empty && layer !== 'vector' ? EMPTY_PNG.slice(0) : data }
  })
}

export const tileUrl = (layer: string, project: string) => `bp://${layer}/${project}/{z}/{x}/{y}`
