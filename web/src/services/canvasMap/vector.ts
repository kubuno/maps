// Canvas 2D drawing and hit-testing of GeoJSON layers (circle, line, fill, symbol text)
// for the WebGL-free fallback map.

import type { EvalCtx } from './expr'
import type { PFeature } from './geojson'
import type { StyleLayer } from './layers'
import type { View } from './raster'

const FONT = '"Segoe UI", Roboto, Helvetica, Arial, sans-serif'

interface Rect { x0: number; y0: number; x1: number; y1: number }

/** Reusable scratch state: one instance per map, so a frame allocates (almost) nothing. */
export class VectorPainter {
  private ec: EvalCtx = { props: null, geomType: '', zoom: 0 }
  private placed: Rect[] = []

  /** Applies the layer filter; fills the shared eval context for the feature. */
  private accept(layer: StyleLayer, f: PFeature, zoom: number): boolean {
    const ec = this.ec
    ec.props = f.props; ec.geomType = f.geomType; ec.zoom = zoom
    const flt = layer.filter
    return !flt || !!flt(ec)
  }

  private inView(f: PFeature, v: View, pad: number): boolean {
    const x0 = (f.minX - v.cx) * v.world + v.w / 2, x1 = (f.maxX - v.cx) * v.world + v.w / 2
    const y0 = (f.minY - v.cy) * v.world + v.h / 2, y1 = (f.maxY - v.cy) * v.world + v.h / 2
    return x1 >= -pad && x0 <= v.w + pad && y1 >= -pad && y0 <= v.h + pad
  }

  draw(ctx: CanvasRenderingContext2D, layer: StyleLayer, feats: PFeature[], v: View): void {
    switch (layer.type) {
      case 'fill': this.fill(ctx, layer, feats, v); break
      case 'line': this.line(ctx, layer, feats, v); break
      case 'circle': this.circle(ctx, layer, feats, v); break
      case 'symbol': this.symbol(ctx, layer, feats, v); break
    }
  }

  private tracePath(ctx: CanvasRenderingContext2D, a: Float64Array, v: View, close: boolean): void {
    const k = v.world, hx = v.w / 2 - v.cx * k, hy = v.h / 2 - v.cy * k
    let lx = 0, ly = 0
    for (let i = 0; i < a.length; i += 2) {
      const x = a[i] * k + hx, y = a[i + 1] * k + hy
      if (i === 0) { ctx.moveTo(x, y); lx = x; ly = y; continue }
      // Drop vertices closer than half a pixel: invisible, and a big saving on dense tracks.
      if (Math.abs(x - lx) < 0.5 && Math.abs(y - ly) < 0.5 && i < a.length - 2) continue
      ctx.lineTo(x, y); lx = x; ly = y
    }
    if (close) ctx.closePath()
  }

  private fill(ctx: CanvasRenderingContext2D, layer: StyleLayer, feats: PFeature[], v: View): void {
    for (const f of feats) {
      if (!f.polys.length || !this.inView(f, v, 4) || !this.accept(layer, f, v.zoom)) continue
      const ec = this.ec
      ctx.globalAlpha = layer.num('paint', 'fill-opacity', 1, ec)
      ctx.fillStyle = layer.str('paint', 'fill-color', '#000000', ec)
      ctx.beginPath()
      for (const poly of f.polys) for (const r of poly) this.tracePath(ctx, r, v, true)
      ctx.fill('evenodd')
      const outline = layer.str('paint', 'fill-outline-color', '', ec)
      if (outline) { ctx.strokeStyle = outline; ctx.lineWidth = 1; ctx.stroke() }
    }
    ctx.globalAlpha = 1
  }

  private line(ctx: CanvasRenderingContext2D, layer: StyleLayer, feats: PFeature[], v: View): void {
    const ec = this.ec
    ctx.lineCap = layer.str('layout', 'line-cap', 'butt', ec) as CanvasLineCap
    const join = layer.str('layout', 'line-join', 'miter', ec)
    ctx.lineJoin = (join === 'round' || join === 'bevel' ? join : 'miter') as CanvasLineJoin
    const dash = layer.raw('paint', 'line-dasharray')
    for (const f of feats) {
      if ((!f.lines.length && !f.polys.length) || !this.inView(f, v, 16) || !this.accept(layer, f, v.zoom)) continue
      const width = layer.num('paint', 'line-width', 1, ec)
      ctx.globalAlpha = layer.num('paint', 'line-opacity', 1, ec)
      ctx.strokeStyle = layer.str('paint', 'line-color', '#000000', ec)
      ctx.lineWidth = width
      if (Array.isArray(dash) && dash.length >= 2 && typeof dash[0] === 'number') {
        ctx.setLineDash((dash as number[]).map(d => d * width))
      }
      ctx.beginPath()
      for (const l of f.lines) this.tracePath(ctx, l, v, false)
      for (const poly of f.polys) for (const r of poly) this.tracePath(ctx, r, v, true)
      ctx.stroke()
      if (Array.isArray(dash)) ctx.setLineDash([])
    }
    ctx.globalAlpha = 1
  }

  private circle(ctx: CanvasRenderingContext2D, layer: StyleLayer, feats: PFeature[], v: View): void {
    const ec = this.ec
    const k = v.world, hx = v.w / 2 - v.cx * k, hy = v.h / 2 - v.cy * k
    for (const f of feats) {
      const pts = f.points
      if (!pts || !this.inView(f, v, 40) || !this.accept(layer, f, v.zoom)) continue
      const radius = layer.num('paint', 'circle-radius', 5, ec)
      const sw = layer.num('paint', 'circle-stroke-width', 0, ec)
      ctx.globalAlpha = layer.num('paint', 'circle-opacity', 1, ec)
      ctx.fillStyle = layer.str('paint', 'circle-color', '#000000', ec)
      const sc = sw > 0 ? layer.str('paint', 'circle-stroke-color', '#000000', ec) : ''
      for (let i = 0; i < pts.length; i += 2) {
        const x = pts[i] * k + hx, y = pts[i + 1] * k + hy
        if (x < -radius - sw || y < -radius - sw || x > v.w + radius + sw || y > v.h + radius + sw) continue
        ctx.beginPath()
        ctx.arc(x, y, radius, 0, Math.PI * 2)
        ctx.fill()
        if (sc) { ctx.strokeStyle = sc; ctx.lineWidth = sw; ctx.stroke() }
      }
    }
    ctx.globalAlpha = 1
  }

  private symbol(ctx: CanvasRenderingContext2D, layer: StyleLayer, feats: PFeature[], v: View): void {
    const ec = this.ec
    const k = v.world, hx = v.w / 2 - v.cx * k, hy = v.h / 2 - v.cy * k
    const overlap = layer.raw('layout', 'text-allow-overlap') === true
    const off = layer.raw('layout', 'text-offset')
    const ox = Array.isArray(off) && typeof off[0] === 'number' ? off[0] as number : 0
    const oy = Array.isArray(off) && typeof off[1] === 'number' ? off[1] as number : 0
    this.placed.length = 0
    ctx.textAlign = 'center'; ctx.textBaseline = 'middle'
    ctx.lineJoin = 'round'
    for (const f of feats) {
      const pts = f.points
      if (!pts || !this.inView(f, v, 120) || !this.accept(layer, f, v.zoom)) continue
      const text = this.textOf(layer)
      if (!text) continue
      const size = layer.num('layout', 'text-size', 12, ec)
      const anchor = layer.str('layout', 'text-anchor', 'center', ec)
      const hAlign = anchor.includes('left') ? 'left' : anchor.includes('right') ? 'right' : 'center'
      const vAlign = anchor.includes('top') ? 'top' : anchor.includes('bottom') ? 'bottom' : 'middle'
      ctx.font = `${size}px ${FONT}`
      ctx.textAlign = hAlign
      ctx.textBaseline = vAlign
      const halo = layer.num('paint', 'text-halo-width', 0, ec)
      const haloColor = layer.str('paint', 'text-halo-color', 'rgba(0,0,0,0)', ec)
      ctx.fillStyle = layer.str('paint', 'text-color', '#000000', ec)
      ctx.globalAlpha = layer.num('paint', 'text-opacity', 1, ec)
      const tw = overlap ? 0 : ctx.measureText(text).width
      for (let i = 0; i < pts.length; i += 2) {
        const x = pts[i] * k + hx + ox * size, y = pts[i + 1] * k + hy + oy * size
        if (x < -200 || y < -50 || x > v.w + 200 || y > v.h + 50) continue
        if (!overlap) {
          const r: Rect = {
            x0: hAlign === 'left' ? x : hAlign === 'right' ? x - tw : x - tw / 2,
            y0: vAlign === 'top' ? y : vAlign === 'bottom' ? y - size : y - size / 2,
            x1: 0, y1: 0,
          }
          r.x1 = r.x0 + tw; r.y1 = r.y0 + size
          if (this.placed.some(p => r.x0 < p.x1 && r.x1 > p.x0 && r.y0 < p.y1 && r.y1 > p.y0)) continue
          this.placed.push(r)
        }
        if (halo > 0) { ctx.strokeStyle = haloColor; ctx.lineWidth = halo * 2; ctx.strokeText(text, x, y) }
        ctx.fillText(text, x, y)
      }
    }
    ctx.globalAlpha = 1
  }

  /** The label of the feature currently loaded in the eval context. */
  private textOf(layer: StyleLayer): string {
    const ec = this.ec
    const raw = layer.raw('layout', 'text-field')
    if (raw == null) return ''
    if (typeof raw === 'string') {
      return raw.replace(/\{([^}]+)\}/g, (_m, key: string) => {
        const val = ec.props?.[key]
        return val == null ? '' : String(val)
      })
    }
    const v = layer.str('layout', 'text-field', '', ec)
    return v
  }

  // ── Hit testing (screen space, CSS pixels) ───────────────────────────────────────

  /** Features of `layer` under the screen point. Allocates, so only call it on pointer events. */
  hit(layer: StyleLayer, feats: PFeature[], v: View, px: number, py: number): PFeature[] {
    const out: PFeature[] = []
    const k = v.world, hx = v.w / 2 - v.cx * k, hy = v.h / 2 - v.cy * k
    const ec = this.ec
    for (const f of feats) {
      if (!this.inView(f, v, 20) || !this.accept(layer, f, v.zoom)) continue
      let ok = false
      if (layer.type === 'circle' && f.points) {
        const r = layer.num('paint', 'circle-radius', 5, ec) + layer.num('paint', 'circle-stroke-width', 0, ec) + 2
        for (let i = 0; i < f.points.length && !ok; i += 2) {
          const dx = f.points[i] * k + hx - px, dy = f.points[i + 1] * k + hy - py
          ok = dx * dx + dy * dy <= r * r
        }
      } else if (layer.type === 'line') {
        const tol = Math.max(layer.num('paint', 'line-width', 1, ec) / 2, 3) + 3
        for (const l of f.lines) { if (!ok) ok = nearPolyline(l, k, hx, hy, px, py, tol, false) }
        for (const poly of f.polys) for (const r of poly) { if (!ok) ok = nearPolyline(r, k, hx, hy, px, py, tol, true) }
      } else if (layer.type === 'fill') {
        for (const poly of f.polys) { if (!ok) ok = insidePolygon(poly, k, hx, hy, px, py) }
      } else if (layer.type === 'symbol' && f.points) {
        for (let i = 0; i < f.points.length && !ok; i += 2) {
          const dx = f.points[i] * k + hx - px, dy = f.points[i + 1] * k + hy - py
          ok = dx * dx + dy * dy <= 100
        }
      }
      if (ok) out.push(f)
    }
    return out
  }
}

function nearPolyline(a: Float64Array, k: number, hx: number, hy: number, px: number, py: number, tol: number, closed: boolean): boolean {
  const t2 = tol * tol
  const n = a.length / 2
  for (let i = 0; i < n - 1 + (closed ? 1 : 0); i++) {
    const j = (i + 1) % n
    const x0 = a[2 * i] * k + hx, y0 = a[2 * i + 1] * k + hy
    const x1 = a[2 * j] * k + hx, y1 = a[2 * j + 1] * k + hy
    const dx = x1 - x0, dy = y1 - y0
    const len2 = dx * dx + dy * dy
    let t = len2 === 0 ? 0 : ((px - x0) * dx + (py - y0) * dy) / len2
    t = Math.max(0, Math.min(1, t))
    const ex = x0 + t * dx - px, ey = y0 + t * dy - py
    if (ex * ex + ey * ey <= t2) return true
  }
  return false
}

function insidePolygon(rings: Float64Array[], k: number, hx: number, hy: number, px: number, py: number): boolean {
  let inside = false
  for (const a of rings) {
    const n = a.length / 2
    for (let i = 0, j = n - 1; i < n; j = i++) {
      const xi = a[2 * i] * k + hx, yi = a[2 * i + 1] * k + hy
      const xj = a[2 * j] * k + hx, yj = a[2 * j + 1] * k + hy
      if ((yi > py) !== (yj > py) && px < ((xj - xi) * (py - yi)) / (yj - yi) + xi) inside = !inside
    }
  }
  return inside
}
