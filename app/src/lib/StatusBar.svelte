<script lang="ts">
  import { app } from './stores/app.svelte'
  import { assets } from './stores/assets.svelte'

  const fmt = (v: number, pos: string, neg: string) => `${Math.abs(v).toFixed(5)}° ${v >= 0 ? pos : neg}`
  const dem = $derived(app.summary?.dem)
</script>

<footer class="status">
  <span class="cell coords">
    {#if app.cursor}{fmt(app.cursor.lat, 'N', 'S')}, {fmt(app.cursor.lon, 'E', 'W')}{:else}—{/if}
  </span>
  <span class="cell elev" title="Surface elevation under the cursor (GLO-30 DSM, metres above the EGM2008 geoid)">
    elev {app.elevation != null ? `${app.elevation.toFixed(1)} m` : '— m'}
  </span>
  {#if assets.activeBand && assets.bands[assets.activeBand]?.result}
    <span class="cell elev" title="Received power under the cursor (last coverage run)">
      rx {app.coverage != null ? `${app.coverage.toFixed(1)} ${assets.bands[assets.activeBand!]?.result?.unit ?? 'dBm'}` : '—'}
    </span>
  {/if}
  <span class="cell">z {app.zoom.toFixed(1)}</span>
  {#if app.terrain}
    <span class="cell" class:bad={!app.terrain.on} title="3D terrain diagnostics">
      terrain {app.terrain.on ? 'on' : 'OFF'}{app.terrain.centre_m != null ? ` · centre ${app.terrain.centre_m.toFixed(0)} m` : ''}
    </span>
  {/if}
  {#if app.dragSizeKm}
    <span class="cell drag">site {app.dragSizeKm[0].toFixed(2)} × {app.dragSizeKm[1].toFixed(2)} km (max 25 × 25)</span>
  {/if}
  <span class="cell" title="Horizontal resolution of the loaded terrain (MAP-004)">
    {#if dem?.resolution_m}DEM GLO-30 · {dem.resolution_m[0].toFixed(0)} m × {dem.resolution_m[1].toFixed(0)} m{:else}DEM: not loaded{/if}
  </span>
  {#if app.status}
    <span class="cell badge" class:off={app.status.offline}>{app.status.offline ? 'OFFLINE' : 'ONLINE'}</span>
    <span class="cell" class:bad={!assets.engine} title={assets.engineError ?? 'RF engine container'}>
      RF {assets.engine ? `Sionna ${assets.engine.sionna_rt} ${assets.engine.backend.toUpperCase()}` : 'engine off'}
    </span>
    <span class="cell" class:bad={!app.status.db_ok} title={app.status.db_error ?? 'Local geodata cache'}>
      PostGIS {app.status.db_ok ? 'ok' : 'unavailable'}
    </span>
  {:else if app.statusError}
    <span class="cell bad">backend: {app.statusError}</span>
  {/if}
  {#if app.editing}
    <span class="cell tool">Editing {app.editing.label}: drag a vertex · drag a ◦ midpoint to add · Alt-click or Delete to remove · Enter save · Esc cancel</span>
  {/if}
  {#if app.tool !== 'select'}
    <span class="cell tool">
      {#if app.drawingAoi}New area of interest: {/if}{#if app.drawingLaunch}New drone launch site: {/if}
      {#if app.tool === 'point'}Click to add a point · Esc to stop
      {:else}Click to add vertices · double-click or Enter to finish · Backspace undo · Esc cancel{/if}
      {#if app.sketch} · {app.sketch.vertices} vertices, {app.sketch.length_m >= 1000 ? `${(app.sketch.length_m / 1000).toFixed(2)} km` : `${app.sketch.length_m.toFixed(0)} m`}{/if}
    </span>
  {/if}
  {#if app.notice}<span class="cell bad" title={app.notice}>{app.notice}</span>{/if}
  <span class="spacer"></span>
  <span class="cell banner" title="LEG-003">Indicative results only: simulation, not measurement</span>
</footer>

<style>
  .status { display: flex; align-items: center; background: var(--panel); border-top: 1px solid var(--border);
    font-size: 12px; color: var(--muted); font-variant-numeric: tabular-nums; white-space: nowrap; overflow: hidden; }
  .cell { padding: 3px 10px; border-right: 1px solid var(--border); }
  .coords { min-width: 22ch; color: var(--text); }
  .elev { min-width: 10ch; color: var(--text); }
  .spacer { flex: 1; }
  .drag { color: var(--accent); }
  .tool { color: #e8a3df; }
  .badge { color: #6cc070; font-weight: 600; }
  .badge.off { color: #f0b429; }
  .bad { color: #ff6b6b; }
  .banner { border-right: 0; border-left: 1px solid var(--border); color: #f0b429; }
</style>
