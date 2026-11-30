<script lang="ts">
  import Dialog from './Dialog.svelte'
  import { app } from '../stores/app.svelte'
  import { listProjects } from '../ipc'
  import { setProject } from '../project.svelte'

  const projects = listProjects()

  function open(p: Awaited<typeof projects>[number]) {
    app.dialog = null
    setProject(p)
  }
</script>

<Dialog title="Open project" onclose={() => (app.dialog = null)}>
  {#await projects}
    <p>Loading…</p>
  {:then list}
    {#if list.length === 0}
      <p class="hint">No projects yet. Create one with <b>New site</b>.</p>
    {:else}
      <ul>
        {#each list as p (p.id)}
          <li>
            <button onclick={() => open(p)} class:current={app.project?.id === p.id}>
              <span class="name">{p.name}</span>
              <span class="meta">{p.center.lat.toFixed(4)}°, {p.center.lon.toFixed(4)}° · {p.width_km.toFixed(1)} × {p.height_km.toFixed(1)} km · {p.created_at.slice(0, 10)}</span>
            </button>
          </li>
        {/each}
      </ul>
    {/if}
  {:catch err}
    <p class="err">{String(err)}</p>
  {/await}
</Dialog>

<style>
  ul { list-style: none; margin: 0; padding: 0; max-height: 50vh; overflow: auto; }
  li button { width: 100%; display: flex; flex-direction: column; align-items: flex-start; gap: 2px; padding: 6px 8px;
    background: none; border: 0; border-bottom: 1px solid var(--border); color: inherit; cursor: pointer; text-align: left; border-radius: 0; }
  li button:hover, li button.current { background: var(--selected); }
  .meta { color: var(--muted); font-size: 12px; }
  .hint { color: var(--muted); }
  .err { color: #ff6b6b; }
</style>
