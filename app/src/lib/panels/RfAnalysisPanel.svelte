<script lang="ts">
  import { app } from '../stores/app.svelte'
  import {
    PRODUCT_SHORT, addCustomBand, assets, bandsOf, computeBand, computeVisibleBands, removeCustomBand, selectBand,
  } from '../stores/assets.svelte'
  import { layerById } from '../stores/layers.svelte'
  import { COVERAGE_RAMP } from '../map/bindings'
  import type { Product } from '../types'

  let showCard = $state(false)
  let form = $state({ open: false, name: '', lo: 2400, hi: 2483.5, error: '' })

  const bands = $derived(bandsOf(assets.nodes))
  const active = $derived(bands.find((b) => b.key === assets.activeBand))
  const st = $derived(active ? assets.bands[active.key] : undefined)
  const layer = $derived(active ? layerById(active.key) : undefined)
  const legend = `linear-gradient(to right, ${COVERAGE_RAMP.join(', ')})`
  const pct = (x: number) => `${(x * 100).toFixed(1)} %`

  const PRODUCTS: { id: Product; label: string; title: string; needs: 'comms' | 'jam' | 'any' }[] = [
    { id: 'rss', label: 'Signal (strongest comms radio)', needs: 'comms',
      title: 'Received power of the best server: what a receiver can decode' },
    { id: 'sinr', label: 'SINR (signal ÷ interference + noise)', needs: 'comms',
      title: 'Best comms signal over every other emitter in the band (other comms radios and your own jammers) plus thermal noise' },
    { id: 'total', label: 'Total power (all emitters summed)', needs: 'any',
      title: 'Every emitter in the band added in linear power: independent signals add, two equal ones give +3 dB' },
    { id: 'jamming', label: 'Jamming (jammers summed)', needs: 'jam', title: 'Total jamming power in the band' },
  ]

  async function submitBand(e: SubmitEvent) {
    e.preventDefault()
    form.error = ''
    if (!(form.lo > 0 && form.hi > form.lo)) return void (form.error = 'Need 0 < low < high (MHz).')
    try {
      await addCustomBand(form.name, form.lo, form.hi)
      form.open = false
      form.name = ''
    } catch (err) {
      form.error = String(err)
    }
  }

  function setProduct(p: Product) {
    if (!st || !active) return
    st.product = p
    void computeBand(active.key)
  }
</script>

<section class="panel rf">
  <header>RF analysis</header>
  <div class="body">
    {#if !app.project}
      <p class="hint">Open a site first.</p>
    {:else}
      <div class="row">
        <span class="title">Frequency bands</span>
        <button class="link" onclick={() => (form.open = !form.open)}>{form.open ? 'Cancel' : '+ Custom band'}</button>
      </div>
      {#if form.open}
        <form class="grid" onsubmit={submitBand}>
          <label class="wide">Name <input bind:value={form.name} placeholder="e.g. ISM 2.4 GHz" /></label>
          <label>Low (MHz) <input type="number" step="any" bind:value={form.lo} /></label>
          <label>High (MHz) <input type="number" step="any" bind:value={form.hi} /></label>
          {#if form.error}<p class="err wide">{form.error}</p>{/if}
          <button class="primary wide" type="submit">Add band and analyse</button>
        </form>
      {/if}
      {#if !bands.length}
        <p class="hint">Place RF nodes (Assets panel): each band their radios use appears here, or add a custom band.</p>
      {/if}
      <ul class="bands">
        {#each bands as b (b.key)}
          <li class:active={assets.activeBand === b.key}>
            <button class="band" onclick={() => selectBand(b.key)} title="Analyse this band">
              <input type="radio" checked={assets.activeBand === b.key} tabindex="-1" />
              <span class="bl">{b.label}{#if b.custom}<i> custom</i>{/if}</span>
              <small>{b.comms}c · {b.jam}j{assets.bands[b.key]?.computing ? ' …' : ''}</small>
            </button>
            {#if b.custom}<button class="x" title="Remove this band" onclick={() => removeCustomBand(b.custom!.id)}>✕</button>{/if}
          </li>
        {/each}
      </ul>

      {#if active && st}
        <div class="row"><span class="title">Show</span></div>
        <div class="products">
          {#each PRODUCTS as p (p.id)}
            {@const ok = p.needs === 'any' ? active.comms + active.jam > 0 : p.needs === 'comms' ? active.comms > 0 : active.jam > 0}
            <label class:off={!ok} title={p.title}>
              <input type="radio" name="product" checked={st.product === p.id} disabled={!ok} onchange={() => setProduct(p.id)} /> {p.label}
            </label>
          {/each}
        </div>
        <div class="grid">
          <label>Layer opacity
            {#if layer}<input type="range" min="0" max="1" step="0.05" bind:value={layer.opacity} />{/if}
          </label>
          {#if st.product === 'sinr'}
            <label>Required SINR (dB) <input type="number" step="1" bind:value={assets.sinrThreshold} onchange={() => computeVisibleBands()} /></label>
          {:else}
            <label>Threshold (dBm) <input type="number" step="1" bind:value={assets.settings.threshold_dbm} onchange={() => computeVisibleBands()} /></label>
          {/if}
          <label>Receiver height (m) <input type="number" step="0.5" bind:value={assets.settings.rx_height_m} onchange={() => computeVisibleBands()} /></label>
          <label>Cell size (m) <input type="number" step="5" placeholder="auto" value={assets.settings.cell_m ?? ''}
            onchange={(e) => { const v = (e.target as HTMLInputElement).value; assets.settings.cell_m = v === '' ? null : Number(v); computeVisibleBands() }} /></label>
        </div>

        {#if st.error}<p class="err">{st.error}</p>{/if}
        {#if st.result}
          {@const r = st.result}
          <div class="legend">
            <div class="ramp" style:background={legend}></div>
            <div class="labels"><span>{r.threshold_dbm - 30} {r.unit}</span><span>{r.threshold_dbm} {r.unit}</span><span>{r.threshold_dbm + 30} {r.unit}</span></div>
          </div>
          <table>
            <tbody>
              <tr><th>Site ≥ {r.threshold_dbm} {r.unit}</th><td>{pct(r.stats.above)} <small>(−10 dB {pct(r.stats.above_minus10)}, +10 dB {pct(r.stats.above_plus10)})</small></td></tr>
              {#each r.aoi as a (a.layer_id + a.name)}
                <tr class="aoi"><th>AoI “{a.name}”</th><td>{pct(a.above)} ≥ threshold · worst {Number.isFinite(a.min) ? `${a.min.toFixed(0)} ${r.unit}` : '—'}</td></tr>
              {/each}
              {#if r.stats.no_path > 0}<tr><th>No path found</th><td>{pct(r.stats.no_path)}</td></tr>{/if}
              <tr><th>Range</th><td>{r.stats.min_dbm.toFixed(0)} to {r.stats.max_dbm.toFixed(0)} {r.unit}</td></tr>
              {#if st.product === 'sinr'}<tr><th>Noise floor</th><td>{r.noise_dbm.toFixed(1)} dBm</td></tr>{/if}
              <tr><th>Engine</th><td>{st.engine === 'sionna' ? 'Sionna RT' : 'Quick (live)'} · {r.transmitters} radios · {r.timing_s.toFixed(2)} s</td></tr>
            </tbody>
          </table>
          {#if !r.aoi.length}<p class="hint">Mark a drawn area as an <b>area of interest</b> (Properties) to get its coverage here.</p>{/if}
          {#each r.warnings as w (w)}<p class="warnline">{w}</p>{/each}
        {/if}

        <div class="grid">
          <label>Sionna max depth <input type="number" min="0" max="10" bind:value={assets.settings.max_depth} /></label>
          <label>Sionna rays/radio (M) <input type="number" step="0.5" value={assets.settings.samples_per_tx / 1e6}
            onchange={(e) => (assets.settings.samples_per_tx = Math.round(Number((e.target as HTMLInputElement).value) * 1e6))} /></label>
        </div>
        <div class="row">
          <button disabled={!assets.engine || st.computing} onclick={() => computeBand(active.key, [], 'sionna')}
            title={assets.engine ? 'Ray trace this band with Sionna RT (reflections, buildings in 3D)' : 'Start the engine: just engines-up'}>
            {st.computing ? 'Computing…' : 'Refine with Sionna RT'}
          </button>
          {#if st.computing && assets.progress}<span class="hint">{assets.progress}</span>{/if}
        </div>
        <p class="hint">Live: recomputed with the Quick model as you place, drag or edit nodes. Product: {PRODUCT_SHORT[st.product]}.</p>

        {#if st.result}
          <button class="sect" onclick={() => (showCard = !showCard)}>{showCard ? '▾' : '▸'} Model card</button>
          {#if showCard}
            <table class="card"><tbody>
              {#each st.result.model_card as [k, v] (k)}<tr><th>{k}</th><td>{v}</td></tr>{/each}
            </tbody></table>
          {/if}
        {/if}
      {/if}
    {/if}
  </div>
</section>

<style>
  .rf { display: flex; flex-direction: column; min-height: 0; }
  .body { padding: 6px 10px 10px; overflow: auto; flex: 1; }
  .row { display: flex; align-items: center; gap: 8px; margin: 6px 0 4px; }
  .title { font-weight: 600; flex: 1; }
  ul { list-style: none; margin: 0; padding: 0; }
  .bands li { display: flex; border: 1px solid var(--border); border-radius: 4px; margin-bottom: 3px; }
  .bands li.active { border-color: var(--accent); background: #1d2b3a; }
  .band { display: flex; align-items: center; gap: 6px; flex: 1; min-width: 0; background: none; border: 0; color: inherit; padding: 4px 6px; cursor: pointer; text-align: left; }
  .bl { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .bl i { color: var(--accent); font-style: normal; font-size: 10px; }
  .band small { margin-left: auto; color: var(--muted); white-space: nowrap; }
  .x { background: none; border: 0; color: var(--muted); cursor: pointer; }
  .products { display: flex; flex-direction: column; gap: 2px; font-size: 12px; }
  .products label { display: flex; gap: 6px; align-items: center; cursor: pointer; }
  .products label.off { opacity: 0.4; }
  .grid { display: grid; grid-template-columns: 1fr 1fr; gap: 4px 8px; margin: 6px 0; }
  .grid label { display: flex; flex-direction: column; gap: 2px; color: var(--muted); font-size: 11px; }
  .wide { grid-column: 1 / -1; }
  input:not([type='checkbox']):not([type='radio']) { background: #1e1f22; color: var(--text); border: 1px solid var(--border); border-radius: 4px; padding: 3px 5px; font: inherit; min-width: 0; }
  .sect { display: block; width: 100%; text-align: left; background: #26282c; border: 0; border-radius: 0; color: var(--text); font-weight: 600; padding: 5px 6px; margin: 6px 0 4px; cursor: pointer; }
  .link { background: none; border: 0; color: var(--accent); cursor: pointer; padding: 0 4px; font-size: 12px; }
  .hint { color: var(--muted); font-size: 11px; margin: 4px 0; }
  .err { color: #ff6b6b; font-size: 12px; white-space: pre-wrap; margin: 4px 0; }
  .warnline { color: #f0b429; font-size: 11px; margin: 2px 0; }
  table { width: 100%; border-collapse: collapse; font-size: 12px; }
  th, td { text-align: left; padding: 2px 4px; border-bottom: 1px solid var(--border); vertical-align: top; }
  th { color: var(--muted); font-weight: normal; width: 42%; }
  td small { color: var(--muted); }
  tr.aoi th { color: #6ee7a0; }
  .legend { margin: 4px 0; font-size: 11px; color: var(--muted); }
  .ramp { height: 8px; border-radius: 2px; border: 1px solid var(--border); }
  .labels { display: flex; justify-content: space-between; }
</style>
