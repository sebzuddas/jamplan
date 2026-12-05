<script lang="ts">
  // Outcome of an import or export, over the map. Successes fade after a few seconds; failures stay
  // until dismissed, so a failed export is never missed.
  import { app } from './stores/app.svelte'

  $effect(() => {
    const t = app.toast
    if (!t || !t.ok) return
    const id = setTimeout(() => {
      if (app.toast?.at === t.at) app.toast = null
    }, 8000)
    return () => clearTimeout(id)
  })
</script>

{#if app.toast}
  <div class="toast" class:bad={!app.toast.ok} role={app.toast.ok ? 'status' : 'alert'}>
    <span>{app.toast.text}</span>
    <button onclick={() => (app.toast = null)} title="Dismiss">×</button>
  </div>
{/if}

<style>
  .toast { position: absolute; top: 10px; left: 50%; transform: translateX(-50%); z-index: 40; max-width: min(720px, 80%);
    display: flex; align-items: flex-start; gap: 10px; padding: 8px 10px 8px 12px; border-radius: 6px;
    background: var(--panel); border: 1px solid #6cc070; box-shadow: 0 6px 20px rgba(0, 0, 0, 0.35); font-size: 13px; word-break: break-all; }
  .toast.bad { border-color: #ff6b6b; }
  .toast.bad span { color: #ff6b6b; }
  button { border: 0; background: none; padding: 0 2px; font-size: 16px; line-height: 1; color: var(--muted); }
</style>
