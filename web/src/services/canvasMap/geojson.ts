// GeoJSON preparation for the Canvas 2D fallback map: coordinates are converted once to
// normalised Mercator so a frame only does a multiply-add per vertex.

import { mercX, mercY } from './geo'

export interface PFeature {
  props: Record<string, unknown> | null
  /** Original GeoJSON geometry type (Point, MultiLineString, ...). */
  geomType: string
  raw: unknown
  /** Point / MultiPoint vertices as x,y pairs. */
  points: Float64Array | null
  lines: Float64Array[]
  /** Each polygon is a list of rings (outer first). */
  polys: Float64Array[][]
  minX: number; minY: number; maxX: number; maxY: number
}

type Json = Record<string, unknown>

function ring(coords: unknown): Float64Array {
  const src = Array.isArray(coords) ? coords : []
  const out = new Float64Array(src.length * 2)
  let n = 0
  for (const c of src) {
    if (!Array.isArray(c) || typeof c[0] !== 'number' || typeof c[1] !== 'number' || !isFinite(c[0]) || !isFinite(c[1])) continue
    out[n++] = mercX(c[0]); out[n++] = mercY(c[1])
  }
  return n === out.length ? out : out.slice(0, n)
}

function addGeometry(g: unknown, props: Record<string, unknown> | null, out: PFeature[]): void {
  if (!g || typeof g !== 'object') return
  const geo = g as Json
  const type = geo.type
  if (typeof type !== 'string') return
  if (type === 'GeometryCollection') {
    for (const sub of (geo.geometries as unknown[]) ?? []) addGeometry(sub, props, out)
    return
  }
  const f: PFeature = { props, geomType: type, raw: g, points: null, lines: [], polys: [], minX: Infinity, minY: Infinity, maxX: -Infinity, maxY: -Infinity }
  const coords = geo.coordinates as unknown
  switch (type) {
    case 'Point': f.points = ring([coords]); break
    case 'MultiPoint': f.points = ring(coords); break
    case 'LineString': f.lines.push(ring(coords)); break
    case 'MultiLineString': for (const l of (coords as unknown[]) ?? []) f.lines.push(ring(l)); break
    case 'Polygon': f.polys.push(((coords as unknown[]) ?? []).map(ring)); break
    case 'MultiPolygon': for (const p of (coords as unknown[]) ?? []) f.polys.push(((p as unknown[]) ?? []).map(ring)); break
    default: return
  }
  const grow = (a: Float64Array) => {
    for (let i = 0; i < a.length; i += 2) {
      if (a[i] < f.minX) f.minX = a[i]
      if (a[i] > f.maxX) f.maxX = a[i]
      if (a[i + 1] < f.minY) f.minY = a[i + 1]
      if (a[i + 1] > f.maxY) f.maxY = a[i + 1]
    }
  }
  if (f.points) grow(f.points)
  f.lines.forEach(grow)
  f.polys.forEach(p => p.forEach(grow))
  if (f.minX === Infinity) return
  out.push(f)
}

/** Flattens a FeatureCollection / Feature / bare geometry into drawable features. */
export function prepareGeoJson(data: unknown): PFeature[] {
  const out: PFeature[] = []
  if (!data || typeof data !== 'object') return out
  const d = data as Json
  if (d.type === 'FeatureCollection') {
    for (const f of (d.features as unknown[]) ?? []) {
      const ft = f as Json | null
      if (ft && ft.type === 'Feature') addGeometry(ft.geometry, (ft.properties as Record<string, unknown>) ?? null, out)
    }
  } else if (d.type === 'Feature') {
    addGeometry(d.geometry, (d.properties as Record<string, unknown>) ?? null, out)
  } else {
    addGeometry(d, null, out)
  }
  return out
}
