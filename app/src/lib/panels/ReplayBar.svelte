<script lang="ts">
  // Replay of a recorded simulation trial, read from the store (VIEW-005, VIEW-007): play, pause,
  // step, speed, a time scrubber and the event log up to the current time.
  import { sim, simTracks } from '../stores/sim.svelte'

  const STEP_MS = 500
  const visible = $derived(!!sim.selected && simTracks().size > 0)
  const past = $derived(sim.events.filter((e) => e.t_ms <= sim.t_ms))
  let log = $state<HTMLDivElement>()

  // Advance the clock while playing.
  $effect(() => {
    if (!sim.playing) return
    let last = performance.now()
    let frame = requestAnimationFrame(function tick(now) {
      sim.t_ms = Math.min(sim.end_ms, sim.t_ms + (now - last) * sim.speed)
      last = now
      if (sim.t_ms >= sim.end_ms) sim.playing = false
      else frame = requestAnimationFrame(tick)
    })
    return () => cancelAnimationFrame(frame)
  })

  // Keep the newest event in view.
  $effect(() => {
    void past.length
    if (log) log.scrollTop = log.scrollHeight
  })

  function play() {
    if (sim.t_ms >= sim.end_ms) sim.t_ms = 0
    sim.playing = !sim.playing
  }
  function step(dir: number) {
    sim.playing = false
    sim.t_ms = Math.max(0, Math.min(sim.end_ms, (Math.round(sim.t_ms / STEP_MS) + dir) * STEP_MS))
  }
  const clock = (ms: number) => {
    const s = Math.floor(ms / 1000)
    return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`
  }
  const KIND: Record<string, string> = {
    launch: 'launched', link_down: 'link down', link_up: 'link up', failsafe: 'failsafe', resumed: 'resumed', inertial: 'GNSS lost: inertial', evade: 'evading jamming',
    gnss_restored: 'GNSS back', leaked: 'REACHED THE ASSET', crashed: 'crashed', landed: 'landed', returned: 'returned home', exhausted: 'out of endurance',
  }
</script>

{#if visible}
  <div class="replay">
    <div class="controls">
      <button onclick={() => step(-1)} title="Back one RF step">⏮</button>
      <button class="play" onclick={play} title={sim.playing ? 'Pause' : 'Play'}>{sim.playing ? '⏸' : '▶'}</button>
      <button onclick={() => step(1)} title="Forward one RF step">⏭</button>
      <select bind:value={sim.speed} title="Playback speed">
        {#each [1, 4, 16, 64] as s (s)}<option value={s}>{s}×</option>{/each}
      </select>
      <input type="range" min="0" max={sim.end_ms} step={STEP_MS} bind:value={sim.t_ms} oninput={() => (sim.playing = false)} aria-label="Simulated time" />
      <span class="time">{clock(sim.t_ms)} / {clock(sim.end_ms)}</span>
      <span class="legend">
        <i style:background="#30d158"></i>flying <i style:background="#bf5af2"></i>link down <i style:background="#ff9500"></i>autonomous
        <i style:background="#ffd400"></i>hover/return <i style:background="#8e8e93"></i>down <i style:background="#ff3b30"></i>leaked
      </span>
    </div>
    <div class="log" bind:this={log}>
      {#each past as e, i (i)}
        <div class:bad={e.kind === 'leaked'} class:good={e.kind === 'crashed' || e.kind === 'landed' || e.kind === 'returned'}>
          <span class="t">{clock(e.t_ms)}</span> #{e.drone + 1} {KIND[e.kind] ?? e.kind}{e.detail ? `: ${e.detail}` : ''}
        </div>
      {/each}
    </div>
  </div>
{/if}

<style>
  .replay {
    position: absolute; left: 330px; right: 10px; bottom: 10px; z-index: 2; max-width: 760px;
    background: var(--panel, rgb(20 22 26 / 0.92)); border: 1px solid var(--border); border-radius: 6px; padding: 6px 8px;
  }
  .controls { display: flex; align-items: center; gap: 6px; flex-wrap: wrap; }
  .controls button { padding: 1px 8px; }
  .controls input[type='range'] { flex: 1; min-width: 160px; }
  .time { font-variant-numeric: tabular-nums; color: var(--muted); }
  .legend { width: 100%; color: var(--muted); font-size: 0.85em; }
  .legend i { display: inline-block; width: 8px; height: 8px; border-radius: 50%; margin: 0 3px 0 8px; }
  .log { max-height: 84px; overflow: auto; margin-top: 4px; font-size: 0.88em; }
  .t { color: var(--muted); font-variant-numeric: tabular-nums; }
  .bad { color: #ff6b6b; }
  .good { color: #6ee7a0; }
</style>
