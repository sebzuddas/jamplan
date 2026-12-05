<script lang="ts">
  import { app } from './stores/app.svelte'
  import { setView3d, zoomToProject } from './map/controller'
  import type { Tool } from './stores/app.svelte'
  import { importFile } from './stores/features.svelte'
  import { assets, stepZ } from './stores/assets.svelte'
  import { exportProject, exportRunLayout, exportSimSettings, importScenarioFile, importSettingsFile } from './stores/scenario.svelte'
  import { opt } from './stores/opt.svelte'
  import { drawSection } from './stores/section.svelte'

  // A section draw abandoned (another tool chosen) does not turn the next line into a section.
  $effect(() => {
    if (app.tool !== 'line') app.drawingSection = false
  })

  let fileInput: HTMLInputElement
  let scenarioInput: HTMLInputElement
  let importing = $state(false)
  let exporting = $state(false)
  /** The open menu, if any. */
  let menu = $state<null | 'import' | 'export'>(null)
  /** What the scenario file picker is for. */
  let scenarioMode: 'add' | 'replace' | 'settings' = 'add'
  /** "Replace" needs a second click. */
  let armReplace = $state(false)

  const layoutRun = $derived(opt.runs.find((r) => r.id === opt.selected && r.result))

  function open(m: 'import' | 'export') {
    menu = menu === m ? null : m
    armReplace = false
  }

  function pickScenario(mode: typeof scenarioMode) {
    if (mode === 'replace' && !armReplace) {
      armReplace = true
      return
    }
    scenarioMode = mode
    menu = null
    armReplace = false
    scenarioInput.click()
  }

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

  async function onScenario(e: Event) {
    const input = e.target as HTMLInputElement
    const file = input.files?.[0]
    input.value = ''
    if (!file) return
    importing = true
    try {
      if (scenarioMode === 'settings') await importSettingsFile(file)
      else await importScenarioFile(file, scenarioMode === 'replace')
    } finally {
      importing = false
    }
  }

  async function doExport(f: () => Promise<void>) {
    menu = null
    exporting = true
    try {
      await f()
    } finally {
      exporting = false
    }
  }

  function onWindowClick(e: MouseEvent) {
    if (menu && !(e.target as HTMLElement)?.closest?.('.menu')) menu = null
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
    if ((e.key === '[' || e.key === ']') && app.project) return stepZ(e.key === ']' ? 1 : -1)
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

<svelte:window onkeydown={onKey} onclick={onWindowClick} />

<nav class="toolbar">
  <span class="brand">Bullet Proof</span>
  <button onclick={() => (app.dialog = 'new-site')}>New site…</button>
  <button onclick={() => (app.dialog = 'open-project')}>Open…</button>
  <div class="menu">
    <button onclick={() => open('import')} disabled={!app.project || importing} class:active={menu === 'import'}>{importing ? 'Importing…' : 'Import ▾'}</button>
    {#if menu === 'import'}
      <div class="drop" role="menu">
        <button role="menuitem" onclick={() => { menu = null; fileInput.click() }}>
          <b>Map layers…</b><small>GeoJSON, GeoPackage, zipped Shapefile, KML, GPX, CSV: shown as layers</small></button>
        <hr />
        <button role="menuitem" onclick={() => pickScenario('add')}>
          <b>Scenario: add to this site…</b><small>RF nodes, areas, assets and launch sites are added; its simulation settings replace the Simulate panel's</small></button>
        <button role="menuitem" class:danger={armReplace} onclick={() => pickScenario('replace')}>
          {#if armReplace}<b>Click again to replace</b><small>This site's RF nodes, areas, assets and launch sites will be deleted first</small>
          {:else}<b>Scenario: replace this site's…</b><small>Delete this site's RF nodes, areas, assets and launch sites, then import</small>{/if}</button>
        <button role="menuitem" onclick={() => pickScenario('settings')}>
          <b>Simulation settings only…</b><small>From a scenario document or a settings JSON; nothing is added to the map</small></button>
      </div>
    {/if}
  </div>
  <input bind:this={fileInput} type="file" multiple hidden onchange={onFiles}
    accept=".geojson,.json,.gpkg,.zip,.kml,.kmz,.gpx,.shp,.csv" />
  <input bind:this={scenarioInput} type="file" hidden onchange={onScenario} accept=".geojson,.json" />
  <div class="menu">
    <button onclick={() => open('export')} disabled={!app.project || exporting} class:active={menu === 'export'}>{exporting ? 'Exporting…' : 'Export ▾'}</button>
    {#if menu === 'export'}
      <div class="drop" role="menu">
        <button role="menuitem" disabled={!assets.nodes.length} onclick={() => doExport(() => exportProject(true))}>
          <b>RF node placement</b><small>{assets.nodes.length ? `${assets.nodes.length} node${assets.nodes.length === 1 ? '' : 's'}: position, heights and radio configuration (GeoJSON)` : 'No RF nodes on this site yet'}</small></button>
        <button role="menuitem" disabled={!layoutRun} onclick={() => layoutRun && doExport(() => exportRunLayout(layoutRun.id))}>
          <b>Optimised layout</b><small>{layoutRun ? 'The layout on the map, with your moves (GeoJSON)' : 'Select a finished optimiser run first'}</small></button>
        <button role="menuitem" onclick={() => doExport(() => exportProject(false))}>
          <b>Full scenario</b><small>Nodes, areas, assets, launch sites and simulation settings; runs headless with <code>bp simulate</code></small></button>
        <hr />
        <button role="menuitem" onclick={() => doExport(exportSimSettings)}>
          <b>Simulation settings</b><small>The Simulate panel as JSON: for <code>bp export --settings</code> and batch params</small></button>
      </div>
    {/if}
  </div>
  <button onclick={() => app.project && zoomToProject(app.project)} disabled={!app.project} title="Zoom to site (Z)">Zoom to site</button>
  <span class="sep"></span>
  <div class="seg" role="group" aria-label="Tools">
    {#each TOOLS as t (t.id)}
      <button class:active={app.tool === t.id} disabled={!app.project} title={t.title} onclick={() => (app.tool = t.id)}>{t.label}</button>
    {/each}
  </div>
  <button class:active={app.drawingSection} disabled={!app.project} onclick={drawSection}
    title="Vertical cross-section: draw a line (click A, click B, double-click or Enter); shows the active band's coverage at every height along it">⟂ Cross-section</button>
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
  .menu { position: relative; }
  .menu > button.active { background: var(--accent); border-color: var(--accent); color: #fff; }
  .drop { position: absolute; top: calc(100% + 4px); left: 0; z-index: 50; min-width: 330px; display: flex; flex-direction: column;
    background: var(--panel); border: 1px solid var(--border); border-radius: 6px; padding: 4px; box-shadow: 0 6px 20px rgba(0, 0, 0, 0.35); }
  .drop button { display: flex; flex-direction: column; align-items: flex-start; gap: 2px; text-align: left; border: 0; background: none; padding: 6px 8px; border-radius: 4px; }
  .drop button:hover:not(:disabled) { background: var(--accent); color: #fff; }
  .drop button:hover:not(:disabled) small { color: #fff; }
  .drop button:disabled { opacity: 0.5; }
  .drop button.danger b { color: #ff6b6b; }
  .drop small { color: var(--muted); font-size: 11px; white-space: normal; }
  .drop hr { border: 0; border-top: 1px solid var(--border); margin: 4px 2px; width: auto; align-self: stretch; }
  .seg { display: flex; }
  .seg button { border-radius: 0; }
  .seg button:first-child { border-radius: 4px 0 0 4px; }
  .seg button:last-child { border-radius: 0 4px 4px 0; border-left: 0; }
  .seg button.active { background: var(--accent); border-color: var(--accent); color: #fff; }
</style>
