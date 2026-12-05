<script lang="ts">
  // Drone-wave simulation: setup, run, Monte Carlo results and past runs (bottom-left overlay,
  // below the placement optimiser). The replay controls sit in ReplayBar at the bottom of the map.
  import { onMount } from 'svelte'
  import { assets } from '../stores/assets.svelte'
  import { features } from '../stores/features.svelte'
  import { cancelSim, chooseOrigin, defaultOrigins, loadProfiles, newWave, removeSimRun, runSimulation, selectSimRun, sim } from '../stores/sim.svelte'
  import { app } from '../stores/app.svelte'
  import type { SimWave } from '../types'

  let collapsed = $state(true)
  let showPast = $state(false)
  let showCard = $state(false)

  onMount(() => void loadProfiles())

  const sc = sim.settings.scenario
  const launchSites = $derived(features.layers.filter((l) => l.kind === 'launch' && l.feature_count > 0).sort((a, b) => a.sort - b.sort))
  const hasTarget = $derived(features.layers.some((l) => (l.kind === 'asset' || l.kind === 'aoi') && l.feature_count > 0))
  const hasAsset = $derived(features.layers.some((l) => l.kind === 'asset' && l.feature_count > 0))
  const jamRadios = $derived(
    assets.nodes.reduce((n, x) => n + ((x.spec?.radios ?? []).filter((r) => r.enabled && r.function === 'jam').length), 0),
  )
  const run = $derived(sim.runs.find((r) => r.id === sim.selected) ?? null)
  const drones = $derived(run?.result?.trials.find((t) => t.index === sim.trial)?.drones ?? [])
  const recorded = $derived(run?.result?.trials.filter((t) => t.recorded).map((t) => t.index) ?? [])
  const nameOf = (id: string) => sim.profiles.find((p) => p.id === id)?.name ?? id

  const pct = (v: number) => `${(100 * v).toFixed(0)} %`
  const when = (t: number) => new Date(t * 1000).toLocaleString(undefined, { dateStyle: 'short', timeStyle: 'short' })
  const OUTCOME: Record<string, string> = {
    leaked: 'reached the asset', crashed: 'crashed', landed: 'landed', returned: 'returned home', exhausted: 'out of endurance',
    airborne: 'held off', not_launched: 'not launched',
  }

  function addGroup(wave: SimWave) {
    wave.groups.push({ profile: sim.profiles[0]?.id ?? 'fpv-a0', count: 1 })
  }
  function toggleSite(wave: SimWave, name: string, on: boolean) {
    wave.sites = on ? [...wave.sites, name] : wave.sites.filter((n) => n !== name)
  }
  /** Mark a launch site: the next point clicked on the map. */
  function addLaunchSite() {
    app.tool = 'point'
    app.drawingLaunch = true
  }
  // Launch sites are the default origin whenever the project has any (also for waves added later).
  $effect(() => defaultOrigins(launchSites.length > 0))
  // Leaving the point tool abandons a pending "+ Launch site".
  $effect(() => {
    if (app.tool !== 'point') app.drawingLaunch = false
  })
  /** Optional numeric override: blank means the profile's own value. */
  function optional(e: Event & { currentTarget: HTMLInputElement }, set: (v: number | null) => void) {
    const v = e.currentTarget.value.trim()
    set(v === '' ? null : Number(v))
  }
</script>

<section>
  <button class="toggle" onclick={() => (collapsed = !collapsed)} title={collapsed ? 'Expand' : 'Collapse'}>
    {collapsed ? '▸' : '▾'} Simulate drone waves
  </button>

  {#if !collapsed}
    <p class="muted small">
      Red drones fly at the {hasAsset ? 'protected assets' : 'areas of interest (no asset layer yet)'}; the
      {jamRadios} enabled jam radio{jamRadios === 1 ? '' : 's'} on the map act on their links.
    </p>

    {#each sc.waves as wave, w (w)}
      <div class="wave">
        <div class="wave-head">
          <b>Wave {w + 1}</b>
          <select value={wave.origin} onchange={(e) => chooseOrigin(wave, e.currentTarget.value as SimWave['origin'])} disabled={sim.running}
            title="Where this wave's drones start (launch sites by default when the map has any)">
            <option value="directions">from threat directions</option>
            <option value="sites">from launch sites</option>
          </select>
          <button class="x" onclick={() => sc.waves.splice(w, 1)} disabled={sim.running || sc.waves.length === 1} title="Remove wave">×</button>
        </div>
        <div class="groups">
          {#each wave.groups as g, i (i)}
            <div class="group">
              <select bind:value={g.profile} disabled={sim.running} title={nameOf(g.profile)}>
                {#each sim.profiles as p (p.id)}<option value={p.id}>{p.autonomy} · {p.name.replace(/ \(.*\)$/, '')}</option>{/each}
              </select>
              <input type="number" min="0" max="50" step="1" bind:value={g.count} disabled={sim.running} title="Drones in this group" />
              <button class="x" onclick={() => wave.groups.splice(i, 1)} disabled={sim.running || wave.groups.length === 1} title="Remove">×</button>
            </div>
          {/each}
          <button class="small" onclick={() => addGroup(wave)} disabled={sim.running}>+ Drone type</button>
        </div>

        {#if wave.origin === 'sites'}
          {#if launchSites.length === 0}
            <p class="err small">No launch sites yet: use + Launch site below, or switch to threat directions for drones from outside the site.</p>
          {:else}
            <div class="sites" title="Drones launch from these sites in turn; none ticked means all">
              {#each launchSites as l (l.id)}
                <label><input type="checkbox" checked={wave.sites.includes(l.name)} disabled={sim.running}
                  onchange={(e) => toggleSite(wave, l.name, e.currentTarget.checked)} />{l.name}</label>
              {/each}
              {#if wave.sites.length === 0}<span class="muted">(all)</span>{/if}
            </div>
          {/if}
        {/if}

        <div class="grid">
          {#if wave.origin === 'directions'}
            <label title="Direction the threat comes from, degrees clockwise from north">Bearing °
              <input type="number" min="0" max="360" step="5" bind:value={wave.bearing_deg} disabled={sim.running} /></label>
            <label title="Number of approach bearings, spread evenly over the spread angle">Bearings
              <input type="number" min="1" max="12" step="1" bind:value={wave.bearings} disabled={sim.running} /></label>
            <label title="Arc the bearings span">Spread °
              <input type="number" min="0" max="360" step="5" bind:value={wave.spread_deg} disabled={sim.running} /></label>
            <label title="Random bearing offset per drone, ±">Jitter °
              <input type="number" min="0" max="180" step="1" bind:value={wave.jitter_deg} disabled={sim.running} /></label>
            <label title="Launch (and operator) distance from the asset, ±10 % per drone">Launch m
              <input type="number" min="200" max="30000" step="100" bind:value={wave.distance_m} disabled={sim.running} /></label>
          {:else}
            <label title="Random launch offset around the site">Scatter m
              <input type="number" min="0" max="1000" step="5" bind:value={wave.site_jitter_m} disabled={sim.running} /></label>
          {/if}
          <label title="Time after the start of the trial when this wave begins">Start s
            <input type="number" min="0" max="7200" step="10" bind:value={wave.start_s} disabled={sim.running} /></label>
          <label title="Time between launches">Spacing s
            <input type="number" min="0" max="600" step="1" bind:value={wave.spacing_s} disabled={sim.running} /></label>
          <label title="Cruise height above ground for every drone; blank uses each profile's own">Height m
            <input type="number" min="1" max="3000" step="5" value={wave.altitude_agl_m ?? ''} placeholder="profile" disabled={sim.running}
              onchange={(e) => optional(e, (v) => (wave.altitude_agl_m = v))} /></label>
          <label title="Cruise speed for every drone; blank uses each profile's own">Speed m/s
            <input type="number" min="1" max="100" step="1" value={wave.speed_m_s ?? ''} placeholder="profile" disabled={sim.running}
              onchange={(e) => optional(e, (v) => (wave.speed_m_s = v))} /></label>
        </div>
      </div>
    {/each}
    <div class="buttons">
      <button class="small" onclick={() => sc.waves.push(newWave(launchSites.length ? 'sites' : 'directions'))} disabled={sim.running}>+ Wave</button>
      <button class="small" onclick={addLaunchSite} disabled={sim.running || app.drawingLaunch} title="Click on the map (inside the site) to mark where drones and their operators launch from">
        {app.drawingLaunch ? 'Click the map…' : '+ Launch site'}</button>
      {#if launchSites.length}<span class="muted small">{launchSites.length} launch site{launchSites.length === 1 ? '' : 's'}</span>{/if}
    </div>

    <div class="grid">
      <label title="A drone this close to a protected asset has leaked">Standoff m
        <input type="number" min="1" max="5000" step="10" bind:value={sc.standoff_m} disabled={sim.running} /></label>
      <label title="Simulated time per trial">Duration s
        <input type="number" min="10" max="7200" step="30" bind:value={sc.duration_s} disabled={sim.running} /></label>
      <label>Wind m/s
        <input type="number" min="0" max="40" step="1" bind:value={sc.wind_m_s} disabled={sim.running} /></label>
      <label title="Direction the wind blows from">Wind from °
        <input type="number" min="0" max="360" step="10" bind:value={sc.wind_from_deg} disabled={sim.running} /></label>
      <label title="Operator antenna height above ground (the operator stands at the launch point)">Operator m
        <input type="number" min="0" max="50" step="1" bind:value={sc.operator_agl_m} disabled={sim.running} /></label>
      <label title="Monte Carlo trials, each with its own seed">Trials
        <input type="number" min="1" max="2000" step="10" bind:value={sim.settings.trials} disabled={sim.running} /></label>
      <label title="Same seed and settings give the same result">Seed
        <input type="number" min="0" step="1" bind:value={sim.settings.seed} disabled={sim.running} /></label>
      <label title="The first trials keep full traces for replay">Replayable
        <input type="number" min="0" max="10" step="1" bind:value={sim.settings.record_trials} disabled={sim.running} /></label>
    </div>

    <div class="buttons">
      {#if sim.running}
        <button class="danger" onclick={cancelSim}>Cancel</button>
        <span class="muted">{sim.progress ? `${sim.progress.done}/${sim.progress.trials} trials` : 'starting…'}</span>
      {:else}
        <button class="primary" onclick={runSimulation} disabled={!hasTarget} title={hasTarget ? 'Run the Monte Carlo trials' : 'Add an asset or area of interest first'}>Run</button>
        {#if !hasTarget}<span class="muted">Add an asset or area of interest first.</span>{/if}
        {#if assets.settings.attenuation.flat_db || assets.settings.attenuation.db_per_km}
          <span class="muted" title="Set in RF analysis → Excess loss; recorded with the run">excess loss {assets.settings.attenuation.flat_db ? `${assets.settings.attenuation.flat_db} dB` : `${assets.settings.attenuation.db_per_km} dB/km`} applies</span>
        {/if}
      {/if}
    </div>
    {#if sim.running && sim.progress}
      <div class="bar"><div style:width={`${(100 * sim.progress.done) / Math.max(1, sim.progress.trials)}%`}></div></div>
    {/if}

    {#if run && !sim.running}
      <div class="result">
        <div class="head">
          <b title={run.name}>{run.name}</b>
          <span class={`status ${run.status}`}>{run.status}</span>
        </div>
        {#if run.result}
          {@const r = run.result}
          {@const s = r.summary}
          <p class="big">
            P(protect) <b>{pct(s.p_protect)}</b> <span class="muted">(95 % {pct(s.ci95[0])}–{pct(s.ci95[1])}, {s.trials} trials)</span>
          </p>
          <p class="muted small">
            Trials where no RF-addressable drone reached the standoff. Counting RF-immune drones too: {pct(s.p_protect_all)}.
            Per trial: {s.mean_leaked.toFixed(2)} addressable drone(s) leak, {s.mean_residual.toFixed(2)} RF-immune (residual jamming cannot address).
          </p>
          <table>
            <thead><tr><th>Drone</th><th title="Drone-trials">n</th><th>leaked</th><th title="Stopped or held off because a link was jammed">jammed</th><th title="Lost a link to range or terrain, not jamming">range</th><th title="Still flying outside the standoff at the end">held</th></tr></thead>
            <tbody>
              {#each s.by_profile as p (p.profile)}
                <tr class:immune={p.immune}>
                  <td title={nameOf(p.profile)}>{p.autonomy} {p.profile}</td><td>{p.drones}</td><td class:bad={p.leaked > 0}>{p.leaked}</td>
                  <td>{p.by_jamming}</td><td>{p.by_range}</td><td>{p.held_off}</td>
                </tr>
              {/each}
            </tbody>
          </table>
          <p class="muted small">
            Targets: {r.target_kind === 'asset' ? 'assets' : 'areas of interest (no asset layer)'} ·
            {#if r.launch_sites?.length}Launch sites: {r.launch_sites.join(', ')} ·{/if} {r.jam_radios} jam radios on {r.nodes} node{r.nodes === 1 ? '' : 's'} · {r.timing_s.toFixed(1)} s
          </p>

          {#if recorded.length}
            <div class="replay-head">
              <span>Replay trial</span>
              <select value={sim.trial} onchange={(e) => selectSimRun(run.id, Number(e.currentTarget.value))}>
                {#each recorded as i (i)}<option value={i}>{i + 1}</option>{/each}
              </select>
            </div>
            <table class="drones">
              <thead><tr><th>#</th><th>drone</th><th>outcome</th><th>at</th></tr></thead>
              <tbody>
                {#each drones as d (d.drone)}
                  <tr><td>{d.drone + 1}</td><td title={nameOf(d.profile)}>{d.autonomy} {d.profile}</td>
                    <td class:bad={d.outcome === 'leaked'}>{OUTCOME[d.outcome]}{d.cause && d.outcome !== 'leaked' ? ` (${d.cause === 'range' ? 'range' : 'jammed'})` : ''}</td>
                    <td>{d.t_end_s.toFixed(0)} s</td></tr>
                {/each}
              </tbody>
            </table>
          {/if}

          <button class="toggle small" onclick={() => (showCard = !showCard)}>{showCard ? '▾' : '▸'} Model card</button>
          {#if showCard}
            <dl>{#each r.model_card as [k, v] (k)}<dt>{k}</dt><dd>{v}</dd>{/each}</dl>
          {/if}
          <div class="buttons">
            <button onclick={() => selectSimRun(null)} title="Hide the replay from the map">Hide</button>
            <button class="danger" onclick={() => removeSimRun(run.id)}>Delete</button>
          </div>
        {:else if run.error}
          <p class="err">{run.error}</p>
          <div class="buttons"><button class="danger" onclick={() => removeSimRun(run.id)}>Delete</button></div>
        {/if}
      </div>
    {/if}

    {#if sim.error}<p class="err">{sim.error}</p>{/if}

    {#if sim.runs.length}
      <button class="toggle small" onclick={() => (showPast = !showPast)}>{showPast ? '▾' : '▸'} Past simulations ({sim.runs.length})</button>
      {#if showPast}
        <ul>
          {#each sim.runs as r (r.id)}
            <li>
              <button class="run" class:selected={r.id === sim.selected} disabled={sim.running} onclick={() => selectSimRun(r.id)} title={r.name}>
                <span>{when(r.started_at)}</span>
                <span>{r.result ? `P ${pct(r.result.summary.p_protect)}` : r.status} · {r.settings.trials} trials · seed {r.seed}</span>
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
  .small { font-size: 0.92em; }
  p.small { margin: 4px 0; }
  .muted { color: var(--muted); }
  .wave { margin-top: 6px; padding: 4px 6px; border: 1px solid var(--border); border-radius: 4px; }
  .wave-head { display: flex; gap: 6px; align-items: center; }
  .wave-head select { flex: 1; min-width: 0; padding: 2px 4px; }
  .sites { display: flex; flex-wrap: wrap; gap: 2px 10px; margin-top: 4px; }
  .sites label { display: flex; align-items: center; gap: 3px; }
  .groups { display: flex; flex-direction: column; gap: 3px; margin-top: 4px; }
  .group { display: flex; gap: 4px; }
  .group select { flex: 1; min-width: 0; padding: 2px 4px; }
  .group input { width: 46px; padding: 2px 4px; }
  .x { padding: 0 6px; }
  .groups > button { align-self: flex-start; padding: 1px 8px; }
  .grid { display: grid; grid-template-columns: 1fr 1fr 1fr; gap: 4px 6px; margin-top: 6px; }
  .grid label { display: flex; flex-direction: column; gap: 1px; color: var(--muted); }
  .grid input { padding: 2px 4px; min-width: 0; }
  .buttons { display: flex; align-items: center; gap: 6px; margin-top: 6px; flex-wrap: wrap; }
  .buttons button { padding: 2px 10px; }
  .danger { border-color: #7a3030; color: #ff8a8a; }
  .bar { height: 4px; background: var(--border); border-radius: 2px; margin-top: 4px; overflow: hidden; }
  .bar div { height: 100%; background: #bf5af2; }
  .result { margin-top: 6px; border: 1px solid #4b2a66; border-radius: 4px; padding: 4px 6px; }
  .result p { margin: 4px 0; }
  .big { font-size: 1.1em; }
  .head { display: flex; gap: 6px; align-items: center; }
  .head b { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .status { border: 1px solid var(--border); border-radius: 3px; padding: 0 4px; }
  .status.done { color: #6ee7a0; }
  .status.cancelled { color: #ffd400; }
  .status.failed { color: #ff6b6b; }
  table { width: 100%; border-collapse: collapse; margin-top: 4px; }
  th, td { text-align: right; padding: 1px 3px; }
  th:first-child, td:first-child { text-align: left; }
  table:not(.drones) td:first-child { max-width: 100px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .drones td:nth-child(2) { text-align: left; }
  .drones td:nth-child(3) { text-align: left; }
  .drones th:nth-child(2), .drones th:nth-child(3) { text-align: left; }
  th { color: var(--muted); font-weight: 400; }
  tr.immune td { color: var(--muted); }
  .bad { color: #ff6b6b; }
  .replay-head { display: flex; gap: 6px; align-items: center; margin-top: 6px; }
  dl { margin: 4px 0; display: grid; grid-template-columns: auto 1fr; gap: 2px 6px; font-size: 0.9em; }
  dt { color: var(--muted); }
  dd { margin: 0; }
  ul { list-style: none; margin: 4px 0 0; padding: 0; display: flex; flex-direction: column; gap: 2px; }
  .run { width: 100%; display: flex; justify-content: space-between; gap: 6px; padding: 2px 6px; text-align: left; }
  .run.selected { border-color: #bf5af2; }
  .err { color: #ff6b6b; margin: 6px 0 0; white-space: pre-wrap; }
</style>
