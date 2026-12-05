<script lang="ts">
  import { app } from '../stores/app.svelte'
  import { assets, bandsOf, refreshEngine, removeNode, saveNode, selectBand } from '../stores/assets.svelte'
  import { buildingHeightAt } from '../ipc'
  import type { NodeSpec, Radio, RfNode, Role } from '../types'

  let open = $state({ nodes: true })
  /** Working copy of the open node, edited in place and saved explicitly. */
  /** `storedMount` is the mount last read from the store: moving a node changes it there. */
  let draft = $state<{ id: string; name: string; spec: NodeSpec; storedMount: number } | null>(null)

  $effect(() => {
    const id = assets.openNode
    const n = assets.nodes.find((x) => x.id === id)
    if (!n) return void (draft = null)
    const mount = n.spec.mount_m ?? 0
    if (draft?.id !== n.id) {
      const spec = structuredClone($state.snapshot(n.spec))
      spec.mount_m ??= 0
      draft = { id: n.id, name: n.name, spec, storedMount: mount }
      assets.editProblems = []
      assets.openRadio = null
    } else if (draft.storedMount !== mount) {
      // The node was moved onto or off a building: follow it.
      draft.spec.mount_m = mount
      draft.storedMount = mount
    }
  })

  /** Set the mount to the OSM building under the node (0 off buildings). */
  async function mountFromBuilding(n: RfNode) {
    if (!draft || !app.project) return
    const h = await buildingHeightAt(app.project.id, n.position.lon, n.position.lat).catch(() => null)
    if (draft?.id === n.id) draft.spec.mount_m = h ?? 0
  }

  const ROLES: [Role, string][] = [
    ['provide_c2', 'Provide C2'], ['provide_data', 'Provide data/video'], ['provide_relay', 'Provide relay/backhaul'],
    ['deny_command', 'Deny command'], ['deny_video', 'Deny video'], ['deny_navigation', 'Deny navigation'],
    ['deny_mesh', 'Deny mesh'], ['unassigned', 'Unassigned'],
  ]

  function startPlacing(e: Event) {
    const id = (e.target as HTMLSelectElement).value
    ;(e.target as HTMLSelectElement).value = ''
    if (!id) return
    assets.placing = id
    app.tool = 'node'
  }

  function toggleNode(n: RfNode) {
    assets.openNode = assets.openNode === n.id ? null : n.id
  }

  function setFunction(r: Radio, f: 'comms' | 'jam') {
    r.function = f
    if (f === 'jam') {
      r.strategy ??= { type: 'spot' }
      r.required_sinr_db = null
    } else {
      r.strategy = null
      r.required_sinr_db ??= 10
    }
  }

  function setPattern(r: Radio, t: string) {
    r.pattern = t === 'omni' ? { type: 'omni' } : { type: 'sector', beamwidth_deg: 65 }
  }

  function setStrategy(r: Radio, t: string) {
    r.strategy = t === 'sweep' ? { type: 'sweep', span_mhz: Math.max(r.bandwidth_mhz * 5, 50) } : ({ type: t } as Radio['strategy'])
  }

  async function save() {
    if (!draft) return
    await saveNode(draft.id, { name: draft.name, spec: $state.snapshot(draft.spec) })
  }

  function revert() {
    const n = assets.nodes.find((x) => x.id === draft?.id)
    if (n && draft) draft.spec = structuredClone($state.snapshot(n.spec))
    assets.editProblems = []
  }

  /** Analyse the band this radio is in (RF analysis panel). */
  function showRadio(r: Radio) {
    const b = bandsOf(assets.nodes).find((x) => r.freq_mhz >= x.lo && r.freq_mhz <= x.hi)
    if (b) selectBand(b.key)
  }

  const enabledCount = (n: RfNode) => n.spec.radios.filter((r) => r.enabled).length
</script>

<section class="panel assets">
  <header>Assets</header>
  <div class="body">
    <div class="engine" class:off={!assets.engine}>
      {#if assets.engine}
        Sionna RT {assets.engine.sionna_rt} · {assets.engine.backend.toUpperCase()}
      {:else}
        RF engine offline. Run <code>just engines-up</code>
      {/if}
      <button class="link" onclick={refreshEngine}>check</button>
    </div>

    <!-- RF nodes -->
    <button class="sect" onclick={() => (open.nodes = !open.nodes)}>{open.nodes ? '▾' : '▸'} RF nodes <small>{assets.nodes.length}</small></button>
    {#if open.nodes}
      <div class="add">
        <select onchange={startPlacing} disabled={!app.project} title="Choose a node type, then click on the map inside the site">
          <option value="">+ Add node…</option>
          {#each assets.archetypes as a (a.id)}<option value={a.id} title={a.description}>{a.name}</option>{/each}
        </select>
      </div>
      {#if app.tool === 'node'}
        <p class="placing">
          Placing <b>{assets.archetypes.find((a) => a.id === assets.placing)?.name ?? ''}</b>: click inside the site, repeat for more,
          <b>Enter</b> or <b>Esc</b> to finish.
          {#if assets.preview}<br />Footprint here: {(assets.preview.above * 100).toFixed(1)} % of the site ≥ {assets.settings.threshold_dbm} dBm
            ({assets.preview.product === 'comms' ? 'comms' : 'jamming'}, Quick model).{/if}
        </p>
      {/if}
      {#if !assets.nodes.length}<p class="hint">No nodes yet. Each node carries four radios, each comms or jam.</p>{/if}
      <ul class="nodes">
        {#each assets.nodes as n (n.id)}
          <li class:open={assets.openNode === n.id}>
            <button class="nrow" onclick={() => toggleNode(n)}>
              <i class="dot {n.spec.radios.some((r) => r.enabled && r.function === 'jam') ? (n.spec.radios.some((r) => r.enabled && r.function === 'comms') ? 'mixed' : 'jam') : 'comms'}"></i>
              <span class="nname">{n.name}</span>
              <small>{enabledCount(n)}/{n.spec.radios.length} on · {n.draw_w?.toFixed(0) ?? '?'} / {n.spec.power_budget_w} W{#if n.spec.mount_m > 0} · {n.spec.mount_m.toFixed(0)} m roof{/if}</small>
              {#if n.problems.length}<b class="warn" title={n.problems.join('\n')}>!</b>{/if}
            </button>
            {#if assets.openNode === n.id && draft?.id === n.id}
              {@const d = draft.spec}
              <div class="editor">
                <div class="grid">
                  <label>Name <input bind:value={draft.name} /></label>
                  <label>Platform
                    <select bind:value={d.platform}><option value="mast">Mast</option><option value="vehicle">Vehicle</option><option value="airborne">Airborne</option></select>
                  </label>
                  <label title="Radio height above the platform's base (ground or roof)">Mast (m) <input type="number" step="0.5" bind:value={d.height_agl_m} /></label>
                  <label title="Highest mast the platform carries (JAM-014)">Max mast (m) <input type="number" step="0.5" bind:value={d.max_height_m} /></label>
                  <label title="Structure the node stands on, such as a roof; 0 on the ground. Set from the OSM building when a mast is placed or moved (9 m if OSM has no height)">Mount / roof (m)
                    <input type="number" step="0.5" min="0" bind:value={d.mount_m} /></label>
                  <div class="agl">
                    <small>Antenna <b>{((d.mount_m ?? 0) + d.height_agl_m).toFixed(1)} m</b> above ground</small>
                    <button class="link" onclick={() => mountFromBuilding(n)} title="Use the height of the OSM building under the node">from building</button>
                  </div>
                  <label>Power budget (W) <input type="number" step="10" bind:value={d.power_budget_w} /></label>
                  <label>Overhead (W) <input type="number" step="5" bind:value={d.overhead_w} /></label>
                </div>
                <div class="radios">
                  {#each d.radios as r, i (i)}
                    <div class="radio" class:off={!r.enabled} class:sel={assets.openRadio === i}>
                      <div class="rrow">
                        <input type="checkbox" bind:checked={r.enabled} title="Radio on/off" />
                        <button class="rname" onclick={() => (assets.openRadio = assets.openRadio === i ? null : i)}>
                          <b class={r.function}>{r.function === 'jam' ? 'JAM' : 'COM'}</b> {r.name}
                        </button>
                        <small>{r.freq_mhz} MHz · {r.power_w} W</small>
                      </div>
                      {#if assets.openRadio === i}
                        <div class="grid">
                          <label>Name <input bind:value={r.name} /></label>
                          <label>Function
                            <select value={r.function} onchange={(e) => setFunction(r, (e.target as HTMLSelectElement).value as 'comms' | 'jam')}>
                              <option value="comms">Comms</option><option value="jam">Jam</option>
                            </select>
                          </label>
                          <label>Frequency (MHz) <input type="number" step="any" bind:value={r.freq_mhz} /></label>
                          <label>Bandwidth (MHz) <input type="number" step="any" bind:value={r.bandwidth_mhz} /></label>
                          <label>Power (W) <input type="number" step="any" bind:value={r.power_w} /></label>
                          <label>Max power (W) <input type="number" step="any" bind:value={r.power_max_w} /></label>
                          <label>Gain (dBi) <input type="number" step="0.5" bind:value={r.gain_dbi} /></label>
                          <label>Efficiency (0–1) <input type="number" step="0.05" bind:value={r.efficiency} /></label>
                          <label>Pattern
                            <select value={r.pattern.type} onchange={(e) => setPattern(r, (e.target as HTMLSelectElement).value)}>
                              <option value="omni">Omni</option><option value="sector">Sector</option>
                            </select>
                          </label>
                          {#if r.pattern.type === 'sector'}
                            <label>Beamwidth (°) <input type="number" step="5" bind:value={r.pattern.beamwidth_deg} /></label>
                            <label>Azimuth (° from N) <input type="number" step="5" bind:value={r.azimuth_deg} /></label>
                          {/if}
                          <label>Role
                            <select bind:value={r.role}>{#each ROLES as [v, l] (v)}<option value={v}>{l}</option>{/each}</select>
                          </label>
                          {#if r.function === 'jam' && r.strategy}
                            <label>Strategy
                              <select value={r.strategy.type} onchange={(e) => setStrategy(r, (e.target as HTMLSelectElement).value)}>
                                <option value="spot">Spot</option><option value="barrage">Barrage</option><option value="sweep">Sweep</option>
                              </select>
                            </label>
                            {#if r.strategy.type === 'sweep'}
                              <label>Sweep span (MHz) <input type="number" step="any" bind:value={r.strategy.span_mhz} /></label>
                            {/if}
                          {:else if r.function === 'comms'}
                            <label>Required SINR (dB) <input type="number" step="0.5" bind:value={r.required_sinr_db} /></label>
                          {/if}
                        </div>
                        <button class="link" onclick={() => showRadio(r)}>Analyse this radio's band</button>
                      {/if}
                    </div>
                  {/each}
                </div>
                {#if assets.editProblems.length}
                  <ul class="problems">{#each assets.editProblems as p (p)}<li>{p}</li>{/each}</ul>
                {:else if n.problems.length}
                  <ul class="problems">{#each n.problems as p (p)}<li>{p}</li>{/each}</ul>
                {/if}
                <div class="actions">
                  <button class="primary" onclick={save}>Save</button>
                  <button onclick={revert}>Revert</button>
                  <span class="spacer"></span>
                  <button class="danger" onclick={() => removeNode(n.id)}>Delete node</button>
                </div>
                <p class="hint">Drag the node on the map (2D, Select) to move it. Invalid values are rejected with the limit that failed.</p>
              </div>
            {/if}
          </li>
        {/each}
      </ul>
    {/if}

  </div>
</section>

<style>
  .assets { display: flex; flex-direction: column; min-height: 0; }
  .body { padding: 6px 10px 10px; overflow: auto; flex: 1; }
  .engine { font-size: 12px; color: #6cc070; margin-bottom: 6px; }
  .engine.off { color: #f0b429; }
  code { font-size: 11px; background: #1e1f22; padding: 0 3px; border-radius: 3px; }
  .sect { display: block; width: 100%; text-align: left; background: #26282c; border: 0; border-radius: 0; color: var(--text);
    font-weight: 600; padding: 5px 6px; margin: 6px 0 4px; cursor: pointer; }
  .sect small { color: var(--muted); font-weight: normal; }
  .add { display: flex; align-items: center; gap: 8px; margin-bottom: 6px; }
  select, input:not([type='checkbox']) { background: #1e1f22; color: var(--text); border: 1px solid var(--border); border-radius: 4px; padding: 3px 5px; font: inherit; min-width: 0; }
  ul { list-style: none; margin: 0; padding: 0; }
  .nodes > li { border: 1px solid var(--border); border-radius: 4px; margin-bottom: 4px; }
  .nodes > li.open { border-color: #4c9aff66; }
  .nrow { display: flex; align-items: center; gap: 6px; width: 100%; background: none; border: 0; color: inherit; padding: 5px 6px; cursor: pointer; text-align: left; }
  .nname { font-weight: 600; }
  .nrow small { color: var(--muted); margin-left: auto; }
  .dot { width: 10px; height: 10px; border-radius: 50%; display: inline-block; }
  .dot.comms { background: #2e86de; } .dot.jam { background: #e74c3c; } .dot.mixed { background: #8e44ad; }
  .warn { color: #ff6b6b; }
  .editor { padding: 0 6px 6px; }
  .grid { display: grid; grid-template-columns: 1fr 1fr; gap: 4px 8px; margin: 4px 0; }
  .agl { display: flex; flex-direction: column; justify-content: flex-end; align-items: flex-start; font-size: 12px; }
  .grid label { display: flex; flex-direction: column; gap: 2px; color: var(--muted); font-size: 11px; }
  .radios { display: flex; flex-direction: column; gap: 3px; margin: 6px 0; }
  .radio { border: 1px solid #303237; border-radius: 3px; padding: 2px 4px; }
  .radio.sel { border-color: #4c9aff66; }
  .radio.off .rname, .radio.off small { opacity: 0.5; }
  .rrow { display: flex; align-items: center; gap: 6px; }
  .rname { flex: 1; text-align: left; background: none; border: 0; color: inherit; padding: 2px 0; cursor: pointer; font: inherit; }
  .rname b { font-size: 10px; padding: 0 3px; border-radius: 2px; margin-right: 3px; }
  .rname b.comms { background: #1f4f80; } .rname b.jam { background: #7d2620; }
  .rrow small { color: var(--muted); font-size: 11px; }
  .problems { color: #ff8a8a; font-size: 12px; margin: 4px 0; padding-left: 14px; list-style: disc; }
  .actions { display: flex; align-items: center; gap: 6px; margin: 6px 0; }
  .spacer { flex: 1; }
  .danger { border-color: #7a3030; color: #ff8a8a; }
  .link { background: none; border: 0; color: var(--accent); cursor: pointer; padding: 0 4px; font-size: 12px; }
  .hint { color: var(--muted); font-size: 11px; margin: 2px 0; }
  .placing { font-size: 12px; background: #1d2b3a; border: 1px solid #2c4a6b; border-radius: 4px; padding: 5px 7px; margin: 0 0 6px; }
</style>
