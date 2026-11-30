<script lang="ts">
  import type { Snippet } from 'svelte'

  let { title, onclose, children }: { title: string; onclose: () => void; children: Snippet } = $props()
</script>

<svelte:window onkeydown={(e) => e.key === 'Escape' && onclose()} />

<div class="backdrop" role="presentation" onclick={(e) => e.target === e.currentTarget && onclose()}>
  <div class="dialog" role="dialog" aria-modal="true" aria-label={title}>
    <header>{title}<button class="close" onclick={onclose} aria-label="Close">✕</button></header>
    <div class="content">{@render children()}</div>
  </div>
</div>

<style>
  .backdrop { position: fixed; inset: 0; background: rgb(0 0 0 / 0.45); display: grid; place-items: center; z-index: 10; }
  .dialog { background: var(--panel); border: 1px solid var(--border); border-radius: 6px; min-width: 380px; max-width: 90vw; box-shadow: 0 10px 30px rgb(0 0 0 / 0.4); }
  header { display: flex; justify-content: space-between; align-items: center; padding: 8px 12px; border-bottom: 1px solid var(--border); font-weight: 600; }
  .close { background: none; border: 0; color: var(--muted); cursor: pointer; }
  .content { padding: 12px; }
</style>
