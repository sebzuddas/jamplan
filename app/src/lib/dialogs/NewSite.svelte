<script lang="ts">
  import Dialog from './Dialog.svelte'
  import { app } from '../stores/app.svelte'
  import { createSite } from '../ipc'
  import { mapCenter } from '../map/controller'
  import { setProject } from '../project.svelte'

  const MAX_KM = 25 // MAP-001 raised to 25 km (Seb, 30 Nov 2026)
  const c = mapCenter()
  let name = $state('')
  let lat = $state(c ? +c.lat.toFixed(5) : 51.5)
  let lon = $state(c ? +c.lng.toFixed(5) : -0.12)
  let extentKm = $state(5)
  let error = $state<string | null>(null)
  let busy = $state(false)

  // Client-side checks for quick feedback; the backend is authoritative and states its own reason.
  const problem = $derived(
    !Number.isFinite(lat) || lat < -80 || lat > 80 ? 'Latitude must be between -80 and 80.'
    : !Number.isFinite(lon) || lon < -180 || lon > 180 ? 'Longitude must be between -180 and 180.'
    : !(extentKm > 0 && extentKm <= MAX_KM) ? `Extent must be greater than 0 and at most ${MAX_KM} km.`
    : null,
  )

  function useMapCentre() {
    const m = mapCenter()
    if (m) ((lat = +m.lat.toFixed(5)), (lon = +m.lng.toFixed(5)))
  }

  async function submit(e: SubmitEvent) {
    e.preventDefault()
    if (problem) return
    busy = true
    error = null
    try {
      const p = await createSite({ name, lat, lon, extentKm })
      app.dialog = null
      await setProject(p)
    } catch (err) {
      error = String(err)
    } finally {
      busy = false
    }
  }
</script>

<Dialog title="New site" onclose={() => (app.dialog = null)}>
  <form onsubmit={submit}>
    <label>Name <input bind:value={name} placeholder="optional" /></label>
    <div class="pair">
      <label>Latitude (°) <input type="number" step="any" bind:value={lat} required /></label>
      <label>Longitude (°) <input type="number" step="any" bind:value={lon} required /></label>
    </div>
    <button type="button" class="link" onclick={useMapCentre}>Use current map centre</button>
    <label>Extent (km, square) <input type="number" min="0.5" max={MAX_KM} step="0.5" bind:value={extentKm} required /></label>
    <p class="hint">Default 5 km × 5 km, maximum {MAX_KM} km × {MAX_KM} km. Drag the box's handles on the map to resize later.</p>
    {#if problem}<p class="err">{problem}</p>{/if}
    {#if error}<p class="err">{error}</p>{/if}
    <div class="actions">
      <button type="button" onclick={() => (app.dialog = null)}>Cancel</button>
      <button type="submit" class="primary" disabled={!!problem || busy}>{busy ? 'Creating…' : 'Create site'}</button>
    </div>
  </form>
</Dialog>

<style>
  form { display: flex; flex-direction: column; gap: 8px; }
  label { display: flex; flex-direction: column; gap: 3px; color: var(--muted); }
  .pair { display: grid; grid-template-columns: 1fr 1fr; gap: 8px; }
  .link { align-self: flex-start; background: none; border: 0; color: var(--accent); padding: 0; cursor: pointer; }
  .hint { margin: 0; color: var(--muted); font-size: 12px; }
  .err { margin: 0; color: #ff6b6b; }
  .actions { display: flex; justify-content: flex-end; gap: 6px; margin-top: 4px; }
</style>
