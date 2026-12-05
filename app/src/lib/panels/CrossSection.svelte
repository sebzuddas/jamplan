<script lang="ts">
  // Vertical cross-section ("curtain") along A → B: the active band's product at every height.
  // The slider scrolls a height line through it (no recomputation) and shows that level on the map.
  import { untrack } from 'svelte'
  import { assets, PRODUCT_SHORT } from '../stores/assets.svelte'
  import { closeSection, computeSection, drawSection, section, showLevelOnMap } from '../stores/section.svelte'

  const PAD = { l: 44, r: 8, t: 6, b: 20 }
  const W = 560
  const H = 230

  let canvas = $state<HTMLCanvasElement>()
  let z = $state(0)
  let hover = $state<null | { d: number; z: number; v: number | null; ground: boolean }>(null)
  let showCard = $state(false)

  const r = $derived(section.result)
  const st = $derived(assets.activeBand ? assets.bands[assets.activeBand] : undefined)

  // Recompute when what the curtain depends on changes (not on scrolling).
  $effect(() => {
    void section.line
    void assets.activeBand
    void st?.product
    void assets.nodesRev
    void JSON.stringify(assets.settings.attenuation)
    void assets.settings.threshold_dbm
    void assets.sinrThreshold
    void JSON.stringify(assets.js)
    untrack(() => {
      clearTimeout(timer)
      timer = setTimeout(() => void computeSection(), 250)
    })
  })
  let timer: ReturnType<typeof setTimeout> | undefined

  // A new result: start the slider on the map's level when it is an AMSL slice, else mid-height.
  $effect(() => {
    const res = r
    if (!res) return
    untrack(() => {
      const s = assets.settings
      const target = s.rx_datum === 'amsl' ? s.rx_height_m : (res.z_min_m + res.z_max_m) / 2
      z = snap(target, res)
    })
  })

  function snap(v: number, res = r!) {
    const k = Math.round((v - res.z_min_m) / res.dz_m)
    return res.z_min_m + Math.min(res.ny - 1, Math.max(0, k)) * res.dz_m
  }

  /** Row of a level (row 0 is the top level). */
  const rowOf = (zz: number, res = r!) => res.ny - 1 - Math.round((zz - res.z_min_m) / res.dz_m)

  // Statistics along the chosen level, above ground only.
  const along = $derived.by(() => {
    if (!r) return null
    const row = rowOf(z)
    const vals: number[] = []
    let airborne = 0
    for (let c = 0; c < r.nx; c++) {
      if (z < r.ground_m[c]) continue
      airborne++
      const v = r.values[row * r.nx + c]
      if (v != null) vals.push(v)
    }
    if (!airborne) return { airborne: 0, min: null, max: null, above: 0 }
    return {
      airborne,
      min: vals.length ? Math.min(...vals) : null,
      max: vals.length ? Math.max(...vals) : null,
      above: vals.filter((v) => v >= r.threshold_dbm).length / airborne,
    }
  })

  // Drawing: curtain image, threshold contour, terrain, height line, axes.
  let img: HTMLImageElement | null = null
  $effect(() => {
    const res = r
    if (!res) return
    const i = new Image()
    i.onload = () => {
      img = i
      draw()
    }
    i.src = `data:image/png;base64,${res.image_png_b64}`
  })
  $effect(() => {
    void z
    void assets.settings.rx_datum
    draw()
  })

  function geom(res: NonNullable<typeof r>) {
    const pw = W - PAD.l - PAD.r
    const ph = H - PAD.t - PAD.b
    const top = res.z_max_m + res.dz_m / 2
    const span = res.ny * res.dz_m
    return {
      pw, ph,
      x: (d: number) => PAD.l + (d / res.length_m) * pw,
      y: (zz: number) => PAD.t + ((top - zz) / span) * ph,
      d: (px: number) => ((px - PAD.l) / pw) * res.length_m,
      z: (py: number) => top - ((py - PAD.t) / ph) * span,
    }
  }

  function draw() {
    const res = r
    const ctx = canvas?.getContext('2d')
    if (!res || !ctx) return
    const g = geom(res)
    ctx.clearRect(0, 0, W, H)
    ctx.fillStyle = '#15171a'
    ctx.fillRect(PAD.l, PAD.t, g.pw, g.ph)
    if (img) {
      ctx.imageSmoothingEnabled = false
      ctx.drawImage(img, PAD.l, PAD.t, g.pw, g.ph)
    }
    // Threshold contour: cell edges where the value crosses the threshold.
    const cw = g.pw / res.nx
    const ch = g.ph / res.ny
    const above = (row: number, c: number) => {
      const v = res.values[row * res.nx + c]
      return v == null ? null : v >= res.threshold_dbm
    }
    ctx.strokeStyle = '#ffffff'
    ctx.lineWidth = 1
    ctx.beginPath()
    for (let row = 0; row < res.ny; row++) {
      for (let c = 0; c < res.nx; c++) {
        const a = above(row, c)
        if (a == null) continue
        if (c + 1 < res.nx) {
          const b = above(row, c + 1)
          if (b != null && b !== a) {
            ctx.moveTo(PAD.l + (c + 1) * cw, PAD.t + row * ch)
            ctx.lineTo(PAD.l + (c + 1) * cw, PAD.t + (row + 1) * ch)
          }
        }
        if (row + 1 < res.ny) {
          const b = above(row + 1, c)
          if (b != null && b !== a) {
            ctx.moveTo(PAD.l + c * cw, PAD.t + (row + 1) * ch)
            ctx.lineTo(PAD.l + (c + 1) * cw, PAD.t + (row + 1) * ch)
          }
        }
      }
    }
    ctx.stroke()
    // Terrain (and roofs) under the line.
    ctx.fillStyle = '#3a2f22'
    ctx.strokeStyle = '#c8a46a'
    ctx.beginPath()
    ctx.moveTo(PAD.l, PAD.t + g.ph)
    res.ground_m.forEach((h, c) => ctx.lineTo(g.x(((c + 0.5) / res.nx) * res.length_m), Math.min(PAD.t + g.ph, g.y(h))))
    ctx.lineTo(PAD.l + g.pw, PAD.t + g.ph)
    ctx.closePath()
    ctx.fill()
    ctx.stroke()
    // The chosen level, and the map's receiver surface when it follows the ground (AGL).
    ctx.setLineDash([5, 3])
    ctx.strokeStyle = '#ffd400'
    ctx.lineWidth = 1.5
    ctx.beginPath()
    ctx.moveTo(PAD.l, g.y(z))
    ctx.lineTo(PAD.l + g.pw, g.y(z))
    ctx.stroke()
    if (assets.settings.rx_datum === 'agl') {
      ctx.strokeStyle = '#7fdbff'
      ctx.beginPath()
      res.ground_m.forEach((h, c) => {
        const x = g.x(((c + 0.5) / res.nx) * res.length_m)
        const y = g.y(h + assets.settings.rx_height_m)
        if (c) ctx.lineTo(x, y)
        else ctx.moveTo(x, y)
      })
      ctx.stroke()
    }
    ctx.setLineDash([])
    // Axes.
    ctx.fillStyle = '#9aa0a6'
    ctx.font = '10px system-ui, sans-serif'
    ctx.textAlign = 'right'
    const zStep = niceStep((res.z_max_m - res.z_min_m) / 5)
    for (let t = Math.ceil(res.z_min_m / zStep) * zStep; t <= res.z_max_m; t += zStep) ctx.fillText(`${t} m`, PAD.l - 4, g.y(t) + 3)
    ctx.textAlign = 'center'
    const dStep = niceStep(res.length_m / 6)
    for (let d = 0; d <= res.length_m; d += dStep) ctx.fillText(d >= 1000 ? `${(d / 1000).toFixed(d % 1000 ? 1 : 0)} km` : `${d} m`, g.x(d), H - 6)
    ctx.textAlign = 'left'
    ctx.fillText('A', PAD.l + 2, PAD.t + 11)
    ctx.textAlign = 'right'
    ctx.fillText('B', PAD.l + g.pw - 2, PAD.t + 11)
  }

  function niceStep(x: number) {
    const p = 10 ** Math.floor(Math.log10(Math.max(x, 1e-9)))
    const m = x / p
    return (m < 1.5 ? 1 : m < 3.5 ? 2 : m < 7.5 ? 5 : 10) * p
  }

  function onMove(e: MouseEvent) {
    const res = r
    if (!res || !canvas) return
    const rect = canvas.getBoundingClientRect()
    const g = geom(res)
    const px = ((e.clientX - rect.left) / rect.width) * W
    const py = ((e.clientY - rect.top) / rect.height) * H
    const d = g.d(px)
    const zz = g.z(py)
    if (d < 0 || d > res.length_m || zz < res.z_min_m - res.dz_m / 2 || zz > res.z_max_m + res.dz_m / 2) return void (hover = null)
    const c = Math.min(res.nx - 1, Math.max(0, Math.floor((d / res.length_m) * res.nx)))
    const zs = snap(zz, res)
    hover = { d, z: zs, v: res.values[rowOf(zs, res) * res.nx + c], ground: zs < res.ground_m[c] }
  }

  // Scrolling the height line moves the map's AMSL slice (debounced; cached levels are instant).
  let mapTimer: ReturnType<typeof setTimeout> | undefined
  function onSlide() {
    clearTimeout(mapTimer)
    mapTimer = setTimeout(() => showLevelOnMap(z), 120)
  }

  const fmt = (v: number | null | undefined, unit: string) => (v == null ? '—' : `${v.toFixed(1)} ${unit}`)
</script>

{#if section.line}
  <div class="xs">
    <header>
      <b>Cross-section</b>
      {#if r}<span class="muted">{(r.length_m / 1000).toFixed(2)} km · {st ? PRODUCT_SHORT[st.product] : ''} · {r.nx} × {r.ny} in {r.timing_s.toFixed(2)} s</span>{/if}
      {#if section.computing}<span class="muted">computing…</span>{/if}
      <span class="spacer"></span>
      <button class="small" onclick={drawSection} title="Draw a new line">Redraw</button>
      <button class="small" onclick={closeSection} title="Close the cross-section">✕</button>
    </header>
    {#if section.error}<p class="err">{section.error}</p>{/if}
    {#if r}
      <div class="plot">
        <canvas bind:this={canvas} width={W} height={H} onmousemove={onMove} onmouseleave={() => (hover = null)}></canvas>
        <input class="vslider" type="range" min={r.z_min_m} max={r.z_max_m} step={r.dz_m} bind:value={z} oninput={onSlide}
          title="Scroll the height; the map shows this level as an AMSL slice" />
      </div>
      <div class="readout">
        <span><b>{z} m AMSL</b></span>
        {#if along && along.airborne}
          <span>min {fmt(along.min, r.unit)}</span>
          <span>max {fmt(along.max, r.unit)}</span>
          <span>{(along.above * 100).toFixed(0)} % of the line ≥ {r.threshold_dbm} {r.unit}</span>
        {:else}<span class="muted">below ground along the whole line</span>{/if}
        {#if hover}
          <span class="hov">{(hover.d / 1000).toFixed(2)} km, {hover.z} m: {hover.ground ? 'ground' : fmt(hover.v, r.unit)}</span>
        {/if}
      </div>
      <p class="hint">
        <span class="key yl"></span> level shown on the map
        {#if assets.settings.rx_datum === 'agl'}<span class="key bl"></span> map receiver {assets.settings.rx_height_m} m above ground{/if}
        · white line: threshold · brown: terrain and roofs
        <button class="link" onclick={() => (showCard = !showCard)}>{showCard ? 'hide' : 'model card'}</button>
      </p>
      {#if showCard}
        <table><tbody>{#each r.model_card as [k, v] (k)}<tr><th>{k}</th><td>{v}</td></tr>{/each}</tbody></table>
      {/if}
      {#each r.warnings as w (w)}<p class="warn">{w}</p>{/each}
    {:else if !section.error}
      <p class="muted">computing…</p>
    {/if}
  </div>
{/if}

<style>
  .xs {
    position: absolute; left: 10px; top: 10px; z-index: 3; width: 612px; max-height: calc(100% - 20px); overflow: auto;
    background: var(--panel, rgb(20 22 26 / 0.94)); border: 1px solid var(--border); border-radius: 6px; padding: 6px 8px; font-size: 12px;
  }
  header { display: flex; align-items: center; gap: 8px; margin-bottom: 4px; }
  .spacer { flex: 1; }
  .muted { color: var(--muted); }
  .plot { display: flex; align-items: stretch; gap: 4px; }
  canvas { width: 560px; height: 230px; cursor: crosshair; }
  .vslider { writing-mode: vertical-lr; direction: rtl; width: 22px; height: 204px; margin-top: 6px; }
  .readout { display: flex; flex-wrap: wrap; gap: 4px 12px; margin-top: 4px; font-variant-numeric: tabular-nums; }
  .hov { color: #ffd400; }
  .hint { color: var(--muted); font-size: 11px; margin: 4px 0 0; }
  .key { display: inline-block; width: 14px; height: 0; border-top: 2px dashed; vertical-align: middle; margin: 0 2px 0 6px; }
  .key.yl { color: #ffd400; }
  .key.bl { color: #7fdbff; }
  .err { color: #ff6b6b; margin: 4px 0; }
  .warn { color: #f0b429; font-size: 11px; margin: 2px 0; }
  .link { background: none; border: 0; color: var(--accent); cursor: pointer; padding: 0 4px; font-size: 11px; }
  button.small { font-size: 11px; padding: 1px 6px; }
  table { width: 100%; border-collapse: collapse; font-size: 11px; margin-top: 4px; }
  th, td { text-align: left; padding: 2px 4px; border-bottom: 1px solid var(--border); vertical-align: top; }
  th { color: var(--muted); font-weight: normal; width: 25%; }
</style>
