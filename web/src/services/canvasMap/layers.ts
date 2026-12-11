// Style model of the Canvas 2D fallback map: sources, layers and their lazily compiled
// paint / layout properties.

import { compile, type EvalCtx, type Fn } from './expr'
import { prepareGeoJson, type PFeature } from './geojson'

export interface LayerSpec {
  id: string
  type: string
  source?: string
  filter?: unknown
  layout?: Record<string, unknown>
  paint?: Record<string, unknown>
  minzoom?: number
  maxzoom?: number
}

export class StyleLayer {
  private cache = new Map<string, Fn | null>()
  private filterFn: Fn | null | undefined

  constructor(public spec: LayerSpec) {}

  get id(): string { return this.spec.id }
  get type(): string { return this.spec.type }

  get visible(): boolean { return (this.spec.layout?.visibility ?? 'visible') !== 'none' }

  /** The layer filter compiled, or null when the layer has none. */
  get filter(): Fn | null {
    if (this.filterFn === undefined) this.filterFn = this.spec.filter == null ? null : compile(this.spec.filter)
    return this.filterFn
  }

  setLayout(name: string, value: unknown): void {
    this.spec.layout = { ...(this.spec.layout ?? {}), [name]: value }
    this.cache.delete('layout:' + name)
  }

  setPaint(name: string, value: unknown): void {
    this.spec.paint = { ...(this.spec.paint ?? {}), [name]: value }
    this.cache.delete('paint:' + name)
  }

  private fn(group: 'paint' | 'layout', name: string): Fn | null {
    const key = group + ':' + name
    let f = this.cache.get(key)
    if (f === undefined) {
      const raw = this.spec[group]?.[name]
      f = raw === undefined ? null : compile(raw)
      this.cache.set(key, f)
    }
    return f
  }

  num(group: 'paint' | 'layout', name: string, def: number, c: EvalCtx): number {
    const f = this.fn(group, name)
    if (!f) return def
    const v = f(c)
    return typeof v === 'number' && isFinite(v) ? v : def
  }

  str(group: 'paint' | 'layout', name: string, def: string, c: EvalCtx): string {
    const f = this.fn(group, name)
    if (!f) return def
    const v = f(c)
    return typeof v === 'string' ? v : def
  }

  /** Raw (uncompiled) property, for array-valued properties such as text-offset. */
  raw(group: 'paint' | 'layout', name: string): unknown { return this.spec[group]?.[name] }
}

export interface RasterSourceSpec {
  type: 'raster'
  tiles: string[]
  tileSize: number
  minzoom: number
  maxzoom: number
  attribution: string
}

/** Mutable GeoJSON source: the object `map.getSource(id)` returns. */
export class CanvasGeoJSONSource {
  readonly type = 'geojson'
  features: PFeature[] = []
  constructor(data: unknown, private onChange: () => void) { this.apply(data) }
  private apply(data: unknown): void {
    if (typeof data === 'string') {
      // A URL: load it asynchronously, keep the source empty meanwhile.
      fetch(data).then(r => r.json()).then(j => { this.features = prepareGeoJson(j); this.onChange() }).catch(() => { /* source stays empty */ })
      this.features = []
      return
    }
    this.features = prepareGeoJson(data)
  }
  setData(data: unknown): this { this.apply(data); this.onChange(); return this }
}

export function rasterSpecFrom(spec: Record<string, unknown>): RasterSourceSpec | null {
  const tiles = Array.isArray(spec.tiles) ? (spec.tiles as unknown[]).filter((t): t is string => typeof t === 'string') : []
  if (!tiles.length) return null
  return {
    type: 'raster',
    tiles,
    tileSize: typeof spec.tileSize === 'number' ? spec.tileSize : 256,
    minzoom: typeof spec.minzoom === 'number' ? spec.minzoom : 0,
    maxzoom: typeof spec.maxzoom === 'number' ? spec.maxzoom : 22,
    attribution: typeof spec.attribution === 'string' ? spec.attribution : '',
  }
}
