<script lang="ts">
  import { Map as MlMap, NavigationControl, ScaleControl, type RasterTileSource, type VectorTileSource } from 'maplibre-gl'
  import 'maplibre-gl/dist/maplibre-gl.css'
  import { onMount, untrack } from 'svelte'
  import { app } from '../stores/app.svelte'
  import { tree, layerById } from '../stores/layers.svelte'
  import { extentChanged, reloads } from '../project.svelte'
  import { elevationAt, setSiteExtent } from '../ipc'
  import { enableSiteEdit, siteGeoJson } from './siteEdit'
  import type { GeoJSONSource } from 'maplibre-gl'
  import { CLICKABLE, SKETCH_LAYERS, partsFor, buildStyle, elevationRamp, extrusionHeight, panelIdOf } from './bindings'
  import { enableDrawing } from './draw'
  import { NodeLabels, enableNodeDrag, nodesGeoJson } from './nodes'
  import { assets, computeBand, dragPreview, placeNode, relocateNode, updatePreview } from '../stores/assets.svelte'
  import { coverageAt } from '../ipc'
  import { BLANK_PNG, corners } from './bindings'
  import type { ImageSource } from 'maplibre-gl'
  import { addAoi, addFeature, addLaunchSite, features, featuresGeoJson, zoneOf } from '../stores/features.svelte'
  import { registerProtocol, tileUrl } from './protocol'
  import { cancelEdit, setEditor, setMap, startEdit, zoomToProject } from './controller'
  import { enableVertexEdit } from './vertexEdit'
  import { moveSite, shownLayout, sitesEditable } from '../stores/opt.svelte'
  import { enableSiteDrag, sitesGeoJson } from './optSites'
  import { droneAt, sim, simTracks } from '../stores/sim.svelte'
  import type { LineString, Point, Polygon } from 'geojson'
  import { section, setSectionLine } from '../stores/section.svelte'

  let container: HTMLDivElement
  let drawing: ReturnType<typeof enableDrawing> | null = null
  let labels: NodeLabels | null = null

  // Coverage under the cursor: one request in flight, latest wins.
  let covBusy = false
  async function queryCoverage(lon: number, lat: number) {
    const p = app.project
    const key = assets.activeBand
    if (!p || !key || !assets.bands[key]?.result || covBusy) return void (app.coverage = null)
    covBusy = true
    try { app.coverage = await coverageAt(p.id, key, lon, lat) } catch { app.coverage = null } finally { covBusy = false }
  }
  let map = $state<MlMap | null>(null)
  /** Bumped after every style (re)load so dependent effects re-apply. */
  let styleRev = $state(0)
  /** The style accepts addSource/addLayer (true from style.load until the next setStyle). */
  let styleReady = false

  // Elevation under the cursor: at most one request in flight, latest position wins.
  let elevBusy = false
  let elevNext: { lon: number; lat: number } | null = null
  async function queryElevation(lon: number, lat: number) {
    const p = app.project
    if (!p || !app.summary?.dem) return
    if (elevBusy) return void (elevNext = { lon, lat })
    elevBusy = true
    try {
      app.elevation = await elevationAt(p.id, lon, lat)
    } catch {
      app.elevation = null
    } finally {
      elevBusy = false
      const n = elevNext
      elevNext = null
      if (n) queryElevation(n.lon, n.lat)
    }
  }

  function flattenProps(layerId: string | undefined, props: Record<string, unknown>) {
    const out: Record<string, unknown> = {}
    let name = ''
    if (typeof props.tags === 'string') {
      try { name = JSON.parse(props.tags).name ?? '' } catch { /* keep empty */ }
    }
    const osm = typeof props.fid === 'number'
      ? { id: props.fid, layerId: layerId ?? '', height_m: typeof props.height_m === 'number' ? props.height_m : null,
          height_estimated: !!props.height_estimated, edited: !!props.edited, name }
      : undefined
    for (const [k, v] of Object.entries(props)) {
      if (k === 'fid' || k === 'edited') continue
      if (k === 'tags' && typeof v === 'string') {
        try {
          for (const [tk, tv] of Object.entries(JSON.parse(v))) out[`tag: ${tk}`] = tv
        } catch { out.tags = v }
      } else if (k === 'height_m' && typeof v === 'number') {
        out['height (m)'] = v.toFixed(1) + (props.height_estimated ? ' (estimated)' : ' (tagged)')
      } else if (k !== 'height_estimated') out[k] = v
    }
    return { kind: 'feature' as const, layerId: layerId ?? 'unknown', properties: out, osm }
  }

  onMount(() => {
    registerProtocol()
    const m = new MlMap({
      container,
      style: buildStyle(null),
      center: [0, 20],
      zoom: 1.5,
      maxPitch: 75,
      attributionControl: { compact: true },
    })
    m.addControl(new NavigationControl({ visualizePitch: true }), 'top-right')
    m.addControl(new ScaleControl({ unit: 'metric' }), 'bottom-right')

    m.on('style.load', () => {
      styleReady = true
      styleRev++
    })
    m.on('mousemove', (e) => {
      app.cursor = { lon: e.lngLat.lng, lat: e.lngLat.lat }
      queryElevation(e.lngLat.lng, e.lngLat.lat)
      queryCoverage(e.lngLat.lng, e.lngLat.lat)
      if (app.tool === 'node') void updatePreview(e.lngLat.lng, e.lngLat.lat)
    })
    m.on('mouseout', () => ((app.cursor = null), (app.elevation = null)))
    m.on('zoom', () => (app.zoom = m.getZoom()))
    m.on('moveend', () => {
      const on = !!m.getTerrain()
      const h = on ? m.queryTerrainElevation(m.getCenter()) : null
      app.terrain = app.view3d ? { on, centre_m: h ?? null } : null
    })
    m.on('click', (e) => {
      if (app.editing) return // clicks belong to the vertex editor
      if (app.tool === 'node') return void placeNode(e.lngLat.lng, e.lngLat.lat)
      if (app.tool !== 'select') return // drawing tools handle clicks
      const present = CLICKABLE.filter((id) => m.getLayer(id) && m.getLayoutProperty(id, 'visibility') !== 'none')
      const hit = m.queryRenderedFeatures(e.point, { layers: present })[0]
      if (hit?.layer.id === 'rf-node') return void ((assets.openNode = String(hit.properties.id)), (app.selection = { kind: 'none' }))
      if (hit && /^(drawn|imported|aoi|asset|launch)-/.test(hit.layer.id)) app.selection = { kind: 'drawn', id: String(hit.properties.id) }
      else app.selection = hit ? flattenProps(panelIdOf(hit.layer.id), { ...hit.properties }) : { kind: 'none' }
    })
    drawing = enableDrawing(m, {
      tool: () => app.tool,
      onFinish: (kind, geometry) => {
        if (app.drawingAoi && kind === 'area') {
          app.drawingAoi = false
          app.tool = 'select'
          void addAoi(geometry as Polygon)
        } else if (app.drawingSection && kind === 'line') {
          app.drawingSection = false
          app.tool = 'select'
          setSectionLine((geometry as LineString).coordinates)
        } else if (app.drawingLaunch && kind === 'point') {
          app.drawingLaunch = false
          app.tool = 'select'
          void addLaunchSite(geometry as Point)
        } else void addFeature(kind, geometry)
      },
      onSketch: (s) => { app.sketch = s },
    })
    const editor = enableVertexEdit(m, (msg) => { app.notice = msg })
    setEditor(editor)
    // Double-click a mission area (or its keep-out zone) to reshape it.
    m.on('dblclick', (e) => {
      // A double-click that just finished a sketch (the drawing tool prevented its default) is not an edit.
      if (e.defaultPrevented || app.tool !== 'select' || app.view3d || app.editing) return
      const ids = ['aoi-area', 'asset-area', 'keepout-fill'].filter((id) => m.getLayer(id) && m.getLayoutProperty(id, 'visibility') !== 'none')
      const hits = m.queryRenderedFeatures(e.point, { layers: ids })
      const area = hits.find((h) => h.layer.id !== 'keepout-fill' && h.geometry.type === 'Polygon')
      const zone = hits.find((h) => h.layer.id === 'keepout-fill')
      const f = features.list.find((x) => x.id === String(area ? area.properties.id : zone?.properties.feature_id))
      if (!f) return
      e.preventDefault() // no double-click zoom
      if (area && f.geometry.type === 'Polygon') return startEdit({ kind: 'area', featureId: f.id, label: `${f.name} area` }, f.geometry)
      const g = zoneOf(f.id)
      if (g) startEdit({ kind: 'keepout', featureId: f.id, label: `${f.name} keep-out` }, g)
    })
    for (const id of CLICKABLE) {
      m.on('mouseenter', id, () => app.tool === 'select' && (m.getCanvas().style.cursor = 'pointer'))
      m.on('mouseleave', id, () => app.tool === 'select' && (m.getCanvas().style.cursor = ''))
    }
    labels = new NodeLabels(m)
    const stopNodeDrag = enableNodeDrag(m, () => app.tool === 'select' && !app.view3d, () => assets.nodes,
      (id, lon, lat) => void relocateNode(id, lon, lat), (id) => { assets.openNode = id },
      (id, lon, lat) => dragPreview(id, lon, lat))
    const stopSiteDrag = enableSiteDrag(m, () => app.tool === 'select' && !app.view3d && sitesEditable(), shownLayout,
      (i, lon, lat) => void moveSite(i, lon, lat))
    const stopEdit = enableSiteEdit(
      m,
      () => (app.view3d || app.tool !== 'select' ? null : app.project),
      async (b) => {
        const p = app.project
        if (!p) return
        try {
          await extentChanged(await setSiteExtent(p.id, b))
        } catch (err) {
          console.warn(`extent rejected: ${err}`)
          ;(m.getSource('site') as GeoJSONSource | undefined)?.setData(siteGeoJson(p))
        }
      },
      (km) => { app.dragSizeKm = km },
    )
    m.on('load', () => {
      setMap(m)
      map = m
      app.zoom = m.getZoom()
    })
    return () => {
      editor.stop()
      setEditor(null)
      stopNodeDrag()
      stopSiteDrag()
      labels?.clear()
      drawing?.stop()
      stopEdit()
      setMap(null)
      m.remove()
    }
  })

  // Project opened or resized: rebuild the style. A different project is framed; a resize of
  // the same one keeps the camera (only sources whose bounds changed are re-created).
  let shownId: string | null = null
  $effect(() => {
    const p = app.project
    if (!map) return
    untrack(() => {
      const same = !!p && p.id === shownId
      shownId = p?.id ?? null
      if (!same) map!.setTerrain(null)
      if (!same) styleReady = false
      map!.setStyle(buildStyle(p), { diff: same })
      if (same) styleRev++ // a diffed style emits no style.load
      else if (p) zoomToProject(p)
    })
  })

  // A fetch finished: reload that layer's tiles.
  $effect(() => {
    const r = { dem: reloads.dem, osm: reloads.osm, imagery: reloads.imagery }
    const p = app.project
    if (!map || !p) return
    untrack(() => {
      const reset = (src: string, layer: string) => (map!.getSource(src) as RasterTileSource | VectorTileSource | undefined)?.setTiles([tileUrl(layer, p.id)])
      if (r.dem) (reset('dem', 'dem'), reset('dem-hs', 'dem'), reset('hillshade', 'hillshade'))
      if (r.osm) reset('osm', 'vector')
      if (r.imagery) reset('imagery', 'imagery')
    })
  })

  // Apply the layer tree: visibility (layer and group), opacity and order. Top of the tree is
  // drawn on top, so style layers are moved to the top bottom-first.
  $effect(() => {
    void styleRev
    if (!map) return
    const mode = app.view3d ? '3d' : '2d'
    const apply = (key: string, visible: boolean, opacity: number) => {
      for (const part of partsFor(key)) {
        if (!map!.getLayer(part.id)) continue
        const show = visible && (!part.only || part.only === mode)
        map!.setLayoutProperty(part.id, 'visibility', show ? 'visible' : 'none')
        // User groups carry per-layer opacity in their data; their base paint stays as styled.
        if (!key.startsWith('g-')) map!.setPaintProperty(part.id, part.opacityProp, part.baseOpacity * opacity)
        map!.moveLayer(part.id)
      }
    }
    for (const g of [...tree].reverse()) {
      if (g.dynamic) apply(g.id, g.visible, 1)
      else for (const l of [...g.children].reverse()) apply(l.id, g.visible && l.visible, l.opacity)
    }
    for (const id of SKETCH_LAYERS) if (map.getLayer(id)) map.moveLayer(id)
  })

  // User features (drawn and imported), with layer visibility/opacity/order and the selection.
  $effect(() => {
    void styleRev
    void features.list.length
    const data = featuresGeoJson(app.selection.kind === 'drawn' ? app.selection.id : null)
    ;(map?.getSource('user-features') as GeoJSONSource | undefined)?.setData(data)
  })

  // Cross-section line, its end labels and the height being shown.
  $effect(() => {
    void styleRev
    const l = section.line
    ;(map?.getSource('section-line') as GeoJSONSource | undefined)?.setData({
      type: 'FeatureCollection',
      features: l ? [
        { type: 'Feature', geometry: { type: 'LineString', coordinates: l.map((p) => [p.lon, p.lat]) }, properties: { part: 'line' } },
        ...l.map((p, i) => ({ type: 'Feature' as const, geometry: { type: 'Point' as const, coordinates: [p.lon, p.lat] }, properties: { part: 'end', label: i ? 'B' : 'A' } })),
      ] : [],
    })
  })

  // Keep-out zones (mission buffers).
  $effect(() => {
    void styleRev
    ;(map?.getSource('keepout') as GeoJSONSource | undefined)?.setData(features.keepout)
  })

  // Optimised layout: the running optimiser's best so far, or the selected run's best.
  $effect(() => {
    void styleRev
    ;(map?.getSource('opt-layout') as GeoJSONSource | undefined)?.setData(sitesGeoJson(shownLayout()))
  })

  // Simulation replay: tracks and operators of the replayed trial, drones at the replay time.
  $effect(() => {
    void styleRev
    const tracks = simTracks()
    const run = sim.runs.find((r) => r.id === sim.selected)
    const drones = run?.result?.trials.find((t) => t.index === sim.trial)?.drones ?? []
    ;(map?.getSource('sim-tracks') as GeoJSONSource | undefined)?.setData({
      type: 'FeatureCollection',
      features: [
        ...[...tracks.values()].filter((l) => l.length > 1).map((l) => ({
          type: 'Feature' as const, geometry: { type: 'LineString' as const, coordinates: l.map((s) => [s.lon, s.lat]) }, properties: { part: 'track' },
        })),
        ...(tracks.size ? drones : []).map((d) => ({
          type: 'Feature' as const, geometry: { type: 'Point' as const, coordinates: [d.launch.lon, d.launch.lat] }, properties: { part: 'operator' },
        })),
      ],
    })
  })
  $effect(() => {
    void styleRev
    const t = sim.t_ms
    const features = []
    for (const [drone, list] of simTracks()) {
      const s = droneAt(list, t)
      if (!s) continue
      const down = s.links.some((l) => !l.up)
      const state = s.mode === 'flying' ? (down ? 'jammed' : 'flying')
        : s.mode === 'hover' || s.mode === 'returning' || s.mode === 'landing' ? 'holding'
        : s.mode === 'autonomous' || s.mode === 'leaked' ? s.mode : 'down'
      features.push({
        type: 'Feature' as const, geometry: { type: 'Point' as const, coordinates: [s.lon, s.lat] },
        properties: { drone: drone + 1, state, inertial: s.inertial },
      })
    }
    ;(map?.getSource('sim-drones') as GeoJSONSource | undefined)?.setData({ type: 'FeatureCollection', features })
  })

  // RF nodes and their labels.
  $effect(() => {
    void styleRev
    const data = nodesGeoJson(assets.nodes, assets.openNode)
    ;(map?.getSource('rf-nodes') as GeoJSONSource | undefined)?.setData(data)
    const l = layerById('rf-nodes')
    labels?.sync(assets.nodes, !!l?.visible && !!tree.find((g) => g.id === 'g-rf')?.visible)
  })

  // Generated coverage rasters: one image source and raster layer per frequency band.
  // They sit just under the RF nodes; the tree effect then orders them by the panel.
  $effect(() => {
    void styleRev
    if (!map || !app.project) return
    if (!styleReady) return // re-runs on style.load
    const g = tree.find((x) => x.id === 'g-rf')
    const keys = (g?.children ?? []).filter((l) => l.id.startsWith('cov:')).map((l) => l.id)
    for (const key of keys) {
      const r = assets.bands[key]?.result
      const url = r && r.project === app.project.id ? `data:image/png;base64,${r.image_png_b64}` : BLANK_PNG
      const coordinates = corners(r?.bounds ?? app.project.bbox)
      const src = map.getSource(`src-${key}`) as ImageSource | undefined
      if (src) src.updateImage({ url, coordinates })
      else {
        map.addSource(`src-${key}`, { type: 'image', url, coordinates })
        map.addLayer({ id: key, type: 'raster', source: `src-${key}`, paint: { 'raster-resampling': 'nearest', 'raster-fade-duration': 0 } },
          map.getLayer('rf-preview') ? 'rf-preview' : undefined)
        styleRev++ // let the tree effect place, show/hide and set opacity of the new layer
      }
    }
    // Drop layers of bands that no longer exist.
    for (const l of map.getStyle().layers ?? []) {
      if (l.id.startsWith('cov:') && !keys.includes(l.id)) {
        map.removeLayer(l.id)
        if (map.getSource(`src-${l.id}`)) map.removeSource(`src-${l.id}`)
      }
    }
  })

  // A band layer switched on in the tree without a result: compute it.
  $effect(() => {
    const g = tree.find((x) => x.id === 'g-rf')
    for (const l of g?.children ?? []) {
      const st = assets.bands[l.id]
      if (l.id.startsWith('cov:') && l.visible && st && !st.result && !st.computing && !st.error) untrack(() => void computeBand(l.id))
    }
  })

  // Placement preview (Quick model footprint under the cursor); cleared when placing stops.
  $effect(() => {
    void styleRev
    const pv = app.tool === 'node' ? assets.preview : null
    const src = map?.getSource('rf-preview') as ImageSource | undefined
    if (!src || !app.project) return
    if (pv) src.updateImage({ url: `data:image/png;base64,${pv.image_png_b64}`, coordinates: corners(pv.bounds) })
    else src.updateImage({ url: BLANK_PNG, coordinates: corners(app.project.bbox) })
  })
  $effect(() => {
    if (app.tool !== 'node') assets.preview = null
  })

  // The vertex editor works in 2D with the Select tool on the open project: stop it otherwise.
  $effect(() => {
    if (app.tool !== 'select' || app.view3d) untrack(() => cancelEdit())
  })
  let editProject: string | undefined
  $effect(() => {
    const id = app.project?.id
    untrack(() => {
      if (id !== editProject) cancelEdit()
      editProject = id
    })
  })

  // Tool changes: drop any unfinished sketch, set the cursor, and stop double-click zooming
  // while a line or area is being drawn (double-click finishes it).
  $effect(() => {
    const tool = app.tool
    if (!map) return
    drawing?.reset()
    map.getCanvas().style.cursor = tool === 'select' ? '' : 'crosshair'
    if (tool === 'line' || tool === 'area') map.doubleClickZoom.disable()
    else map.doubleClickZoom.enable()
  })

  // Vertical exaggeration applies to buildings and vegetation too, so relative heights stay true.
  $effect(() => {
    void styleRev
    const ex = app.view3d ? app.exaggeration : 1
    if (!map) return
    if (map.getLayer('buildings-3d')) map.setPaintProperty('buildings-3d', 'fill-extrusion-height', extrusionHeight(9, ex))
    if (map.getLayer('vegetation-3d')) map.setPaintProperty('vegetation-3d', 'fill-extrusion-height', extrusionHeight(10, ex))
  })

  // Spread the elevation colour ramp over the site's actual height range.
  $effect(() => {
    void styleRev
    const r = app.summary?.dem_range
    if (!map || !r || !map.getLayer('elevation')) return
    map.setPaintProperty('elevation', 'color-relief-color', elevationRamp(r[0], r[1]))
  })

  // 3D terrain from the DEM (VIEW-001).
  $effect(() => {
    void styleRev
    const on = app.view3d && !!app.summary?.dem && layerById('hillshade')?.status === 'ready'
    if (!map || !map.getSource('dem')) return
    map.setTerrain(on ? { source: 'dem', exaggeration: app.exaggeration } : null)
  })
</script>

<div class="map" bind:this={container}></div>

<style>
  .map { position: absolute; inset: 0; }
</style>
