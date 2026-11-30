<script lang="ts">
  import { app } from './stores/app.svelte'
  import { setView3d, zoomToProject } from './map/controller'
  import type { Tool } from './stores/app.svelte'
  import { importFile } from './stores/features.svelte'
  import { assets } from './stores/assets.svelte'

  let fileInput: HTMLInputElement
  let importing = $state(false)

  async function onFiles(e: Event) {
    const input = e.target as HTMLInputElement
    const files = [...(input.files ?? [])]
    input.value = ''
    importing = true
    try {
      for (const f of files) app.notice = await importFile(f)
    } catch (err) {
      app.notice = `Import failed: ${err}`
    } finally {
      importing = false
    }
  }

  const TOOLS: { id: Tool; label: string; key: string; title: string }[] = [
    { id: 'select', label: '↖ Select', key: 'V', title: 'Select and inspect features; drag the site handles (V)' },
    { id: 'point', label: '● Point', key: 'P', title: 'Add points (P)' },
    { id: 'line', label: '╱ Line', key: 'L', title: 'Draw a line: click vertices, double-click or Enter to finish (L)' },
    { id: 'area', label: '⬠ Area', key: 'A', title: 'Draw an area: click vertices, double-click or Enter to finish (A)' },
  ]

  function onKey(e: KeyboardEvent) {
    if ((e.target as HTMLElement)?.closest?.('input, textarea') || e.ctrlKey || e.metaKey || e.altKey) return
    if (app.tool === 'node' && (e.key === 'Enter' || e.key === 'Escape')) {
      app.tool = 'select'
      assets.placing = null
      return
    }
    if (e.key === '2' || e.key === '3') return toggle3d(e.key === '3')
    if (e.key.toUpperCase() === 'Z' && app.project) return zoomToProject(app.project)
    const t = TOOLS.find((t) => t.key === e.key.toUpperCase())
    if (t && app.project) app.tool = t.id
    else if (e.key === 'Escape' && app.tool !== 'select' && !app.sketch) app.tool = 'select'
  }

  function toggle3d(on: boolean) {
    app.view3d = on
    setView3d(on)
  }
</script>

<svelte:window onkeydown={onKey} />

<nav class="toolbar">
  <span class="brand">Bullet Proof</span>
  <button onclick={() => (app.dialog = 'new-site')}>New site…</button>
  <button onclick={() => (app.dialog = 'open-project')}>Open…</button>
  <button onclick={() => fileInput.click()} disabled={!app.project || importing}
    title="Import vector layers: GeoJSON, GeoPackage, zipped Shapefile, KML, GPX">{importing ? 'Importing…' : 'Import…'}</button>
  <input bind:this={fileInput} type="file" multiple hidden onchange={onFiles}
    accept=".geojson,.json,.gpkg,.zip,.kml,.kmz,.gpx,.shp,.csv" />
  <button onclick={() => app.project && zoomToProject(app.project)} disabled={!app.project} title="Zoom to site (Z)">Zoom to site</button>
  <span class="sep"></span>
  <div class="seg" role="group" aria-label="Tools">
    {#each TOOLS as t (t.id)}
      <button class:active={app.tool === t.id} disabled={!app.project} title={t.title} onclick={() => (app.tool = t.id)}>{t.label}</button>
    {/each}
  </div>
  <span class="sep"></span>
  <div class="seg" role="group" aria-label="View">
    <button class:active={!app.view3d} onclick={() => toggle3d(false)} title="2D map (2)">2D</button>
    <button class:active={app.view3d} onclick={() => toggle3d(true)} title="3D view (3); tilt with Ctrl+drag or Shift+↑↓">3D</button>
  </div>
  {#if app.view3d}
    <label class="exag" title="Vertical exaggeration: terrain, buildings and vegetation are drawn this many times taller than true scale">
      Vertical ×{app.exaggeration.toFixed(1)}
      <input type="range" min="1" max="5" step="0.5" bind:value={app.exaggeration} />
    </label>
  {/if}
  <span class="spacer"></span>
  {#if app.project}<span class="project">{app.project.name}</span>{/if}
</nav>

<style>
  .toolbar { display: flex; align-items: center; gap: 6px; padding: 4px 8px; background: var(--panel); border-bottom: 1px solid var(--border); }
  .brand { font-weight: 600; margin-right: 10px; }
  .sep { width: 1px; align-self: stretch; background: var(--border); margin: 2px 4px; }
  .spacer { flex: 1; }
  .project { color: var(--muted); }
  .exag { display: flex; align-items: center; gap: 6px; color: var(--muted); font-variant-numeric: tabular-nums; }
  .exag input { width: 110px; }
  .seg { display: flex; }
  .seg button { border-radius: 0; }
  .seg button:first-child { border-radius: 4px 0 0 4px; }
  .seg button:last-child { border-radius: 0 4px 4px 0; border-left: 0; }
  .seg button.active { background: var(--accent); border-color: var(--accent); color: #fff; }
</style>
