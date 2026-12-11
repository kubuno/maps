// Web Mercator math and the small geographic value types of the Canvas 2D fallback map.
// Mercator coordinates are normalised: x and y both run 0..1 over the whole world
// (y grows southwards), so a screen position is `(m - center) * worldSize + viewport / 2`.

export type LngLatLike = [number, number] | { lng: number; lat: number } | { lon: number; lat: number }

/** Latitude limit of the Web Mercator square. */
export const MAX_LAT = 85.0511287798

export class LngLat {
  constructor(public lng: number, public lat: number) {}
  toArray(): [number, number] { return [this.lng, this.lat] }
}

export function toLngLat(v: LngLatLike): LngLat {
  if (Array.isArray(v)) return new LngLat(v[0], v[1])
  if ('lng' in v) return new LngLat(v.lng, v.lat)
  return new LngLat(v.lon, v.lat)
}

export function mercX(lng: number): number { return (lng + 180) / 360 }

export function mercY(lat: number): number {
  const s = Math.sin((Math.max(-MAX_LAT, Math.min(MAX_LAT, lat)) * Math.PI) / 180)
  return 0.5 - Math.log((1 + s) / (1 - s)) / (4 * Math.PI)
}

export function lngOfX(x: number): number { return x * 360 - 180 }

export function latOfY(y: number): number {
  const n = Math.PI - 2 * Math.PI * y
  return (180 / Math.PI) * Math.atan(0.5 * (Math.exp(n) - Math.exp(-n)))
}

/** Wraps a longitude into [-180, 180). */
export function wrapLng(lng: number): number {
  return ((((lng + 180) % 360) + 360) % 360) - 180
}

/** Geographic rectangle, API-compatible with the subset of `LngLatBounds` the module reads. */
export class CanvasBounds {
  constructor(private w: number, private s: number, private e: number, private n: number) {}
  getWest(): number { return this.w }
  getSouth(): number { return this.s }
  getEast(): number { return this.e }
  getNorth(): number { return this.n }
  getSouthWest(): LngLat { return new LngLat(this.w, this.s) }
  getNorthEast(): LngLat { return new LngLat(this.e, this.n) }
  getNorthWest(): LngLat { return new LngLat(this.w, this.n) }
  getSouthEast(): LngLat { return new LngLat(this.e, this.s) }
  getCenter(): LngLat { return new LngLat((this.w + this.e) / 2, (this.s + this.n) / 2) }
  contains(p: LngLatLike): boolean {
    const l = toLngLat(p)
    return l.lat >= this.s && l.lat <= this.n && l.lng >= this.w && l.lng <= this.e
  }
  toArray(): [[number, number], [number, number]] { return [[this.w, this.s], [this.e, this.n]] }
}

/** Anything `fitBounds` accepts: a bounds object or a `[[w, s], [e, n]]` pair. */
export type BoundsLike =
  | { getWest(): number; getSouth(): number; getEast(): number; getNorth(): number }
  | [[number, number], [number, number]]
  | [number, number, number, number]

export function boundsToArray(b: BoundsLike): [number, number, number, number] {
  if (Array.isArray(b)) {
    if (b.length === 4) return [b[0], b[1], b[2], b[3]]
    return [b[0][0], b[0][1], b[1][0], b[1][1]]
  }
  return [b.getWest(), b.getSouth(), b.getEast(), b.getNorth()]
}
