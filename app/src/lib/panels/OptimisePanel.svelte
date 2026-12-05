<script lang="ts">
  // Placement optimiser setup, run and results (bottom-left overlay, below the AoI list).
  import { assets } from '../stores/assets.svelte'
  import { features } from '../stores/features.svelte'
  import { cancelOptimiser, opt, removeRun, resetEdits, runOptimiser, saveRunAsNodes, selectRun } from '../stores/opt.svelte'
  import { exportRunLayout } from '../stores/scenario.svelte'
  import type { OptIteration } from '../types'

  let collapsed = $state(false)
  let showPast = $state(false)

  const s = opt.settings
  const archetype = $derived(assets.archetypes.find((a) => a.id === s.archetype))
  const radios = $derived((archetype?.node.radios ?? []).map((r, i) => ({ r, i })).filter((x) => x.r.enabled))
  const hasAoi = $derived(features.layers.some((l) => l.kind === 'aoi' && l.feature_count > 0))
  const run = $derived(opt.runs.find((r) => r.id === opt.selected) ?? null)
  const series = $derived<OptIteration[]>(opt.running ? opt.live : opt.iterations)
  /** The selected run's layout as moved by hand, if it was. */
  const edited = $derived(opt.edited && opt.edited.run === opt.selected ? opt.edited : null)

  /** A new archetype: pick its first enabled comms radio (else its first enabled one). */
  function setArchetype(id: string) {
    s.archetype = id
    const rs = assets.archetypes.find((a) => a.id === id)?.node.radios ?? []
    const comms = rs.findIndex((r) => r.enabled && r.function === 'comms')
    s.radio = comms >= 0 ? comms : Math.max(0, rs.findIndex((r) => r.enabled))
  }

  const pct = (v: number) => `${(100 * v).toFixed(1)} %`
  const when = (t: number) => new Date(t * 1000).toLocaleString(undefined, { dateStyle: 'short', timeStyle: 'short' })

  /** Convergence plot: best fitness (solid) and its coverage (dashed). */
  const W = 280
  const H = 54
  function path(values: number[], lo: number, hi: number) {
    if (values.length < 2) return ''
    const dx = W / (values.length - 1)
    return values.map((v, i) => `${i ? 'L' : 'M'}${(i * dx).toFixed(1)},${(H - ((v - lo) / (hi - lo || 1)) * H).toFixed(1)}`).join(' ')
  }
  const plot = $derived.by(() => {
    const f = series.map((x) => x.best_fitness)
    const c = series.map((x) => x.coverage)
    const lo = Math.min(0, ...f, ...c)
    const hi = Math.max(1, ...f, ...c)
    return { fitness: path(f, lo, hi), coverage: path(c, lo, hi) }
  })
</script>

<section>
  <button class="toggle" onclick={() => (collapsed = !collapsed)} title={collapsed ? 'Expand' : 'Collapse'}>
    {collapsed ? '▸' : '▾'} Optimise placement
  </button>

  {#if !collapsed}
    <div class="grid">
      <label class="wide">Node
        <select value={s.archetype} disabled={opt.running} onchange={(e) => setArchetype(e.currentTarget.value)}>
          {#each assets.archetypes as a (a.id)}<option value={a.id}>{a.name}</option>{/each}
        </select>
      </label>
      <label class="wide" title="The link whose coverage is optimised">Radio
        <select bind:value={s.radio} disabled={opt.running}>
          {#each radios as { r, i } (i)}<option value={i}>{r.name} · {r.freq_mhz} MHz · {r.power_w} W · {r.function}</option>{/each}
        </select>
      </label>
      <label title="Maximum number of nodes K; the optimiser decides how many to switch on">Max nodes
        <input type="number" min="1" max="10" step="1" bind:value={s.k} disabled={opt.running} /></label>
      <label title="A reception point is covered at or above this received power">Threshold dBm
        <input type="number" min="-160" max="0" step="1" bind:value={s.threshold_dbm} disabled={opt.running} /></label>
      <label title="Weight a1 of coverage (OPT-015)">Weight coverage
        <input type="number" min="0" max="1" step="0.05" bind:value={s.a1} disabled={opt.running} /></label>
      <label title="Weight a2 of using fewer nodes: (K − M)/K">Weight fewer nodes
        <input type="number" min="0" max="1" step="0.05" bind:value={s.a2} disabled={opt.running} /></label>
      <label>Iterations
        <input type="number" min="1" max="5000" step="10" bind:value={s.pso.iterations} disabled={opt.running} /></label>
      <label>Swarm size
        <input type="number" min="2" max="500" step="5" bind:value={s.pso.swarm} disabled={opt.running} /></label>
      <label title="Reception points along the longer side of each area of interest">Points / side
        <input type="number" min="5" max="100" step="5" bind:value={s.points_per_side} disabled={opt.running} /></label>
      <label title="Same seed and settings give the same result">Seed
        <input type="number" min="0" step="1" bind:value={s.pso.seed} disabled={opt.running} /></label>
      <label title="Receiver height above ground">Receiver m
        <input type="number" min="0" max="500" step="0.5" bind:value={s.rx_height_m} disabled={opt.running} /></label>
      <label title="Weight a3 of power at the sites: substations, transformers, lines, poles and buildings (mains inferred) nearby score higher">Weight power
        <input type="number" min="0" max="1" step="0.05" bind:value={s.siting.power_weight} disabled={opt.running} /></label>
      <label title="Weight a4 against sites in woods, forest, tree rows or scrub">Penalty trees
        <input type="number" min="0" max="1" step="0.05" bind:value={s.siting.tree_penalty} disabled={opt.running} /></label>
      <label title="Power credit is full within 30 m of a power feature and falls to none at this distance">Power reach m
        <input type="number" min="50" max="5000" step="50" bind:value={s.siting.reach_m} disabled={opt.running} /></label>
      <label class="check" title="A node on a building stands on its roof: its antenna is higher by the building height">
        <input type="checkbox" bind:checked={s.siting.use_roofs} disabled={opt.running} /> Nodes on roofs</label>
    </div>

    <div class="buttons">
      {#if opt.running}
        <button class="danger" onclick={cancelOptimiser}>Cancel</button>
        <span class="muted">
          {#if opt.progress}
            {opt.progress.iter}/{opt.progress.iterations} · {pct(opt.progress.coverage)} · {opt.progress.nodes_on} node{opt.progress.nodes_on === 1 ? '' : 's'}
          {:else}starting…{/if}
        </span>
      {:else}
        <button class="primary" onclick={runOptimiser} disabled={!hasAoi || !assets.archetypes.length}
          title={hasAoi ? 'Find node positions that cover the areas of interest' : 'Add an area of interest first'}>Run</button>
        {#if !hasAoi}<span class="muted">Add an area of interest first.</span>{/if}
        {#if assets.settings.attenuation.flat_db || assets.settings.attenuation.db_per_km}
          <span class="muted" title="Set in RF analysis → Excess loss; recorded with the run">excess loss {assets.settings.attenuation.flat_db ? `${assets.settings.attenuation.flat_db} dB` : `${assets.settings.attenuation.db_per_km} dB/km`} applies</span>
        {/if}
      {/if}
    </div>
    {#if opt.running && opt.progress}
      <div class="bar"><div style:width={`${(100 * opt.progress.iter) / Math.max(1, opt.progress.iterations)}%`}></div></div>
    {/if}

    {#if series.length > 1}
      <svg width={W} height={H} viewBox={`0 0 ${W} ${H}`} role="img" aria-label="Convergence: best fitness and coverage per iteration">
        <path d={plot.coverage} class="cov" />
        <path d={plot.fitness} class="fit" />
      </svg>
      <p class="legend"><span class="fit-key">━ fitness</span> <span class="cov-key">┅ coverage</span> per iteration</p>
    {/if}

    {#if run && !opt.running}
      <div class="result">
        <div class="head">
          <b title={run.name}>{run.name}</b>
          <span class={`status ${run.status}`}>{run.status}</span>
        </div>
        {#if run.result}
          {@const r = run.result}
          <p>
            Coverage <b>{pct(r.score.coverage)}</b> (−10 dB {pct(r.score.coverage_minus10)}, +10 dB {pct(r.score.coverage_plus10)})
            with <b>{r.score.nodes_on}</b> of {run.settings.k} nodes · fitness {r.best_fitness.toFixed(3)} · {r.iterations} it. · {r.timing_s.toFixed(1)} s
          </p>
          {@const es = edited?.score ?? null}
          {@const score = es?.score ?? r.score}
          {@const layout = edited?.layout ?? r.best}
          {@const sites = es?.sites ?? (edited ? undefined : r.sites)}
          {#if edited}
            <p class="edited">
              <b>Moved by hand</b>{#if edited.scoring} · rescoring…{:else if es} · coverage <b>{pct(es.score.coverage)}</b>
                (−10 dB {pct(es.score.coverage_minus10)}, +10 dB {pct(es.score.coverage_plus10)}) · fitness {es.fitness.toFixed(3)}
                <span class:bad={es.fitness < r.best_fitness}>({es.fitness >= r.best_fitness ? '+' : ''}{(es.fitness - r.best_fitness).toFixed(3)})</span>{/if}
              <button class="small" onclick={resetEdits} title="Put the markers back where the optimiser left them">Reset</button>
            </p>
          {:else if r.score.nodes_on > 0}
            <p class="muted">Drag an amber marker (Select tool, 2D) to move it; the layout is rescored.</p>
          {/if}
          {#if score.in_keepout > 0}<p class="err">{score.in_keepout} node(s) inside a keep-out zone{edited ? '' : ': no feasible layout found'}.</p>{/if}
          <table>
            <thead><tr><th>Area</th><th>points</th><th>cov.</th><th>−10</th><th>+10</th></tr></thead>
            <tbody>
              {#each score.per_area as a, i (i)}
                <tr><td>{a.name}</td><td>{a.points}</td><td>{pct(a.coverage)}</td><td>{pct(a.coverage_minus10)}</td><td>{pct(a.coverage_plus10)}</td></tr>
              {/each}
            </tbody>
          </table>
          {#if sites}
            <table>
              <thead><tr><th>Node</th><th title="Roof height under the node">roof</th><th title="Power credit: 1 at a substation, less further from power">power</th><th title="Tree cover at the node">trees</th></tr></thead>
              <tbody>
                {#each layout as site, i (i)}
                  {#if site.on && sites[i]}
                    {@const info = sites[i]}
                    <tr><td>{i + 1}</td><td>{info.roof_m > 0 ? `${info.roof_m.toFixed(0)} m` : 'ground'}</td><td>{pct(info.power)}</td>
                      <td class:bad={info.trees > 0}>{info.trees > 0 ? pct(info.trees) : 'none'}</td></tr>
                  {/if}
                {/each}
              </tbody>
            </table>
          {/if}
          <div class="buttons">
            <button class="primary" disabled={score.nodes_on === 0 || score.in_keepout > 0 || !!edited?.scoring} onclick={() => saveRunAsNodes(run.id)}
              title="Create RF nodes at the amber markers; on a roof when the run put nodes on roofs">Save as nodes</button>
            <button disabled={score.nodes_on === 0 || !!edited?.scoring} onclick={() => exportRunLayout(run.id)}
              title="Save the amber layout (with your edits) as GeoJSON in Downloads: nodes of the run's archetype, Z = antenna height above the ellipsoid">Export</button>
            <button onclick={() => selectRun(null)} title="Hide this layout from the map">Hide</button>
            <button class="danger" onclick={() => removeRun(run.id)}>Delete</button>
          </div>
        {:else if run.error}
          <p class="err">{run.error}</p>
          <div class="buttons"><button class="danger" onclick={() => removeRun(run.id)}>Delete</button></div>
        {/if}
      </div>
    {/if}

    {#if opt.error}<p class="err">{opt.error}</p>{/if}

    {#if opt.runs.length}
      <button class="toggle small" onclick={() => (showPast = !showPast)}>{showPast ? '▾' : '▸'} Past runs ({opt.runs.length})</button>
      {#if showPast}
        <ul>
          {#each opt.runs as r (r.id)}
            <li>
              <button class="run" class:selected={r.id === opt.selected} disabled={opt.running} onclick={() => selectRun(r.id)} title={r.name}>
                <span>{when(r.started_at)}</span>
                <span>{r.result ? pct(r.result.score.coverage) : r.status} · K {r.settings.k} · seed {r.seed}</span>
              </button>
            </li>
          {/each}
        </ul>
      {/if}
    {/if}
  {/if}
</section>

<style>
  section { border-top: 1px solid var(--border); margin-top: 8px; padding-top: 6px; }
  .toggle { background: none; border: none; padding: 2px 0; font-weight: 600; color: var(--text); }
  .toggle.small { font-weight: 400; color: var(--muted); margin-top: 6px; }
  .grid { display: grid; grid-template-columns: 1fr 1fr; gap: 4px 8px; margin-top: 4px; }
  .grid label { display: flex; flex-direction: column; gap: 1px; color: var(--muted); }
  .grid .wide { grid-column: 1 / -1; }
  .grid label.check { flex-direction: row; align-items: center; gap: 4px; }
  .bad { color: #ff6b6b; }
  .grid input, .grid select { padding: 2px 4px; min-width: 0; }
  .buttons { display: flex; align-items: center; gap: 6px; margin-top: 6px; flex-wrap: wrap; }
  .buttons button { padding: 2px 10px; }
  .danger { border-color: #7a3030; color: #ff8a8a; }
  .muted { color: var(--muted); }
  .edited { border-left: 2px solid #ffaa00; padding-left: 6px; }
  .edited button { margin-left: 4px; }
  .bar { height: 4px; background: var(--border); border-radius: 2px; margin-top: 4px; overflow: hidden; }
  .bar div { height: 100%; background: #ffaa00; }
  svg { display: block; margin-top: 6px; background: rgb(0 0 0 / 0.2); border-radius: 3px; }
  path { fill: none; stroke-width: 1.5; }
  .fit { stroke: #6ee7a0; }
  .cov { stroke: #4c9aff; stroke-dasharray: 3 2; }
  .legend { margin: 2px 0 0; color: var(--muted); }
  .fit-key { color: #6ee7a0; }
  .cov-key { color: #4c9aff; }
  .result { margin-top: 6px; border: 1px solid #6b5a00; border-radius: 4px; padding: 4px 6px; }
  .result p { margin: 4px 0; }
  .head { display: flex; gap: 6px; align-items: center; }
  .head b { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .status { border: 1px solid var(--border); border-radius: 3px; padding: 0 4px; }
  .status.done { color: #6ee7a0; }
  .status.cancelled { color: #ffd400; }
  .status.failed { color: #ff6b6b; }
  table { width: 100%; border-collapse: collapse; }
  th, td { text-align: right; padding: 1px 3px; }
  th:first-child, td:first-child { text-align: left; max-width: 90px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  th { color: var(--muted); font-weight: 400; }
  ul { list-style: none; margin: 4px 0 0; padding: 0; display: flex; flex-direction: column; gap: 2px; }
  .run { width: 100%; display: flex; justify-content: space-between; gap: 6px; padding: 2px 6px; text-align: left; }
  .run.selected { border-color: #ffaa00; }
  .err { color: #ff6b6b; margin: 6px 0 0; }
</style>
