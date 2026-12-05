<script lang="ts">
  import Toolbar from './lib/Toolbar.svelte'
  import StatusBar from './lib/StatusBar.svelte'
  import Toast from './lib/Toast.svelte'
  import MapView from './lib/map/MapView.svelte'
  import LayersPanel from './lib/panels/LayersPanel.svelte'
  import PropertiesPanel from './lib/panels/PropertiesPanel.svelte'
  import AssetsPanel from './lib/panels/AssetsPanel.svelte'
  import RfAnalysisPanel from './lib/panels/RfAnalysisPanel.svelte'
  import MissionOverlay from './lib/panels/MissionOverlay.svelte'
  import ReplayBar from './lib/panels/ReplayBar.svelte'
  import CrossSection from './lib/panels/CrossSection.svelte'
  import { assets, refreshEngine } from './lib/stores/assets.svelte'
  import { onRfProgress } from './lib/ipc'
  import NewSite from './lib/dialogs/NewSite.svelte'
  import OpenProject from './lib/dialogs/OpenProject.svelte'
  import { onMount } from 'svelte'
  import { app } from './lib/stores/app.svelte'
  import { layerById } from './lib/stores/layers.svelte'
  import { backendStatus, listProjects } from './lib/ipc'
  import { lastProject } from './lib/session'
  import { listenProgress, scheduleTreeSave, setProject, treeJson } from './lib/project.svelte'

  onMount(() => {
    const unlisten = listenProgress()
    const unRf = onRfProgress((p) => { assets.progress = p.message })
    void refreshEngine()
    const poll = setInterval(refreshEngine, 15000)
    return () => {
      clearInterval(poll)
      void unlisten.then((f) => f())
      void unRf.then((f) => f())
    }
  })



  // Start-up: backend status, then reopen the last project (or the most recent one).
  backendStatus()
    .then(async (s) => {
      app.status = s
      if (!s.db_ok) return
      const list = await listProjects()
      await setProject(list.find((p) => p.id === lastProject()) ?? list[0] ?? null)
    })
    .catch((e) => (app.statusError = String(e)))

  // Persist the layer tree whenever it changes.
  $effect(() => {
    scheduleTreeSave(treeJson())
  })

  $effect(() => {
    const site = layerById('site')
    if (!site) return
    site.status = app.project ? 'ready' : 'empty'
    site.note = app.project ? undefined : 'no site open'
  })
</script>

<div class="shell">
  <Toolbar />
  <aside class="left"><LayersPanel /></aside>
  <main class="canvas"><MapView /><MissionOverlay /><CrossSection /><ReplayBar /><Toast /></main>
  <aside class="right">
    <div class="props"><PropertiesPanel /></div>
    <div class="assets"><AssetsPanel /></div>
    <div class="rfa"><RfAnalysisPanel /></div>
  </aside>
  <StatusBar />
</div>

{#if app.dialog === 'new-site'}<NewSite />{/if}
{#if app.dialog === 'open-project'}<OpenProject />{/if}

<style>
  .shell {
    height: 100vh;
    display: grid;
    grid-template-columns: 250px 1fr 360px;
    grid-template-rows: auto 1fr auto;
    grid-template-areas: 'tb tb tb' 'left map right' 'sb sb sb';
  }
  .shell > :global(.toolbar) { grid-area: tb; }
  .shell > :global(.status) { grid-area: sb; }
  .left { grid-area: left; border-right: 1px solid var(--border); background: var(--panel); overflow: auto; }
  .right { grid-area: right; border-left: 1px solid var(--border); background: var(--panel); display: flex; flex-direction: column; min-height: 0; }
  .right .props { flex: 0 1 24%; overflow: auto; min-height: 80px; border-bottom: 2px solid var(--border); }
  .right .assets { flex: 1 1 33%; min-height: 0; display: flex; flex-direction: column; border-bottom: 2px solid var(--border); }
  .right .rfa { flex: 1 1 43%; min-height: 0; display: flex; flex-direction: column; }
  .canvas { grid-area: map; position: relative; min-width: 0; }
</style>
