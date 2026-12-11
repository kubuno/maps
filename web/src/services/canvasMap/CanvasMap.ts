// WebGL-free fallback map: a Canvas 2D implementation of the subset of the
// `maplibregl.Map` API this module uses, so the Maps page stays usable in browsers where
// WebGL is disabled or unavailable.
//
// MapLibre remains the primary engine; `createMap` only builds a `CanvasMap` when
// `new maplibregl.Map` throws. The fallback draws raster tiles (OpenStreetMap when the
// requested style is a vector one) and GeoJSON circle / line / fill / symbol layers over
// Web Mercator, with DOM markers and popups.
//
// MapLike subset implemented here:
//   camera   getZoom getCenter getBounds jumpTo easeTo flyTo fitBounds zoomIn zoomOut project unproject
//   style    setStyle getStyle isStyleLoaded addSource getSource removeSource addLayer getLayer
//            removeLayer setLayoutProperty setPaintProperty addImage hasImage queryRenderedFeatures
//   events   on off once (map events, plus per-layer click / mousemove / mouseenter / mouseleave)
//   misc     getCanvas getContainer resize redraw remove addControl scrollZoom doubleClickZoom
// Accepted as no-ops (they need WebGL): setProjection setSky setTerrain and hillshade /
// fill-extrusion / vector layers. Bearing and pitch are ignored.

import {
  boundsToArray, CanvasBounds, LngLat, latOfY, lngOfX, mercX, mercY, toLngLat, wrapLng,
  type BoundsLike, type LngLatLike,
} from './geo'
import { CanvasGeoJSONSource, rasterSpecFrom, StyleLayer, type LayerSpec, type RasterSourceSpec } from './layers'
import type { Overlay, OverlayHost, Pt } from './overlay'
import { drawRasterLayer, type View } from './raster'
import { TileStore } from './tiles'
import { VectorPainter } from './vector'
import type { EvalCtx } from './expr'

export interface CanvasMapOptions {
  container: HTMLElement | string
  style?: unknown
  center?: LngLatLike
  zoom?: number
  minZoom?: number
  maxZoom?: number
  interactive?: boolean
}

export interface CanvasMapEvent {
  type: string
  target: CanvasMap
  lngLat?: LngLat
  point?: { x: number; y: number }
  originalEvent?: Event
  features?: Array<{ type: 'Feature'; properties: Record<string, unknown>; geometry: unknown; layer: { id: string } }>
  defaultPrevented: boolean
  preventDefault(): void
}

type Listener = (e: CanvasMapEvent) => void
type Source = CanvasGeoJSONSource | RasterSourceSpec | { type: 'unsupported' }
type Features = NonNullable<CanvasMapEvent['features']>

interface LayerListener { type: string; layerId: string; fn: Listener }

interface EaseOptions {
  center?: LngLatLike
  zoom?: number
  duration?: number
  around?: LngLatLike
  /** flyTo: dip out to see both ends of a long trip. */
  fly?: boolean
  [k: string]: unknown
}

interface Anim {
  t0: number; dur: number
  fx: number; fy: number; fz: number
  tx: number; ty: number; tz: number
  dip: number
  fly: boolean
  /** When set, the zoom is applied around this screen point (the centre target is ignored). */
  around: { x: number; y: number } | null
}

const OSM_TILES = 'https://tile.openstreetmap.org/{z}/{x}/{y}.png'
const OSM_ATTRIBUTION = '© OpenStreetMap contributors'
const BASE_ID = '__osm-base'
const DRAWN_TYPES = new Set(['raster', 'background', 'fill', 'line', 'circle', 'symbol'])
const MAX_ZOOM = 22
const CLICK_SLOP = 4
const DBLCLICK_MS = 320

const easeOut = (t: number) => 1 - Math.pow(1 - t, 3)
const easeInOut = (t: number) => (t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2)

function inUi(t: EventTarget | null): boolean {
  return t instanceof Element && t.closest('[data-cm-ui]') !== null
}

export class CanvasMap implements OverlayHost {
  readonly isCanvasFallback = true
  readonly overlayLayer: HTMLDivElement
  private readonly container: HTMLElement
  private readonly canvas: HTMLCanvasElement
  private readonly ctx: CanvasRenderingContext2D
  private readonly store: TileStore
  private readonly painter = new VectorPainter()
  private readonly ro: ResizeObserver | null
  private readonly interactive: boolean
  private readonly minZoomOpt: number
  private readonly maxZoomOpt: number

  // Camera (normalised Mercator centre + zoom) and viewport.
  private cx = 0.5
  private cy = 0.5
  private zoom = 0
  private w = 0
  private h = 0
  private dpr = 1
  private view: View = { cx: 0, cy: 0, world: 1, w: 0, h: 0, zoom: 0, dpr: 1 }
  private ec: EvalCtx = { props: null, geomType: '', zoom: 0 }

  // Style.
  private layers: StyleLayer[] = []
  private sources = new Map<string, Source>()
  private images = new Set<string>()
  private styleReady = false
  private loadFired = false

  // Events.
  private listeners = new Map<string, Listener[]>()
  private layerListeners: LayerListener[] = []
  private hovered = new Set<string>()

  // Frame loop.
  private raf = 0
  private dirty = true
  private resizePending = true
  private removed = false
  private lastTick = 0
  private anim: Anim | null = null
  private wheel: { target: number; x: number; y: number } | null = null
  private inertia: { vx: number; vy: number } | null = null
  private moving = false

  // Gestures.
  private wheelOn = true
  private dblZoomOn = true
  private pointers = new Map<number, Pt>()
  private downAt: Pt | null = null
  private dragged = false
  private pinchDist = 0
  private lastClick = { t: 0, x: 0, y: 0 }
  private vel = { x: 0, y: 0, t: 0 }
  private overlays = new Set<Overlay>()
  private attrib: HTMLAnchorElement
  private attribDirty = true
  private cleanups: Array<() => void> = []

  readonly scrollZoom = { enable: () => { this.wheelOn = true }, disable: () => { this.wheelOn = false } }
  readonly doubleClickZoom = { enable: () => { this.dblZoomOn = true }, disable: () => { this.dblZoomOn = false } }

  constructor(options: CanvasMapOptions) {
    const el = typeof options.container === 'string' ? document.getElementById(options.container) : options.container
    if (!el) throw new Error('CanvasMap: container not found')
    this.container = el
    this.interactive = options.interactive !== false
    this.minZoomOpt = options.minZoom ?? 0
    this.maxZoomOpt = Math.min(MAX_ZOOM, options.maxZoom ?? MAX_ZOOM)

    if (getComputedStyle(el).position === 'static') el.style.position = 'relative'
    el.style.overflow = 'hidden'
    el.style.userSelect = 'none'
    el.style.touchAction = 'none'
    if (this.interactive) el.style.cursor = 'grab'

    this.canvas = document.createElement('canvas')
    this.canvas.style.cssText = 'position:absolute;left:0;top:0;width:100%;height:100%;display:block;outline:none'
    this.canvas.tabIndex = 0
    const ctx = this.canvas.getContext('2d', { alpha: false })
    if (!ctx) throw new Error('CanvasMap: 2D canvas unavailable')
    this.ctx = ctx
    this.overlayLayer = document.createElement('div')
    this.overlayLayer.style.cssText = 'position:absolute;left:0;top:0;width:100%;height:100%;overflow:hidden;pointer-events:none'
    this.attrib = document.createElement('a')
    this.attrib.target = '_blank'
    this.attrib.rel = 'noopener noreferrer'
    this.attrib.setAttribute('data-cm-ui', '')
    this.attrib.style.cssText = 'position:absolute;right:0;bottom:0;pointer-events:auto;background:rgba(255,255,255,.75);color:#333;font:11px/16px "Segoe UI",Arial,sans-serif;padding:0 5px;text-decoration:none;z-index:4'
    this.overlayLayer.appendChild(this.attrib)
    el.append(this.canvas, this.overlayLayer)

    this.store = new TileStore(() => this.requestRender())

    const c = options.center ? toLngLat(options.center) : new LngLat(0, 0)
    this.cx = mercX(c.lng)
    this.cy = mercY(c.lat)
    this.zoom = options.zoom ?? 0
    this.measure()
    this.constrain()

    this.applyStyle(options.style)

    if (this.interactive) this.bindGestures()
    this.ro = typeof ResizeObserver !== 'undefined' ? new ResizeObserver(() => { this.resizePending = true; this.requestRender() }) : null
    this.ro?.observe(el)

    // `styledata` then `load`, asynchronously: callers attach their handlers right after construction.
    queueMicrotask(() => this.finishStyle())
    this.requestRender()
  }

  // ── Style ───────────────────────────────────────────────────────────────────────

  isStyleLoaded(): boolean { return this.styleReady }
  loaded(): boolean { return this.styleReady }

  setStyle(style: unknown): this {
    this.styleReady = false
    this.applyStyle(style)
    queueMicrotask(() => this.finishStyle())
    return this
  }

  private finishStyle(): void {
    if (this.removed) return
    this.styleReady = true
    this.emit('styledata')
    if (!this.loadFired) { this.loadFired = true; this.emit('load') }
    this.requestRender()
  }

  private applyStyle(style: unknown): void {
    this.layers = []
    this.sources.clear()
    this.hovered.clear()
    const spec = style && typeof style === 'object' ? style as { sources?: Record<string, Record<string, unknown>>; layers?: LayerSpec[] } : null
    let hasBase = false
    if (spec) {
      for (const [id, s] of Object.entries(spec.sources ?? {})) this.addSource(id, s)
      for (const l of spec.layers ?? []) {
        if (!DRAWN_TYPES.has(l.type)) continue
        const src = l.source ? this.sources.get(l.source) : undefined
        if (l.type === 'raster' && !(src && 'tiles' in src)) continue
        this.layers.push(new StyleLayer(l))
        if (l.type === 'raster' || l.type === 'background') hasBase = true
      }
    }
    if (!hasBase) {
      // Vector styles cannot be drawn without WebGL: stay on OpenStreetMap raster tiles.
      this.sources.set(BASE_ID, { type: 'raster', tiles: [OSM_TILES], tileSize: 256, minzoom: 0, maxzoom: 19, attribution: OSM_ATTRIBUTION })
      this.layers.unshift(new StyleLayer({ id: BASE_ID, type: 'raster', source: BASE_ID }))
    }
    this.attribDirty = true
    this.requestRender()
  }

  getStyle(): { version: number; sources: Record<string, unknown>; layers: Array<{ id: string; type: string }> } {
    return { version: 8, sources: {}, layers: this.layers.map(l => ({ id: l.id, type: l.type })) }
  }

  addSource(id: string, spec: Record<string, unknown>): this {
    let s: Source = { type: 'unsupported' }
    if (spec.type === 'geojson') s = new CanvasGeoJSONSource(spec.data, () => this.requestRender())
    else if (spec.type === 'raster') s = rasterSpecFrom(spec) ?? s
    this.sources.set(id, s)
    this.attribDirty = true
    return this
  }

  getSource(id: string): Source | undefined { return this.sources.get(id) }

  removeSource(id: string): this {
    this.sources.delete(id)
    this.attribDirty = true
    this.requestRender()
    return this
  }

  addLayer(spec: LayerSpec, beforeId?: string): this {
    const layer = new StyleLayer(spec)
    const old = this.layers.findIndex(l => l.id === spec.id)
    if (old >= 0) this.layers.splice(old, 1)
    const at = beforeId ? this.layers.findIndex(l => l.id === beforeId) : -1
    if (at >= 0) this.layers.splice(at, 0, layer)
    else this.layers.push(layer)
    this.attribDirty = true
    this.requestRender()
    return this
  }

  getLayer(id: string): LayerSpec | undefined { return this.layers.find(l => l.id === id)?.spec }

  removeLayer(id: string): this {
    const i = this.layers.findIndex(l => l.id === id)
    if (i >= 0) { this.layers.splice(i, 1); this.hovered.delete(id); this.attribDirty = true; this.requestRender() }
    return this
  }

  setLayoutProperty(id: string, name: string, value: unknown): this {
    this.layers.find(l => l.id === id)?.setLayout(name, value)
    this.attribDirty = true
    this.requestRender()
    return this
  }

  setPaintProperty(id: string, name: string, value: unknown): this {
    this.layers.find(l => l.id === id)?.setPaint(name, value)
    this.requestRender()
    return this
  }

  addImage(id: string): this { this.images.add(id); return this }
  hasImage(id: string): boolean { return this.images.has(id) }

  // WebGL-only features: accepted and ignored.
  setProjection(): this { return this }
  setSky(): this { return this }
  setTerrain(): this { return this }

  // ── Camera ──────────────────────────────────────────────────────────────────────

  getZoom(): number { return this.zoom }
  getCenter(): LngLat { return new LngLat(wrapLng(lngOfX(this.cx)), latOfY(this.cy)) }
  getCanvas(): HTMLCanvasElement { return this.canvas }
  getContainer(): HTMLElement { return this.container }
  getCanvasContainer(): HTMLElement { return this.container }

  getBounds(): CanvasBounds {
    const W = this.worldSize()
    const dx = this.w / 2 / W, dy = this.h / 2 / W
    return new CanvasBounds(lngOfX(this.cx - dx), latOfY(this.cy + dy), lngOfX(this.cx + dx), latOfY(this.cy - dy))
  }

  project(ll: LngLatLike): Pt {
    const l = toLngLat(ll), W = this.worldSize()
    return { x: (mercX(l.lng) - this.cx) * W + this.w / 2, y: (mercY(l.lat) - this.cy) * W + this.h / 2 }
  }

  unproject(p: [number, number] | Pt): LngLat {
    const x = Array.isArray(p) ? p[0] : p.x, y = Array.isArray(p) ? p[1] : p.y
    const W = this.worldSize()
    return new LngLat(lngOfX(this.cx + (x - this.w / 2) / W), latOfY(this.cy + (y - this.h / 2) / W))
  }

  jumpTo(o: { center?: LngLatLike; zoom?: number }): this {
    this.cancelMotion()
    const z0 = this.zoom
    if (o.center) { const c = toLngLat(o.center); this.cx = mercX(c.lng); this.cy = mercY(c.lat) }
    if (o.zoom !== undefined) this.zoom = o.zoom
    this.constrain()
    this.afterMove(this.zoom !== z0, true)
    this.emit('moveend')
    return this
  }

  easeTo(o: EaseOptions): this {
    const dur = o.duration ?? 500
    if (dur <= 0) return this.jumpTo({ center: o.center, zoom: o.zoom })
    const tz = this.clampZoom(o.zoom ?? this.zoom)
    let tx = this.cx, ty = this.cy
    if (o.center) { const c = toLngLat(o.center); tx = mercX(c.lng); ty = mercY(c.lat) }
    let around: Anim['around'] = null
    if (o.around) around = this.project(o.around)
    let dip = 0
    if (o.fly) {
      // Dip out when the trip is longer than the screen, so the journey is readable.
      const dist = Math.hypot(tx - this.cx, ty - this.cy) * this.worldSize()
      const diag = Math.hypot(this.w, this.h) || 1
      if (dist > diag * 1.2) dip = Math.min(4, Math.log2(dist / diag))
    }
    this.wheel = null; this.inertia = null
    this.anim = { t0: performance.now(), dur, fx: this.cx, fy: this.cy, fz: this.zoom, tx, ty, tz, dip, fly: !!o.fly, around }
    this.beginMove()
    this.requestRender()
    return this
  }

  flyTo(o: EaseOptions): this { return this.easeTo({ duration: 1200, ...o, fly: true }) }

  fitBounds(b: BoundsLike, o: { padding?: number | { top?: number; bottom?: number; left?: number; right?: number }; maxZoom?: number; duration?: number } = {}): this {
    const [w, s, e, n] = boundsToArray(b)
    const pad = typeof o.padding === 'number' ? { top: o.padding, bottom: o.padding, left: o.padding, right: o.padding }
      : { top: o.padding?.top ?? 0, bottom: o.padding?.bottom ?? 0, left: o.padding?.left ?? 0, right: o.padding?.right ?? 0 }
    const x0 = mercX(w), x1 = mercX(e), y0 = mercY(n), y1 = mercY(s)
    const availW = Math.max(1, this.w - pad.left - pad.right), availH = Math.max(1, this.h - pad.top - pad.bottom)
    const spanX = Math.max(1e-9, x1 - x0), spanY = Math.max(1e-9, y1 - y0)
    let z = Math.log2(Math.min(availW / (spanX * 512), availH / (spanY * 512)))
    z = this.clampZoom(Math.min(z, o.maxZoom ?? MAX_ZOOM))
    const W = 512 * 2 ** z
    // A padding that is not symmetric shifts the centre so the box sits in the free area.
    const mx = (x0 + x1) / 2 - (pad.left - pad.right) / 2 / W
    const my = (y0 + y1) / 2 - (pad.top - pad.bottom) / 2 / W
    return this.easeTo({ center: [lngOfX(mx), latOfY(my)], zoom: z, duration: o.duration ?? 500 })
  }

  zoomIn(): this { return this.easeTo({ zoom: this.targetZoom() + 1, duration: 300, around: this.getCenter() }) }
  zoomOut(): this { return this.easeTo({ zoom: this.targetZoom() - 1, duration: 300, around: this.getCenter() }) }

  private targetZoom(): number { return this.anim ? this.anim.tz : this.wheel ? this.wheel.target : this.zoom }

  // ── Events ──────────────────────────────────────────────────────────────────────

  on(type: string, a: string | Listener, b?: Listener): this {
    if (typeof a === 'string') { if (b) this.layerListeners.push({ type, layerId: a, fn: b }) }
    else { const l = this.listeners.get(type) ?? []; l.push(a); this.listeners.set(type, l) }
    return this
  }

  off(type: string, a: string | Listener, b?: Listener): this {
    if (typeof a === 'string') this.layerListeners = this.layerListeners.filter(l => !(l.type === type && l.layerId === a && l.fn === b))
    else this.listeners.set(type, (this.listeners.get(type) ?? []).filter(f => f !== a))
    return this
  }

  once(type: string, a: string | Listener, b?: Listener): this {
    if (typeof a === 'string') {
      const fn = b
      if (!fn) return this
      const wrap: Listener = e => { this.off(type, a, wrap); fn(e) }
      return this.on(type, a, wrap)
    }
    const wrap: Listener = e => { this.off(type, wrap); a(e) }
    return this.on(type, wrap)
  }

  private makeEvent(type: string, extra?: Partial<CanvasMapEvent>): CanvasMapEvent {
    const e: CanvasMapEvent = {
      type, target: this, defaultPrevented: false, ...extra,
      preventDefault() { e.defaultPrevented = true },
    }
    return e
  }

  private emit(type: string, extra?: Partial<CanvasMapEvent>): CanvasMapEvent {
    const e = this.makeEvent(type, extra)
    const l = this.listeners.get(type)
    if (l) for (const fn of [...l]) fn(e)
    return e
  }

  /** Emits a pointer event on the map and on the layers under the pointer. */
  private emitPointer(type: string, ev: Event, x: number, y: number): CanvasMapEvent {
    const extra = { lngLat: this.unproject({ x, y }), point: { x, y }, originalEvent: ev }
    const e = this.emit(type, extra)
    const wanted = this.layerListeners.filter(l => l.type === type)
    if (wanted.length) {
      for (const id of new Set(wanted.map(l => l.layerId))) {
        const feats = this.hitLayer(id, x, y)
        if (!feats.length) continue
        const le = this.makeEvent(type, { ...extra, features: feats })
        for (const l of wanted) if (l.layerId === id) l.fn(le)
      }
    }
    return e
  }

  private hitLayer(id: string, x: number, y: number): Features {
    const layer = this.layers.find(l => l.id === id)
    const src = layer?.spec.source ? this.sources.get(layer.spec.source) : undefined
    if (!layer || !layer.visible || !(src instanceof CanvasGeoJSONSource)) return []
    return this.painter.hit(layer, src.features, this.currentView(), x, y)
      .map(f => ({ type: 'Feature' as const, properties: f.props ?? {}, geometry: f.raw, layer: { id } }))
  }

  queryRenderedFeatures(geometry?: [number, number] | Pt, opts?: { layers?: string[] }): Features {
    let x = this.w / 2, y = this.h / 2
    if (geometry) {
      if (Array.isArray(geometry)) { x = geometry[0]; y = geometry[1] } else { x = geometry.x; y = geometry.y }
    }
    const ids = opts?.layers ?? this.layers.map(l => l.id)
    return ids.flatMap(id => this.hitLayer(id, x, y))
  }

  // ── Controls ────────────────────────────────────────────────────────────────────

  /** Only the navigation (zoom) control exists in the fallback; any control gets zoom buttons. */
  addControl(_control: unknown, position: string = 'top-right'): this {
    if (!this.interactive) return this
    const grp = document.createElement('div')
    grp.setAttribute('data-cm-ui', '')
    const side = position.endsWith('left') ? 'left' : 'right'
    const edge = position.startsWith('bottom') ? 'bottom' : 'top'
    grp.style.cssText = `position:absolute;${side}:10px;${edge}:10px;pointer-events:auto;background:#fff;border-radius:4px;box-shadow:0 0 0 2px rgba(0,0,0,.1);overflow:hidden;z-index:4`
    const mk = (label: string, title: string, fn: () => void, border: boolean) => {
      const b = document.createElement('button')
      b.type = 'button'; b.title = title; b.setAttribute('aria-label', title); b.textContent = label
      b.style.cssText = `display:block;width:29px;height:29px;border:0;${border ? 'border-top:1px solid #ddd;' : ''}background:#fff;color:#333;font:20px/27px Arial,sans-serif;cursor:pointer;padding:0`
      b.addEventListener('click', e => { e.stopPropagation(); fn() })
      return b
    }
    grp.append(mk('+', 'Zoom in', () => this.zoomIn(), false), mk('−', 'Zoom out', () => this.zoomOut(), true))
    this.overlayLayer.appendChild(grp)
    return this
  }

  // ── OverlayHost ─────────────────────────────────────────────────────────────────

  addOverlay(o: Overlay): void { this.overlays.add(o) }
  removeOverlay(o: Overlay): void { this.overlays.delete(o) }

  projectInto(lng: number, lat: number, out: Pt): void {
    const W = this.worldSize()
    let dx = mercX(lng) - this.cx
    dx -= Math.round(dx)   // nearest world copy
    out.x = dx * W + this.w / 2
    out.y = (mercY(lat) - this.cy) * W + this.h / 2
  }

  pointFromClient(clientX: number, clientY: number): Pt {
    const r = this.container.getBoundingClientRect()
    return { x: clientX - r.left, y: clientY - r.top }
  }

  // ── Lifecycle ───────────────────────────────────────────────────────────────────

  resize(): this { this.measure(); this.constrain(); this.emit('resize'); return this }

  redraw(): this { this.render(); this.dirty = false; return this }

  remove(): void {
    if (this.removed) return
    this.removed = true
    if (this.raf) cancelAnimationFrame(this.raf)
    this.ro?.disconnect()
    for (const c of this.cleanups) c()
    this.cleanups = []
    this.store.destroy()
    this.overlays.clear()
    this.listeners.clear()
    this.layerListeners = []
    this.canvas.remove()
    this.overlayLayer.remove()
  }

  // ── Internals: camera ───────────────────────────────────────────────────────────

  private worldSize(): number { return 512 * 2 ** this.zoom }

  private clampZoom(z: number): number {
    const fit = this.h > 0 ? Math.log2(this.h / 512) : -Infinity
    return Math.max(this.minZoomOpt, fit, Math.min(this.maxZoomOpt, z))
  }

  /** Keeps zoom in range and the viewport inside the Mercator square vertically. */
  private constrain(): void {
    this.zoom = this.clampZoom(this.zoom)
    const half = this.h / 2 / this.worldSize()
    this.cy = half >= 0.5 ? 0.5 : Math.max(half, Math.min(1 - half, this.cy))
  }

  private measure(): void {
    this.dpr = Math.min(window.devicePixelRatio || 1, 2)
    this.w = this.container.clientWidth
    this.h = this.container.clientHeight
    const pw = Math.max(1, Math.round(this.w * this.dpr)), ph = Math.max(1, Math.round(this.h * this.dpr))
    if (this.canvas.width !== pw) this.canvas.width = pw
    if (this.canvas.height !== ph) this.canvas.height = ph
    this.resizePending = false
    this.dirty = true
  }

  private currentView(): View {
    const v = this.view
    v.cx = this.cx; v.cy = this.cy; v.world = this.worldSize(); v.w = this.w; v.h = this.h; v.zoom = this.zoom; v.dpr = this.dpr
    return v
  }

  private zoomAround(z: number, x: number, y: number): void {
    const W0 = this.worldSize()
    const mx = this.cx + (x - this.w / 2) / W0, my = this.cy + (y - this.h / 2) / W0
    this.zoom = this.clampZoom(z)
    const W1 = this.worldSize()
    this.cx = mx - (x - this.w / 2) / W1
    this.cy = my - (y - this.h / 2) / W1
    this.constrain()
  }

  private panBy(dx: number, dy: number): void {
    const W = this.worldSize()
    this.cx -= dx / W; this.cy -= dy / W
    this.constrain()
  }

  private cancelMotion(): void { this.anim = null; this.wheel = null; this.inertia = null; this.moving = false }

  private beginMove(): void {
    if (!this.moving) { this.moving = true; this.emit('movestart') }
  }

  private afterMove(zoomChanged: boolean, schedule: boolean): void {
    this.dirty = true
    this.emit('move')
    if (zoomChanged) this.emit('zoom')
    if (schedule) this.requestRender()
  }

  private endMove(): void {
    this.moving = false
    this.emit('moveend')
  }

  // ── Internals: frame loop ───────────────────────────────────────────────────────

  private requestRender(): void {
    this.dirty = true
    if (!this.raf && !this.removed) this.raf = requestAnimationFrame(this.tick)
  }

  private tick = (now: number): void => {
    this.raf = 0
    if (this.removed) return
    const dt = this.lastTick ? Math.min(100, now - this.lastTick) : 16
    this.lastTick = now
    if (this.resizePending) { this.measure(); this.constrain(); this.emit('resize') }
    let busy = false

    if (this.anim) {
      const a = this.anim
      const p = Math.max(0, Math.min(1, (performance.now() - a.t0) / a.dur))
      const e = a.fly ? easeInOut(p) : easeOut(p)
      const z0 = this.zoom
      const z = a.fz + (a.tz - a.fz) * e - a.dip * Math.sin(Math.PI * e)
      if (a.around) {
        this.zoomAround(z, a.around.x, a.around.y)
      } else {
        this.zoom = this.clampZoom(z)
        this.cx = a.fx + (a.tx - a.fx) * e
        this.cy = a.fy + (a.ty - a.fy) * e
        this.constrain()
      }
      this.afterMove(this.zoom !== z0, false)
      if (p >= 1) { this.anim = null; this.endMove() } else busy = true
    }

    if (this.wheel) {
      const wh = this.wheel
      const z0 = this.zoom
      const diff = wh.target - this.zoom
      const step = diff * (1 - Math.exp(-dt / 70))
      this.zoomAround(Math.abs(diff - step) < 0.003 ? wh.target : this.zoom + step, wh.x, wh.y)
      this.afterMove(this.zoom !== z0, false)
      if (Math.abs(wh.target - this.zoom) < 0.003 || this.zoom === z0) { this.wheel = null; this.endMove() } else busy = true
    }

    if (this.inertia) {
      const i = this.inertia
      this.panBy(i.vx * dt, i.vy * dt)
      const decay = Math.exp(-dt / 260)
      i.vx *= decay; i.vy *= decay
      this.afterMove(false, false)
      if (Math.hypot(i.vx, i.vy) < 0.02) { this.inertia = null; this.endMove() } else busy = true
    }

    if (this.dirty) { this.render(); this.dirty = false }
    if (busy && !this.raf) this.raf = requestAnimationFrame(this.tick)
  }

  private render(): void {
    if (this.removed || this.w <= 0 || this.h <= 0) return
    const ctx = this.ctx
    ctx.setTransform(this.dpr, 0, 0, this.dpr, 0, 0)
    ctx.fillStyle = '#e8eaed'
    ctx.fillRect(0, 0, this.w, this.h)
    this.store.frame++
    const v = this.currentView()
    const ec = this.ec
    ec.zoom = this.zoom
    for (const layer of this.layers) {
      if (!layer.visible) continue
      const sp = layer.spec
      if ((sp.minzoom !== undefined && this.zoom < sp.minzoom) || (sp.maxzoom !== undefined && this.zoom >= sp.maxzoom)) continue
      if (layer.type === 'background') {
        ctx.fillStyle = layer.str('paint', 'background-color', '#000000', ec)
        ctx.globalAlpha = layer.num('paint', 'background-opacity', 1, ec)
        ctx.fillRect(0, 0, this.w, this.h)
        ctx.globalAlpha = 1
        continue
      }
      const src = sp.source ? this.sources.get(sp.source) : undefined
      if (!src) continue
      if (layer.type === 'raster') {
        if ('tiles' in src) drawRasterLayer(ctx, this.store, src, layer.num('paint', 'raster-opacity', 1, ec), v)
      } else if (src instanceof CanvasGeoJSONSource) {
        this.painter.draw(ctx, layer, src.features, v)
      }
    }
    for (const o of this.overlays) o.update()
    if (this.attribDirty) this.updateAttribution()
  }

  private updateAttribution(): void {
    this.attribDirty = false
    const seen = new Set<string>()
    for (const l of this.layers) {
      if (l.type !== 'raster' || !l.visible || !l.spec.source) continue
      const s = this.sources.get(l.spec.source)
      if (s && 'attribution' in s && s.attribution) seen.add(s.attribution)
    }
    const text = [...seen].join(' | ')
    this.attrib.textContent = text
    this.attrib.style.display = text ? '' : 'none'
    if (/OpenStreetMap/i.test(text)) this.attrib.href = 'https://www.openstreetmap.org/copyright'
    else this.attrib.removeAttribute('href')
  }

  // ── Internals: gestures ─────────────────────────────────────────────────────────

  private bindGestures(): void {
    const el = this.container
    const add = <K extends keyof HTMLElementEventMap>(t: K, fn: (e: HTMLElementEventMap[K]) => void, opts?: AddEventListenerOptions) => {
      el.addEventListener(t, fn, opts)
      this.cleanups.push(() => el.removeEventListener(t, fn, opts))
    }
    add('pointerdown', e => this.onPointerDown(e))
    add('pointermove', e => this.onPointerMove(e))
    add('pointerup', e => this.onPointerUp(e))
    add('pointercancel', e => this.onPointerUp(e))
    add('pointerleave', e => this.onLeave(e))
    add('wheel', e => this.onWheel(e), { passive: false })
    add('contextmenu', e => {
      if (inUi(e.target)) return
      e.preventDefault()
      const p = this.pointFromClient(e.clientX, e.clientY)
      this.emitPointer('contextmenu', e, p.x, p.y)
    })
    const nudge = (dx: number, dy: number) => { this.panBy(dx, dy); this.afterMove(false, true); this.emit('moveend') }
    const key = (e: KeyboardEvent) => {
      switch (e.key) {
        case '+': case '=': this.zoomIn(); break
        case '-': case '_': this.zoomOut(); break
        case 'ArrowLeft': nudge(80, 0); break
        case 'ArrowRight': nudge(-80, 0); break
        case 'ArrowUp': nudge(0, 80); break
        case 'ArrowDown': nudge(0, -80); break
        default: return
      }
      e.preventDefault()
    }
    this.canvas.addEventListener('keydown', key)
    this.cleanups.push(() => this.canvas.removeEventListener('keydown', key))
  }

  private onPointerDown(e: PointerEvent): void {
    if (inUi(e.target) || (e.pointerType === 'mouse' && e.button !== 0)) return
    const p = this.pointFromClient(e.clientX, e.clientY)
    if (this.pointers.size === 0) { this.dragged = false; this.downAt = p; this.vel = { x: 0, y: 0, t: performance.now() } }
    this.pointers.set(e.pointerId, p)
    try { this.container.setPointerCapture(e.pointerId) } catch { /* pointer already gone */ }
    this.canvas.focus({ preventScroll: true })
    if (this.moving) { this.cancelMotion(); this.emit('moveend') }
    this.inertia = null
    if (this.pointers.size === 2) this.pinchDist = this.pointerDistance()
  }

  private pointerDistance(): number {
    const [a, b] = [...this.pointers.values()]
    return Math.hypot(a.x - b.x, a.y - b.y)
  }

  private onPointerMove(e: PointerEvent): void {
    const p = this.pointFromClient(e.clientX, e.clientY)
    const prev = this.pointers.get(e.pointerId)
    if (!prev) {
      if (e.pointerType === 'mouse' && !inUi(e.target)) this.hover(e, p.x, p.y)
      return
    }
    if (this.pointers.size === 1) {
      if (!this.dragged && this.downAt && Math.hypot(p.x - this.downAt.x, p.y - this.downAt.y) < CLICK_SLOP) return
      if (!this.dragged) { this.dragged = true; this.beginMove(); this.container.style.cursor = 'grabbing' }
      const dx = p.x - prev.x, dy = p.y - prev.y
      this.panBy(dx, dy)
      const now = performance.now(), dt = Math.max(1, now - this.vel.t)
      // Exponentially smoothed pointer velocity (px per ms) feeds the release inertia.
      this.vel.x = this.vel.x * 0.6 + (dx / dt) * 0.4
      this.vel.y = this.vel.y * 0.6 + (dy / dt) * 0.4
      this.vel.t = now
      this.pointers.set(e.pointerId, p)
      this.afterMove(false, true)
    } else if (this.pointers.size === 2) {
      const before = [...this.pointers.values()]
      const mx0 = (before[0].x + before[1].x) / 2, my0 = (before[0].y + before[1].y) / 2
      this.pointers.set(e.pointerId, p)
      const d = this.pointerDistance()
      const [a, b] = [...this.pointers.values()]
      const mx = (a.x + b.x) / 2, my = (a.y + b.y) / 2
      if (!this.dragged) { this.dragged = true; this.beginMove() }
      const z0 = this.zoom
      if (this.pinchDist > 0 && d > 0) this.zoomAround(this.zoom + Math.log2(d / this.pinchDist), mx, my)
      this.pinchDist = d
      this.panBy(mx - mx0, my - my0)
      this.afterMove(this.zoom !== z0, true)
    } else {
      this.pointers.set(e.pointerId, p)
    }
  }

  private onPointerUp(e: PointerEvent): void {
    if (!this.pointers.has(e.pointerId)) return
    const p = this.pointFromClient(e.clientX, e.clientY)
    this.pointers.delete(e.pointerId)
    try { this.container.releasePointerCapture(e.pointerId) } catch { /* already released */ }
    if (this.pointers.size > 0) return
    this.container.style.cursor = 'grab'
    if (!this.dragged) {
      if (e.type === 'pointerup') this.onClick(e, p.x, p.y)
      return
    }
    const fresh = performance.now() - this.vel.t < 80
    if (fresh && Math.hypot(this.vel.x, this.vel.y) > 0.15) { this.inertia = { vx: this.vel.x, vy: this.vel.y }; this.requestRender() }
    else this.endMove()
  }

  private onClick(e: PointerEvent, x: number, y: number): void {
    const now = performance.now()
    const ce = this.emitPointer('click', e, x, y)
    const dbl = now - this.lastClick.t < DBLCLICK_MS && Math.hypot(x - this.lastClick.x, y - this.lastClick.y) < 12
    this.lastClick = dbl ? { t: 0, x: 0, y: 0 } : { t: now, x, y }
    if (!dbl) return
    const de = this.emitPointer('dblclick', e, x, y)
    if (this.dblZoomOn && !de.defaultPrevented && !ce.defaultPrevented) {
      this.easeTo({ zoom: this.targetZoom() + 1, duration: 300, around: this.unproject({ x, y }) })
    }
  }

  private hover(e: Event, x: number, y: number): void {
    this.emitPointer('mousemove', e, x, y)
    const ids = new Set(this.layerListeners.filter(l => l.type === 'mouseenter' || l.type === 'mouseleave').map(l => l.layerId))
    for (const id of ids) {
      const inside = this.hitLayer(id, x, y).length > 0
      const was = this.hovered.has(id)
      if (inside === was) continue
      if (inside) this.hovered.add(id); else this.hovered.delete(id)
      const type = inside ? 'mouseenter' : 'mouseleave'
      const ev = this.makeEvent(type, { lngLat: this.unproject({ x, y }), point: { x, y }, originalEvent: e })
      for (const l of this.layerListeners) if (l.type === type && l.layerId === id) l.fn(ev)
    }
  }

  private onLeave(e: PointerEvent): void {
    if (this.pointers.size > 0 || !this.hovered.size) return
    for (const id of [...this.hovered]) {
      this.hovered.delete(id)
      const ev = this.makeEvent('mouseleave', { originalEvent: e })
      for (const l of this.layerListeners) if (l.type === 'mouseleave' && l.layerId === id) l.fn(ev)
    }
  }

  private onWheel(e: WheelEvent): void {
    if (!this.wheelOn || inUi(e.target)) return
    e.preventDefault()
    const p = this.pointFromClient(e.clientX, e.clientY)
    const px = e.deltaMode === 1 ? e.deltaY * 40 : e.deltaMode === 2 ? e.deltaY * 800 : e.deltaY
    const dz = Math.max(-1.5, Math.min(1.5, -px * (e.ctrlKey ? 0.01 : 0.0035)))
    const base = this.wheel ? this.wheel.target : this.zoom
    this.anim = null; this.inertia = null
    this.wheel = { target: this.clampZoom(base + dz), x: p.x, y: p.y }
    this.beginMove()
    this.requestRender()
  }
}
