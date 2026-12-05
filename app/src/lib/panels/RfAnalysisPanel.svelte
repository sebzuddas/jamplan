<script lang="ts">
  import { app } from '../stores/app.svelte'
  import {
    PRODUCT_SHORT, addCustomBand, assets, autoCoverage, bandsOf, computeBand, computeVisibleBands, launchSites, removeCustomBand, selectBand,
    setDatum, zRange,
  } from '../stores/assets.svelte'
  import { loadProfiles, sim } from '../stores/sim.svelte'
  import type { DroneLinkSpec } from '../types'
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
    { id: 'js', label: 'J/S against a drone link', needs: 'jam',
      title: 'Jamming over the wanted signal of a red drone link, for a drone at the receiver height: the operator at a launch site sends, the drone receives. Uses the link\'s own channel.' },
  ]

  // ---- J/S: launch sites and the drone links received on the drone (command, GNSS)
  const sites = $derived(launchSites())
  const rxLinks = (id: string) => sim.profiles.find((p) => p.id === id)?.links.filter((l) => l.role !== 'video') ?? []
  const jsProfiles = $derived(sim.profiles.filter((p) => rxLinks(p.id).length > 0))
  /** J/S at which a digital link drops to 50 % quality (noise neglected): processing gain − lowest SINR50. */
  function breaking(l: DroneLinkSpec | undefined): number | null {
    const m = l?.model as { type: string; steps?: { sinr50_db: number }[]; processing_gain_db?: number; capture_db?: number } | undefined
    if (!m) return null
    if (m.type === 'digital' && m.steps?.length) return (m.processing_gain_db ?? 0) - Math.min(...m.steps.map((s) => s.sinr50_db))
    return m.capture_db != null ? -m.capture_db : null
  }
  const jsBreak = $derived(breaking(rxLinks(assets.js.profile).find((l) => l.role === assets.js.role)))
  $effect(() => void loadProfiles())
  function setJs(patch: Partial<typeof assets.js>) {
    Object.assign(assets.js, patch)
    const links = rxLinks(assets.js.profile)
    if (!links.some((l) => l.role === assets.js.role) && links[0]) assets.js.role = links[0].role as 'command' | 'gnss'
    if (patch.profile || patch.role) assets.js.threshold = null // back to the link's breaking J/S
    if (assets.js.threshold == null) assets.js.threshold = breaking(links.find((l) => l.role === assets.js.role))
    computeVisibleBands()
  }

  // ---- Z slider (VIEW-009) and attenuation (VIEW-008)
  const range = $derived(zRange())
  const datumText = $derived(assets.settings.rx_datum === 'agl' ? 'above ground' : 'AMSL')
  const att = $derived(assets.settings.attenuation)
  const attText = $derived(att.flat_db ? `${att.flat_db} dB flat` : att.db_per_km ? `${att.db_per_km} dB/km` : '')
  function setAttMode(m: 'flat' | 'per_km') {
    if (assets.attMode === m) return
    assets.attMode = m
    assets.settings.attenuation = { flat_db: 0, db_per_km: 0 }
    autoCoverage()
  }
  function setAtt(v: number) {
    assets.settings.attenuation = assets.attMode === 'flat' ? { flat_db: v, db_per_km: 0 } : { flat_db: 0, db_per_km: v }
    autoCoverage()
  }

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
    if (p === 'js' && assets.js.threshold == null) setJs({})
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
        {#if st.product === 'js'}
          <div class="grid js">
            {#if !sites.length}
              <p class="hint wide">Add a drone launch site first (Simulate panel → + Launch site): the operator stands there.</p>
            {:else}
              <label class="wide">Launch site (operator)
                <select value={assets.js.site ?? sites[0].id} onchange={(e) => setJs({ site: (e.target as HTMLSelectElement).value })}>
                  {#each sites as s (s.id)}<option value={s.id}>{s.name}</option>{/each}
                </select></label>
            {/if}
            <label>Drone
              <select value={assets.js.profile} onchange={(e) => setJs({ profile: (e.target as HTMLSelectElement).value })}>
                {#each jsProfiles as p (p.id)}<option value={p.id}>{p.name}</option>{/each}
              </select></label>
            <label>Link on the drone
              <select value={assets.js.role} onchange={(e) => setJs({ role: (e.target as HTMLSelectElement).value as 'command' | 'gnss' })}>
                {#each rxLinks(assets.js.profile) as l (l.role)}<option value={l.role}>{l.role} · {l.freq_mhz} MHz</option>{/each}
              </select></label>
            <label>Contour J/S (dB) <input type="number" step="1" value={assets.js.threshold ?? 0}
              onchange={(e) => { assets.js.threshold = Number((e.target as HTMLInputElement).value); computeVisibleBands() }} /></label>
            {#if jsBreak != null}<p class="hint">The link breaks near J/S = {jsBreak} dB (processing gain − SINR50, noise neglected): red is denied.</p>{/if}
          </div>
        {/if}

        <div class="zbox">
          <div class="zhead">
            <span class="title">Receiver height (Z)</span>
            <div class="seg" role="group" aria-label="Datum">
              <button class:active={assets.settings.rx_datum === 'agl'} onclick={() => setDatum('agl')} title="Height above the ground or roof under each cell">AGL</button>
              <button class:active={assets.settings.rx_datum === 'amsl'} onclick={() => setDatum('amsl')}
                title="A level slice above mean sea level: cells where the ground is higher are masked">AMSL</button>
            </div>
          </div>
          <div class="zrow">
            <input type="range" min={range[0]} max={range[1]} step={assets.zStep} bind:value={assets.settings.rx_height_m} oninput={() => autoCoverage()} />
            <input class="num" type="number" min={range[0]} max={range[1]} step={assets.zStep} bind:value={assets.settings.rx_height_m} onchange={() => computeVisibleBands()} />
            <span class="unit">m</span>
          </div>
          <div class="zrow small">
            <label>Step <input class="num" type="number" min="1" max="100" step="1" bind:value={assets.zStep} /> m</label>
            <span class="hint"><kbd>[</kbd> <kbd>]</kbd> step down / up; levels already computed show at once</span>
          </div>
        </div>

        <div class="zbox">
          <div class="zhead">
            <span class="title" title="A quick sensitivity for weather and other unmodelled losses (VIEW-008). Not a weather model.">Excess loss</span>
            <div class="seg" role="group" aria-label="Attenuation mode">
              <button class:active={assets.attMode === 'flat'} onclick={() => setAttMode('flat')} title="The same loss on every path">dB flat</button>
              <button class:active={assets.attMode === 'per_km'} onclick={() => setAttMode('per_km')} title="Specific attenuation times the path length">dB/km</button>
            </div>
          </div>
          <div class="zrow">
            {#if assets.attMode === 'flat'}
              <input type="range" min="0" max="40" step="0.5" value={att.flat_db} oninput={(e) => setAtt(Number((e.target as HTMLInputElement).value))} />
              <span class="val">{att.flat_db.toFixed(1)} dB</span>
            {:else}
              <input type="range" min="0" max="10" step="0.1" value={att.db_per_km} oninput={(e) => setAtt(Number((e.target as HTMLInputElement).value))} />
              <span class="val">{att.db_per_km.toFixed(1)} dB/km</span>
            {/if}
          </div>
          <p class="hint">User-set sensitivity, not a weather model. Optimiser and simulation runs started now use it too.</p>
        </div>

        <div class="grid">
          <label>Layer opacity
            {#if layer}<input type="range" min="0" max="1" step="0.05" bind:value={layer.opacity} />{/if}
          </label>
          {#if st.product === 'sinr'}
            <label>Required SINR (dB) <input type="number" step="1" bind:value={assets.sinrThreshold} onchange={() => computeVisibleBands()} /></label>
          {:else if st.product !== 'js'}
            <label>Threshold (dBm) <input type="number" step="1" bind:value={assets.settings.threshold_dbm} onchange={() => computeVisibleBands()} /></label>
          {/if}
          <label>Cell size (m) <input type="number" step="5" placeholder="auto" value={assets.settings.cell_m ?? ''}
            onchange={(e) => { const v = (e.target as HTMLInputElement).value; assets.settings.cell_m = v === '' ? null : Number(v); computeVisibleBands() }} /></label>
        </div>

        {#if st.error}<p class="err">{st.error}</p>{/if}
        {#if st.result}
          {@const r = st.result}
          <div class="legend">
            <div class="ramp" style:background={legend}></div>
            <div class="labels"><span>{r.threshold_dbm - 30} {r.unit}</span><span>{r.threshold_dbm} {r.unit}</span><span>{r.threshold_dbm + 30} {r.unit}</span></div>
            <div class="labels"><span>Rx {assets.settings.rx_height_m} m {datumText}</span>{#if attText}<span>excess {attText} (user-set)</span>{/if}</div>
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
  .zbox { border: 1px solid var(--border); border-radius: 4px; padding: 4px 6px; margin: 6px 0; }
  .zhead { display: flex; align-items: center; gap: 6px; }
  .zrow { display: flex; align-items: center; gap: 6px; margin-top: 4px; }
  .zrow input[type='range'] { flex: 1; }
  .zrow.small { font-size: 11px; color: var(--muted); }
  .zrow.small label { display: flex; align-items: center; gap: 4px; }
  .num { width: 64px; }
  .unit, .val { color: var(--muted); font-size: 11px; font-variant-numeric: tabular-nums; min-width: 56px; }
  kbd { border: 1px solid var(--border); border-radius: 3px; padding: 0 3px; font-size: 10px; }
  .seg { display: flex; }
  .seg button { border-radius: 0; font-size: 11px; padding: 1px 6px; }
  .seg button:first-child { border-radius: 4px 0 0 4px; }
  .seg button:last-child { border-radius: 0 4px 4px 0; border-left: 0; }
  .seg button.active { background: var(--accent); border-color: var(--accent); color: #fff; }
  select { background: #1e1f22; color: var(--text); border: 1px solid var(--border); border-radius: 4px; padding: 2px 4px; font: inherit; }
</style>
