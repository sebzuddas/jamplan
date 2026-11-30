// Per-viewer convenience: remember the last opened project. Storage may be unavailable; never rely on it.
const KEY = 'bp.lastProject'

export function rememberProject(id: string) {
  try { localStorage.setItem(KEY, id) } catch { /* ignore */ }
}

export function lastProject(): string | null {
  try { return localStorage.getItem(KEY) } catch { return null }
}
