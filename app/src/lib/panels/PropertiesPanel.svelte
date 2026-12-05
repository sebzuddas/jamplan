<script lang="ts">
  import { app } from '../stores/app.svelte'
  import { groupOf, layerById } from '../stores/layers.svelte'
  import { features, fmtArea, fmtLength, hasEditedZone, patchUserLayer, removeFeature, removeUserLayer, renameFeature, setRole, type Role } from '../stores/features.svelte'
  import { computeVisibleBands } from '../stores/assets.svelte'
  import type { UserLayer } from '../types'
  import { reloads } from '../project.svelte'
  import { updateOsmFeature } from '../ipc'

  const drawn = $derived(app.selection.kind === 'drawn' ? features.list.find((f) => f.id === (app.selection as { id: string }).id) : undefined)
  const drawnLayer = $derived(drawn ? features.layers.find((l) => l.id === drawn.layer_id) : undefined)
  const KIND = { point: 'Point', line: 'Line', area: 'Area' } as const
  const fmtPos = ([lon, lat]: number[]) => `${lat.toFixed(6)}°, ${lon.toFixed(6)}°`

  const layer = $derived(app.selection.kind === 'layer' ? layerById(app.selection.layerId) : undefined)
  const statusText = { ready: 'Loaded', loading: 'Loading', failed: 'Failed', offline: 'Offline, not cached', empty: 'No data yet' } as const

  const osm = $derived(app.selection.kind === 'feature' ? app.selection.osm : undefined)
  const heightEditable = $derived(!!osm && (osm.layerId === 'buildings' || osm.layerId === 'vegetation'))
  let editError = $state<string | null>(null)
  let roleError = $state<string | null>(null)

  const roleOf = (l: UserLayer): Role => (l.kind === 'aoi' || l.kind === 'asset' || l.kind === 'launch' ? l.kind : 'plain')

  /** A role or buffer change waiting for confirmation, because it would replace a hand-edited keep-out zone. */
  let pendingRole = $state<{ layerId: string; role: Role; buffer: number } | null>(null)
  /** Bumped to redraw the role controls from the stored values (after a refused or abandoned change). */
  let roleRev = $state(0)

  async function applyRole(l: UserLayer, role: Role, buffer: number, force = false) {
    roleError = null
    pendingRole = null
    if (role === 'launch') buffer = 0 // a launch site has no keep-out zone
    if (!Number.isFinite(buffer) || buffer < 0 || buffer > 10000) {
      roleRev++
      return void (roleError = 'Buffer must be 0 to 10 000 m.')
    }
    if (role === roleOf(l) && buffer === l.buffer_m) return
    if (!force && hasEditedZone(l.id)) return void (pendingRole = { layerId: l.id, role, buffer })
    try {
      await setRole(l.id, role, buffer, force)
      computeVisibleBands() // AoI statistics follow the new role
    } catch (e) {
      roleRev++
      roleError = String(e)
    }
  }

  function keepEdits() {
    pendingRole = null
    roleRev++
  }

  async function saveOsm(patch: { heightM?: number; tags?: Record<string, string> }) {
    if (!osm || app.selection.kind !== 'feature') return
    editError = null
    try {
      await updateOsmFeature(osm.id, patch)
      if (patch.heightM != null) Object.assign(osm, { height_m: patch.heightM, height_estimated: false })
      if (patch.tags?.name != null) osm.name = patch.tags.name
      osm.edited = true
      reloads.osm++ // redraw tiles (3D heights) with the edit
    } catch (e) {
      editError = String(e)
    }
  }

  function onHeight(e: Event) {
    const v = Number((e.target as HTMLInputElement).value)
    if (!Number.isFinite(v) || v < 0 || v >= 1000) {
      editError = 'Height must be between 0 and 1000 m.'
      return
    }
    void saveOsm({ heightM: v })
  }
</script>

{#snippet roleEditor(l: UserLayer)}
  {#key roleRev}
  <div class="role">
    <label class="field">Role
      <select value={roleOf(l)} onchange={(e) => applyRole(l, (e.target as HTMLSelectElement).value as Role, l.buffer_m)}>
        <option value="plain">Plain layer</option>
        <option value="aoi">Area of interest (needs signal)</option>
        <option value="asset">Important asset (to protect)</option>
        <option value="launch">Drone launch site (red drones start here)</option>
      </select>
    </label>
    {#if roleOf(l) === 'launch'}
      <p class="hint">Simulation waves set to launch sites start here (a drawn area launches from its middle). It must be inside the site; for threats from outside, use a threat direction.</p>
    {:else if roleOf(l) !== 'plain'}
      <label class="field">Keep-out buffer (m)
        <input type="number" min="0" max="10000" step="1" value={l.buffer_m}
          onchange={(e) => applyRole(l, roleOf(l), Number((e.target as HTMLInputElement).value))} />
      </label>
      <p class="hint">{roleOf(l) === 'aoi' ? 'Coverage statistics are reported for this area in RF analysis.' : 'Marked for protection.'}
        {l.buffer_m > 0 ? ` RF nodes cannot be placed within ${l.buffer_m} m of it.` : ' Set a buffer to keep RF nodes away from it.'}</p>
    {/if}
    {#if pendingRole?.layerId === l.id}
      {@const pr = pendingRole}
      <p class="err">The keep-out zone was edited by hand. This change replaces it with a generated one.</p>
      <button onclick={() => applyRole(l, pr.role, pr.buffer, true)}>Replace zone</button>
      <button onclick={keepEdits}>Keep edits</button>
    {/if}
    {#if roleError}<p class="err">{roleError}</p>{/if}
  </div>
  {/key}
{/snippet}

<section class="panel">
  <header>Properties</header>
  <div class="body">
    {#if drawn}
      <h3>{KIND[drawn.kind]}{drawnLayer && drawnLayer.kind !== 'drawn' ? ` in ${drawnLayer.name}` : ''}</h3>
      <label class="field">Name
        <input value={drawn.name} onchange={(e) => renameFeature(drawn.id, (e.target as HTMLInputElement).value)} />
      </label>
      <table>
        <tbody>
          {#if drawn.geometry.type === 'Point'}
            <tr><th>Position</th><td>{fmtPos(drawn.geometry.coordinates)}</td></tr>
          {:else if drawn.kind === 'line'}
            <tr><th>Length</th><td>{fmtLength(drawn.length_m ?? 0)}</td></tr>
          {:else if drawn.kind === 'area'}
            <tr><th>Area</th><td>{fmtArea(drawn.area_m2 ?? 0)}</td></tr>
            <tr><th>Perimeter</th><td>{fmtLength(drawn.length_m ?? 0)}</td></tr>
          {/if}
          {#each Object.entries(drawn.properties ?? {}).slice(0, 40) as [k, v] (k)}
            <tr><th>{k}</th><td>{typeof v === 'object' ? JSON.stringify(v) : String(v)}</td></tr>
          {/each}
        </tbody>
      </table>
      <p class="hint">Lengths and areas are measured on the WGS84 ellipsoid.</p>
      {#if drawnLayer}{@render roleEditor(drawnLayer)}{/if}
      <button class="danger" onclick={() => removeFeature(drawn.id)}>Delete {KIND[drawn.kind].toLowerCase()}</button>
    {:else if app.selection.kind === 'feature'}
      <h3>{layerById(app.selection.layerId)?.name ?? app.selection.layerId}{osm?.edited ? ' (edited)' : ''}</h3>
      {#if osm}
        <label class="field">Name
          <input value={osm.name} placeholder="unnamed" onchange={(e) => saveOsm({ tags: { name: (e.target as HTMLInputElement).value } })} />
        </label>
        {#if heightEditable}
          <label class="field">Height (m) {osm.height_estimated ? '· estimated' : osm.edited ? '· set by you' : '· tagged in OSM'}
            <input type="number" min="0" max="999" step="0.5" value={osm.height_m ?? ''} onchange={onHeight} />
          </label>
        {/if}
        {#if editError}<p class="err">{editError}</p>{/if}
        <p class="hint">Edits are kept when OSM data is fetched again, and feed the RF model.</p>
      {/if}
      <table>
        <tbody>
          {#each Object.entries(app.selection.properties) as [k, v] (k)}
            <tr><th>{k}</th><td>{String(v)}</td></tr>
          {/each}
        </tbody>
      </table>
    {:else if layer?.user}
      {@const u = layer.user}
      <h3>{({ drawn: 'Drawn layer', imported: 'Imported layer', aoi: 'Area of interest', asset: 'Important asset', launch: 'Drone launch site' })[u.kind]}</h3>
      <label class="field">Name
        <input value={u.name} onchange={(e) => patchUserLayer(u.id, { name: (e.target as HTMLInputElement).value })} />
      </label>
      <table>
        <tbody>
          <tr><th>Features</th><td>{u.feature_count}</td></tr>
          {#if u.source}<tr><th>Source file</th><td>{u.source}</td></tr>{/if}
          <tr><th>Opacity</th><td>{Math.round(layer.opacity * 100)} %</td></tr>
        </tbody>
      </table>
      {@render roleEditor(u)}
      <button class="danger" onclick={() => removeUserLayer(u.id)}>Delete layer</button>
    {:else if layer}
      <h3>{layer.name}</h3>
      <table>
        <tbody>
          <tr><th>Group</th><td>{groupOf(layer.id)?.name}</td></tr>
          <tr><th>Status</th><td>{statusText[layer.status]}</td></tr>
          {#if layer.note}<tr><th>Detail</th><td>{layer.note}</td></tr>{/if}
          {#if layer.id === 'imagery' && app.summary?.imagery}
            <tr><th>Scene</th><td>{app.summary.imagery.item_id}</td></tr>
            <tr><th>Acquired</th><td>{app.summary.imagery.acquired_at}</td></tr>
            <tr><th>Provider</th><td>{app.summary.imagery.provider}</td></tr>
          {/if}
          {#if layer.id === 'buildings' && app.summary}
            <tr><th>Height estimated</th><td>{app.summary.osm.buildings_height_estimated} of {app.summary.osm.buildings}</td></tr>
          {/if}
          <tr><th>Visible</th><td>{layer.visible ? 'yes' : 'no'}</td></tr>
          <tr><th>Opacity</th><td>{Math.round(layer.opacity * 100)} %</td></tr>
        </tbody>
      </table>
    {:else if app.project}
      <h3>{app.project.name}</h3>
      <table>
        <tbody>
          <tr><th>Centre</th><td>{app.project.center.lat.toFixed(5)}°, {app.project.center.lon.toFixed(5)}°</td></tr>
          <tr><th>Extent</th><td>{app.project.width_km.toFixed(2)} km × {app.project.height_km.toFixed(2)} km (W × H)</td></tr>
          <tr><th>Created</th><td>{app.project.created_at}</td></tr>
        </tbody>
      </table>
      <p class="hint">Click a feature or a layer to inspect it. In 2D, drag the site's handles to resize it (up to 25 km a side).</p>
    {:else}
      <p class="hint">No site open. Use <b>New site</b> to load an area.</p>
    {/if}
  </div>
</section>

<style>
  .body { padding: 8px 10px; overflow: auto; }
  h3 { margin: 0 0 8px; font-size: 13px; }
  table { width: 100%; border-collapse: collapse; }
  th, td { text-align: left; padding: 3px 4px; border-bottom: 1px solid var(--border); vertical-align: top; }
  th { color: var(--muted); font-weight: normal; width: 40%; word-break: break-word; }
  td { word-break: break-all; font-variant-numeric: tabular-nums; }
  .hint { color: var(--muted); }
  .err { color: #ff6b6b; margin: 0 0 6px; }
  .field { display: flex; flex-direction: column; gap: 3px; color: var(--muted); margin-bottom: 8px; }
  .role { margin: 8px 0; padding: 6px; border: 1px solid var(--border); border-radius: 4px; }
  .role select { background: #1e1f22; color: var(--text); border: 1px solid var(--border); border-radius: 4px; padding: 3px 5px; font: inherit; }
  .danger { margin-top: 4px; border-color: #7a3030; color: #ff8a8a; }
</style>
