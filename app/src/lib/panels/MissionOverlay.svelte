<script lang="ts">
  // Bottom-left map overlay: areas of interest (add, keep-out buffer, reshape) and the placement
  // optimiser's and the drone-wave simulation's setup, run and results.
  import { app } from '../stores/app.svelte'
  import { features, hasEditedZone, patchUserLayer, regenerateZone, removeUserLayer, setRole, zoneOf } from '../stores/features.svelte'
  import { computeVisibleBands } from '../stores/assets.svelte'
  import { cancelEdit, saveEdit, startEdit } from '../map/controller'
  import type { UserFeature, UserLayer } from '../types'
  import OptimisePanel from './OptimisePanel.svelte'
  import SimulatePanel from './SimulatePanel.svelte'

  const addAoiHint = 'Click + Add AoI, then click on the map to add vertices; double-click or Enter to finish.'

  let collapsed = $state(false)
  let error = $state<string | null>(null)
  /** A buffer change waiting for confirmation, because it would replace a hand-edited zone. */
  let pending = $state.raw<{ layerId: string; buffer: number; input: HTMLInputElement } | null>(null)

  const aois = $derived(features.layers.filter((l) => l.kind === 'aoi').sort((a, b) => a.sort - b.sort))

  /** The layer's area feature, when it has exactly one (every AoI drawn here does). */
  function areaOf(l: UserLayer): UserFeature | undefined {
    const fs = features.list.filter((f) => f.layer_id === l.id && f.kind === 'area')
    return fs.length === 1 ? fs[0] : undefined
  }

  // Leaving the area tool abandons a pending "Add AoI".
  $effect(() => {
    if (app.tool !== 'area') app.drawingAoi = false
  })

  function addAoi() {
    error = null
    cancelEdit()
    app.tool = 'area'
    app.drawingAoi = true
  }

  async function applyBuffer(l: UserLayer, input: HTMLInputElement, force = false) {
    error = null
    pending = null
    const value = Number(input.value)
    if (input.value.trim() === '' || !Number.isFinite(value) || value < 0 || value > 10000) {
      input.value = String(l.buffer_m)
      return void (error = 'Buffer must be 0 to 10 000 m.')
    }
    if (value === l.buffer_m) return
    if (!force && hasEditedZone(l.id)) return void (pending = { layerId: l.id, buffer: value, input })
    if (app.editing) cancelEdit()
    try {
      await setRole(l.id, 'aoi', value, force)
    } catch (e) {
      input.value = String(l.buffer_m)
      error = String(e)
    }
  }

  function keepEdits(l: UserLayer) {
    if (pending) pending.input.value = String(l.buffer_m)
    pending = null
  }

  function select(l: UserLayer) {
    const f = areaOf(l)
    app.selection = f ? { kind: 'drawn', id: f.id } : { kind: 'layer', layerId: `user:${l.id}` }
  }

  function edit(kind: 'area' | 'keepout', f: UserFeature) {
    error = null
    if (kind === 'area' && f.geometry.type === 'Polygon') startEdit({ kind, featureId: f.id, label: `${f.name} area` }, f.geometry)
    const g = kind === 'keepout' ? zoneOf(f.id) : undefined
    if (g) startEdit({ kind, featureId: f.id, label: `${f.name} keep-out` }, g)
  }

  async function regenerate(f: UserFeature) {
    error = null
    if (app.editing?.featureId === f.id) cancelEdit()
    try {
      await regenerateZone(f.id)
    } catch (e) {
      error = String(e)
    }
  }

  async function remove(l: UserLayer) {
    error = null
    if (app.editing && features.list.some((f) => f.id === app.editing?.featureId && f.layer_id === l.id)) cancelEdit()
    try {
      await removeUserLayer(l.id)
      computeVisibleBands() // AoI statistics in RF analysis follow
    } catch (e) {
      error = String(e)
    }
  }
</script>

{#if app.project}
  <div class="overlay">
    <header>
      <button class="toggle" onclick={() => (collapsed = !collapsed)} title={collapsed ? 'Expand' : 'Collapse'}>
        {collapsed ? '▸' : '▾'} Areas of interest{aois.length ? ` (${aois.length})` : ''}
      </button>
      <button class="primary" onclick={addAoi} disabled={app.drawingAoi} title="Draw a new area of interest on the map">
        {app.drawingAoi ? 'Drawing…' : '+ Add AoI'}
      </button>
    </header>

    {#if app.drawingAoi}<p class="hint">Click on the map to add vertices; double-click or Enter to finish · Esc to cancel.</p>{/if}

    {#if app.editing}
      <div class="editing">
        <span>Editing <b>{app.editing.label}</b></span>
        <button class="primary" onclick={saveEdit}>Save</button>
        <button onclick={cancelEdit}>Cancel</button>
      </div>
    {/if}

    {#if !collapsed}
      {#if aois.length === 0 && !app.drawingAoi}
        <p class="hint">No areas of interest yet. {addAoiHint}</p>
      {/if}
      <ul>
        {#each aois as l (l.id)}
          {@const f = areaOf(l)}
          <li class:selected={app.selection.kind === 'drawn' && app.selection.id === f?.id}>
            <div class="row">
              <input type="checkbox" checked={l.visible} title="Show or hide on the map"
                onchange={() => patchUserLayer(l.id, { visible: !l.visible })} />
              <button class="name" onclick={() => select(l)} title="Select (details in Properties)">{l.name}</button>
              <label class="buf" title="Keep-out buffer around the area [m]: RF nodes cannot be placed inside the zone">
                keep-out
                <input type="number" min="0" max="10000" step="10" value={l.buffer_m}
                  onchange={(e) => applyBuffer(l, e.currentTarget)} /> m
              </label>
              <button class="icon danger" title="Delete this area of interest" onclick={() => remove(l)}>✕</button>
            </div>
            {#if pending?.layerId === l.id}
              <div class="confirm">
                The keep-out zone was edited by hand. Replace it with a {pending.buffer} m buffer?
                <span>
                  <button onclick={() => pending && applyBuffer(l, pending.input, true)}>Replace</button>
                  <button onclick={() => keepEdits(l)}>Keep edits</button>
                </span>
              </div>
            {/if}
            {#if f}
              <div class="actions">
                <button disabled={app.view3d || f.geometry.type !== 'Polygon'} onclick={() => edit('area', f)}
                  title={app.view3d ? 'Switch to 2D to edit' : 'Move, add or remove the vertices of the area'}>Edit area</button>
                {#if zoneOf(f.id)}
                  <button disabled={app.view3d} onclick={() => edit('keepout', f)}
                    title={app.view3d ? 'Switch to 2D to edit' : 'Move, add or remove the vertices of the keep-out zone'}>Edit keep-out</button>
                {/if}
                {#if f.keepout_edited}
                  <span class="tag" title="Edited by hand: no longer follows the buffer or the area's shape">edited</span>
                  <button onclick={() => regenerate(f)} title="Discard the edits and regenerate the zone from the buffer">Regenerate</button>
                {/if}
              </div>
            {:else}
              <p class="hint">{l.feature_count} features: double-click one on the map to reshape it.</p>
            {/if}
          </li>
        {/each}
      </ul>
      {#if error}<p class="err">{error}</p>{/if}
    {/if}

    <OptimisePanel />
    <SimulatePanel />
  </div>
{/if}

<style>
  .overlay {
    position: absolute; left: 10px; bottom: 10px; z-index: 2; width: 300px; max-height: calc(100% - 20px); overflow: auto;
    background: rgb(43 45 49 / 0.95); border: 1px solid var(--border); border-radius: 6px; padding: 6px 8px;
    box-shadow: 0 2px 10px rgb(0 0 0 / 0.4); font-size: 12px;
  }
  header { display: flex; align-items: center; justify-content: space-between; gap: 6px; }
  .toggle { background: none; border: none; padding: 2px 0; font-weight: 600; color: var(--text); }
  ul { list-style: none; margin: 6px 0 0; padding: 0; display: flex; flex-direction: column; gap: 4px; }
  li { border: 1px solid var(--border); border-radius: 4px; padding: 4px 6px; }
  li.selected { border-color: #ffd400; }
  .row { display: flex; align-items: center; gap: 6px; }
  .name { flex: 1; min-width: 0; text-align: left; background: none; border: none; padding: 2px 0; color: #6ee7a0;
    overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .buf { display: flex; align-items: center; gap: 3px; color: var(--muted); }
  .buf input { width: 62px; padding: 2px 4px; }
  .icon { padding: 1px 6px; }
  .danger { border-color: #7a3030; color: #ff8a8a; }
  .actions { display: flex; flex-wrap: wrap; align-items: center; gap: 4px; margin-top: 4px; }
  .actions button { padding: 1px 8px; }
  .tag { color: #ffd400; border: 1px solid #6b5a00; border-radius: 3px; padding: 0 4px; }
  .editing { display: flex; align-items: center; gap: 6px; margin-top: 6px; padding: 4px 6px; border: 1px solid #6b5a00;
    border-radius: 4px; background: rgb(255 212 0 / 0.08); }
  .editing span { flex: 1; }
  .confirm { margin-top: 4px; color: #ffd400; display: flex; flex-direction: column; gap: 4px; }
  .confirm span { display: flex; gap: 4px; }
  .hint { color: var(--muted); margin: 6px 0 0; }
  .err { color: #ff6b6b; margin: 6px 0 0; }
</style>
