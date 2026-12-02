<script lang="ts">
  // Placement optimiser setup, run and results (bottom-left overlay, below the AoI list).
  import { assets } from '../stores/assets.svelte'
  import { features } from '../stores/features.svelte'
  import { cancelOptimiser, opt, removeRun, runOptimiser, saveRunAsNodes, selectRun } from '../stores/opt.svelte'
  import type { OptIteration } from '../types'

  let collapsed = $state(false)
  let showPast = $state(false)

  const s = opt.settings
  const archetype = $derived(assets.archetypes.find((a) => a.id === s.archetype))
  const radios = $derived((archetype?.node.radios ?? []).map((r, i) => ({ r, i })).filter((x) => x.r.enabled))
  const hasAoi = $derived(features.layers.some((l) => l.kind === 'aoi' && l.feature_count > 0))
  const run = $derived(opt.runs.find((r) => r.id === opt.selected) ?? null)
  const series = $derived<OptIteration[]>(opt.running ? opt.live : opt.iterations)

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
          {#if r.score.in_keepout > 0}<p class="err">{r.score.in_keepout} node(s) inside a keep-out zone: no feasible layout found.</p>{/if}
          <table>
            <thead><tr><th>Area</th><th>points</th><th>cov.</th><th>−10</th><th>+10</th></tr></thead>
            <tbody>
              {#each r.score.per_area as a, i (i)}
                <tr><td>{a.name}</td><td>{a.points}</td><td>{pct(a.coverage)}</td><td>{pct(a.coverage_minus10)}</td><td>{pct(a.coverage_plus10)}</td></tr>
              {/each}
            </tbody>
          </table>
          <div class="buttons">
            <button class="primary" disabled={r.score.nodes_on === 0 || r.score.in_keepout > 0} onclick={() => saveRunAsNodes(run.id)}
              title="Create RF nodes at the amber markers">Save as nodes</button>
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
  .grid input, .grid select { padding: 2px 4px; min-width: 0; }
  .buttons { display: flex; align-items: center; gap: 6px; margin-top: 6px; flex-wrap: wrap; }
  .buttons button { padding: 2px 10px; }
  .danger { border-color: #7a3030; color: #ff8a8a; }
  .muted { color: var(--muted); }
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
