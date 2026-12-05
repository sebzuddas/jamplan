<script lang="ts">
  import { app } from '../stores/app.svelte'
  import { tree, moveGroup, moveLayer, type GroupNode, type LayerNode } from '../stores/layers.svelte'
  import { patchUserLayer, persistUserOrder } from '../stores/features.svelte'
  import { refreshLayer } from '../project.svelte'
  import { POWER_LEGEND, RAMP_COLOURS } from '../map/bindings'

  const ramp = `linear-gradient(to right, ${RAMP_COLOURS.join(', ')})`
  const selectedId = $derived(app.selection.kind === 'layer' ? app.selection.layerId : null)
  const canFetch = $derived(!!app.project && !app.status?.offline)

  function select(l: LayerNode) {
    app.selection = { kind: 'layer', layerId: l.id }
  }

  function toggle(l: LayerNode) {
    if (l.user) void patchUserLayer(l.user.id, { visible: l.visible })
  }

  function setOpacity(l: LayerNode) {
    if (l.user) void patchUserLayer(l.user.id, { opacity: l.opacity })
  }

  function move(g: GroupNode, l: LayerNode, d: -1 | 1) {
    moveLayer(l.id, d)
    if (g.dynamic) void persistUserOrder(g.id)
  }

  const count = (g: GroupNode) => g.children.length
</script>

<section class="panel">
  <header>Layers</header>
  <ul class="groups">
    {#each tree as g, gi (g.id)}
      <li class="group" class:hidden={!g.visible}>
        <div class="grow">
          <button class="caret" onclick={() => (g.collapsed = !g.collapsed)} aria-label={g.collapsed ? 'Expand' : 'Collapse'}>
            {g.collapsed ? '▸' : '▾'}
          </button>
          <input type="checkbox" bind:checked={g.visible} title="Show or hide the whole group" />
          <button class="gname" onclick={() => (g.collapsed = !g.collapsed)}>
            {g.name}{#if g.dynamic}<small> {count(g)}</small>{/if}
          </button>
          <button class="icon" onclick={() => moveGroup(g.id, -1)} disabled={gi === 0} title="Move group up">▲</button>
          <button class="icon" onclick={() => moveGroup(g.id, 1)} disabled={gi === tree.length - 1} title="Move group down">▼</button>
        </div>
        {#if !g.collapsed}
          <ul class="layers">
            {#if g.dynamic && g.children.length === 0}
              <li class="placeholder">{({ drawn: 'Draw with Point, Line or Area', imported: 'Use Import… to add a file',
                aoi: 'Use + Add AoI (bottom left of the map), or select a drawn area → Properties → Role: area of interest', asset: 'Select a drawn feature → Properties → Role: important asset', launch: 'Use + Launch site in the Simulate panel, or select a drawn point → Properties → Role: drone launch site' })[g.dynamic]}</li>
            {/if}
            {#each g.children as l, i (l.id)}
              <li class:selected={selectedId === l.id} class={l.status}>
                <div class="row">
                  <input type="checkbox" bind:checked={l.visible} onchange={() => toggle(l)} title={l.visible ? 'Hide layer' : 'Show layer'} />
                  <button class="name" onclick={() => select(l)}>
                    <span>{l.name}</span>
                    {#if l.note}<small title={l.note}>{l.note}</small>{/if}
                  </button>
                  {#if l.source}
                    <button class="icon" disabled={!canFetch || l.status === 'loading'} onclick={() => refreshLayer(l.source!)}
                      title="Fetch again from the source">⟳</button>
                  {/if}
                  <button class="icon" onclick={() => move(g, l, -1)} disabled={i === 0} title="Move up">▲</button>
                  <button class="icon" onclick={() => move(g, l, 1)} disabled={i === g.children.length - 1} title="Move down">▼</button>
                </div>
                {#if l.status === 'loading'}
                  <div class="bar"><div style:width={l.progress != null ? `${Math.round(l.progress * 100)}%` : '30%'}
                    class:indeterminate={l.progress == null}></div></div>
                {/if}
                {#if l.id === 'elevation' && l.visible && app.summary?.dem_range}
                  {@const [lo, hi] = app.summary.dem_range}
                  <div class="legend" title="Surface height above the EGM2008 geoid (GLO-30 DSM)">
                    <div class="ramp" style:background={ramp}></div>
                    <div class="labels"><span>{lo.toFixed(0)} m</span><span>{((lo + hi) / 2).toFixed(0)} m</span><span>{hi.toFixed(0)} m</span></div>
                    {#if app.view3d && app.exaggeration !== 1}<div class="note">3D heights shown ×{app.exaggeration.toFixed(1)}</div>{/if}
                  </div>
                {/if}
                {#if selectedId === l.id}
                  <label class="opacity">
                    Opacity
                    <input type="range" min="0" max="1" step="0.05" bind:value={l.opacity} onchange={() => setOpacity(l)} />
                    <span>{Math.round(l.opacity * 100)} %</span>
                  </label>
                {/if}
              </li>
            {/each}
            {#if g.id === 'g-power' && g.visible}
              <li class="legend power">
                {#each POWER_LEGEND as [c, label] (label)}<span><i style:background={c}></i>{label}</span>{/each}
              </li>
            {/if}
          </ul>
        {/if}
      </li>
    {/each}
  </ul>
</section>

<style>
  ul { list-style: none; margin: 0; padding: 0; }
  .group { border-bottom: 1px solid var(--border); }
  .group.hidden .gname, .group.hidden .name span { color: var(--muted); }
  .grow { display: flex; align-items: center; gap: 4px; padding: 4px 6px; background: #26282c; }
  .caret { background: none; border: 0; color: var(--muted); cursor: pointer; width: 14px; padding: 0; font-size: 11px; }
  .gname { flex: 1; text-align: left; background: none; border: 0; color: var(--text); font: inherit; font-weight: 600; cursor: pointer; padding: 2px 0; }
  .gname small { color: var(--muted); font-weight: normal; }
  .layers > li { border-top: 1px solid #303237; }
  .layers > li.selected { background: var(--selected); }
  li.placeholder { color: var(--muted); font-size: 11px; padding: 4px 8px 6px 30px; }
  li.empty .name span, li.offline .name span { color: var(--muted); }
  li.failed small { color: #ff6b6b; }
  li.loading small { color: var(--accent); }
  .row { display: flex; align-items: center; gap: 4px; padding: 3px 6px 3px 22px; }
  .name { flex: 1; min-width: 0; display: flex; flex-direction: column; align-items: flex-start; gap: 1px;
    background: none; border: 0; color: inherit; text-align: left; padding: 2px 0; cursor: pointer; font: inherit; }
  .name span { max-width: 100%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .name small { color: var(--muted); font-size: 11px; max-width: 100%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .icon { background: none; border: 0; color: var(--muted); cursor: pointer; font-size: 10px; padding: 2px 3px; }
  .icon:disabled { opacity: 0.3; cursor: default; }
  .icon:not(:disabled):hover { color: var(--text); }
  .bar { height: 3px; margin: 0 8px 4px 44px; background: var(--border); border-radius: 2px; overflow: hidden; }
  .bar div { height: 100%; background: var(--accent); transition: width 0.3s; }
  .bar .indeterminate { animation: slide 1.2s ease-in-out infinite; }
  @keyframes slide { from { margin-left: -30%; } to { margin-left: 100%; } }
  .legend { padding: 0 8px 6px 44px; font-size: 11px; color: var(--muted); }
  .legend.power { display: flex; flex-wrap: wrap; gap: 2px 10px; padding-top: 4px; }
  .legend.power i { display: inline-block; width: 10px; height: 4px; margin-right: 4px; vertical-align: middle; border-radius: 1px; }
  .ramp { height: 8px; border-radius: 2px; border: 1px solid var(--border); }
  .labels { display: flex; justify-content: space-between; font-variant-numeric: tabular-nums; }
  .note { color: var(--accent); }
  .opacity { display: flex; align-items: center; gap: 6px; padding: 2px 8px 6px 44px; color: var(--muted); font-size: 12px; }
  .opacity input { flex: 1; }
  .opacity span { width: 3.2em; text-align: right; font-variant-numeric: tabular-nums; }
</style>
