// Raster tile layer drawing for the Canvas 2D fallback map.

import { imageSize, type TileStore } from './tiles'
import type { RasterSourceSpec } from './layers'

export interface View {
  /** Centre in normalised Mercator. */
  cx: number
  cy: number
  /** World size in CSS pixels at the current zoom (512 * 2^zoom). */
  world: number
  w: number
  h: number
  zoom: number
  dpr: number
}

function tileUrl(src: RasterSourceSpec, z: number, x: number, y: number): string {
  const t = src.tiles[(x + y) % src.tiles.length]
  return t.replace('{z}', String(z)).replace('{x}', String(x)).replace('{y}', String(y))
    .replace('{s}', 'abc'[(x + y) % 3])
}

export function drawRasterLayer(ctx: CanvasRenderingContext2D, store: TileStore, src: RasterSourceSpec, opacity: number, v: View): void {
  const tz = Math.max(src.minzoom, Math.min(src.maxzoom, Math.round(v.zoom + Math.log2(512 / src.tileSize))))
  const n = 2 ** tz
  const tilePx = v.world / n
  const left = v.cx * v.world - v.w / 2
  const top = v.cy * v.world - v.h / 2
  const x0 = Math.floor(left / tilePx), x1 = Math.floor((left + v.w) / tilePx)
  const y0 = Math.max(0, Math.floor(top / tilePx)), y1 = Math.min(n - 1, Math.floor((top + v.h) / tilePx))
  if ((x1 - x0 + 1) * (y1 - y0 + 1) > 400) return   // degenerate view: never request a tile storm
  const dpr = v.dpr
  ctx.globalAlpha = opacity
  for (let ty = y0; ty <= y1; ty++) {
    const ds = ty * tilePx - top
    const t = Math.round(ds * dpr) / dpr, b = Math.round((ds + tilePx) * dpr) / dpr
    for (let tx = x0; tx <= x1; tx++) {
      const dx = tx * tilePx - left
      const l = Math.round(dx * dpr) / dpr, r = Math.round((dx + tilePx) * dpr) / dpr
      const wx = ((tx % n) + n) % n
      const entry = store.request(tileUrl(src, tz, wx, ty))
      if (entry.img) {
        ctx.drawImage(entry.img, l, t, r - l, b - t)
      } else {
        drawFallback(ctx, store, src, tz, wx, ty, l, t, r - l, b - t)
      }
    }
  }
  ctx.globalAlpha = 1
}

/** Paints a placeholder from an already loaded parent (or child) tile while the real one loads. */
function drawFallback(
  ctx: CanvasRenderingContext2D, store: TileStore, src: RasterSourceSpec,
  z: number, x: number, y: number, l: number, t: number, w: number, h: number,
): void {
  for (let up = 1; up <= 5 && z - up >= src.minzoom; up++) {
    const img = store.peek(tileUrl(src, z - up, x >> up, y >> up))
    if (!img) continue
    const [iw, ih] = imageSize(img)
    const k = 2 ** up
    ctx.drawImage(img, ((x & (k - 1)) / k) * iw, ((y & (k - 1)) / k) * ih, iw / k, ih / k, l, t, w, h)
    return
  }
  if (z + 1 <= src.maxzoom) {
    for (let q = 0; q < 4; q++) {
      const cx = x * 2 + (q & 1), cy = y * 2 + (q >> 1)
      const img = store.peek(tileUrl(src, z + 1, cx, cy))
      if (img) ctx.drawImage(img, l + (q & 1) * (w / 2), t + (q >> 1) * (h / 2), w / 2, h / 2)
    }
  }
}
