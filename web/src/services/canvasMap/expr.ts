// Tiny evaluator for the MapLibre style-expression forms this module (and the themed
// styles' simple layers) actually use. Expressions are compiled once into closures so a
// frame does not allocate. Unknown operators evaluate to `undefined`, which callers
// replace by a sane default.

export interface EvalCtx {
  props: Record<string, unknown> | null
  /** GeoJSON geometry type of the feature (Point, MultiPoint, LineString, ...). */
  geomType: string
  zoom: number
}

export type Fn = (c: EvalCtx) => unknown

/** `$type` of the legacy filter syntax: Point / LineString / Polygon, multi-geometries folded. */
function legacyType(g: string): string {
  return g.startsWith('Multi') ? g.slice(5) : g
}

function lookup(key: string, c: EvalCtx): unknown {
  if (key === '$type') return legacyType(c.geomType)
  return c.props ? c.props[key] : undefined
}

// ── Colours (only needed to interpolate between colour stops) ───────────────────

function parseColor(s: string): [number, number, number, number] | null {
  const hex = /^#([0-9a-f]{3,8})$/i.exec(s)
  if (hex) {
    let h = hex[1]
    if (h.length === 3 || h.length === 4) h = h.split('').map(ch => ch + ch).join('')
    if (h.length === 6 || h.length === 8) {
      return [parseInt(h.slice(0, 2), 16), parseInt(h.slice(2, 4), 16), parseInt(h.slice(4, 6), 16), h.length === 8 ? parseInt(h.slice(6, 8), 16) / 255 : 1]
    }
    return null
  }
  const rgb = /^rgba?\(([^)]+)\)$/i.exec(s)
  if (rgb) {
    const p = rgb[1].split(',').map(x => parseFloat(x))
    if (p.length >= 3 && p.every(n => Number.isFinite(n))) return [p[0], p[1], p[2], p.length > 3 ? p[3] : 1]
  }
  return null
}

function lerpValue(a: unknown, b: unknown, t: number): unknown {
  if (typeof a === 'number' && typeof b === 'number') return a + (b - a) * t
  if (typeof a === 'string' && typeof b === 'string') {
    const ca = parseColor(a), cb = parseColor(b)
    if (ca && cb) {
      const m = (i: number) => ca[i] + (cb[i] - ca[i]) * t
      return `rgba(${Math.round(m(0))},${Math.round(m(1))},${Math.round(m(2))},${m(3).toFixed(3)})`
    }
  }
  return t < 0.5 ? a : b
}

// ── Compiler ────────────────────────────────────────────────────────────────────

/** True when `v` looks like an expression (`['op', ...]`) rather than a plain array value. */
export function isExpression(v: unknown): v is unknown[] {
  return Array.isArray(v) && typeof v[0] === 'string'
}

export function compile(expr: unknown): Fn {
  if (!isExpression(expr)) return () => expr
  const op = expr[0] as string
  const arg = (i: number): Fn => compile(expr[i])

  switch (op) {
    case 'literal': { const v = expr[1]; return () => v }
    case 'get': { const k = expr[1]; if (typeof k === 'string') return c => c.props ? c.props[k] : undefined; const kf = arg(1); return c => lookup(String(kf(c)), c) }
    case 'has': { const k = String(expr[1]); return c => !!c.props && k in c.props }
    case 'zoom': return c => c.zoom
    case 'geometry-type': return c => c.geomType
    case 'id': return () => undefined
    case 'to-string': { const f = arg(1); return c => { const v = f(c); return v == null ? '' : String(v) } }
    case 'to-number': { const f = arg(1); return c => Number(f(c)) }
    case 'to-boolean': { const f = arg(1); return c => !!f(c) }
    case 'concat': { const fs = expr.slice(1).map(compile); return c => fs.map(f => { const v = f(c); return v == null ? '' : String(v) }).join('') }
    case '!': { const f = arg(1); return c => !f(c) }
    case 'all': { const fs = expr.slice(1).map(compile); return c => { for (const f of fs) if (!f(c)) return false; return true } }
    case 'any': { const fs = expr.slice(1).map(compile); return c => { for (const f of fs) if (f(c)) return true; return false } }
    case '==': case '!=': {
      const eq = op === '=='
      // Legacy filter syntax: ['==', 'key', value].
      const a: Fn = typeof expr[1] === 'string' ? (k => (c: EvalCtx) => lookup(k, c))(expr[1]) : arg(1)
      const b = arg(2)
      return c => (a(c) === b(c)) === eq
    }
    case '<': case '<=': case '>': case '>=': {
      const a: Fn = typeof expr[1] === 'string' ? (k => (c: EvalCtx) => lookup(k, c))(expr[1]) : arg(1)
      const b = arg(2)
      return c => {
        const x = a(c) as number, y = b(c) as number
        return op === '<' ? x < y : op === '<=' ? x <= y : op === '>' ? x > y : x >= y
      }
    }
    case 'in': case '!in': {
      const neg = op === '!in'
      if (typeof expr[1] === 'string') {   // legacy: ['in', 'key', v1, v2, ...]
        const key = expr[1], vals = expr.slice(2)
        return c => vals.includes(lookup(key, c)) !== neg
      }
      const needle = arg(1), hay = arg(2)
      return c => {
        const h = hay(c), n = needle(c)
        const found = Array.isArray(h) ? h.includes(n) : typeof h === 'string' && typeof n === 'string' ? h.includes(n) : false
        return found !== neg
      }
    }
    case 'case': {
      const conds: [Fn, Fn][] = []
      let i = 1
      for (; i + 1 < expr.length; i += 2) conds.push([arg(i), arg(i + 1)])
      const fallback = i < expr.length ? arg(i) : () => undefined
      return c => { for (const [t, v] of conds) if (t(c)) return v(c); return fallback(c) }
    }
    case 'match': {
      const input = arg(1)
      const branches: { labels: unknown[]; out: Fn }[] = []
      let i = 2
      for (; i + 1 < expr.length; i += 2) {
        const l = expr[i]
        branches.push({ labels: Array.isArray(l) ? l : [l], out: arg(i + 1) })
      }
      const fallback = i < expr.length ? arg(i) : () => undefined
      return c => {
        const v = input(c)
        for (const b of branches) if (b.labels.includes(v)) return b.out(c)
        return fallback(c)
      }
    }
    case 'coalesce': {
      const fs = expr.slice(1).map(compile)
      return c => { for (const f of fs) { const v = f(c); if (v != null) return v } return undefined }
    }
    case 'step': {
      const input = arg(1), base = arg(2)
      const stops: [number, Fn][] = []
      for (let i = 3; i + 1 < expr.length; i += 2) stops.push([expr[i] as number, arg(i + 1)])
      return c => {
        const x = Number(input(c))
        let out = base
        for (const [s, f] of stops) { if (x >= s) out = f; else break }
        return out(c)
      }
    }
    case 'interpolate': {
      const kind = expr[1] as unknown[]
      const base = kind[0] === 'exponential' ? Number(kind[1]) : 1
      const input = arg(2)
      const xs: number[] = [], ys: Fn[] = []
      for (let i = 3; i + 1 < expr.length; i += 2) { xs.push(expr[i] as number); ys.push(arg(i + 1)) }
      if (!xs.length) return () => undefined
      return c => {
        const x = Number(input(c))
        if (x <= xs[0]) return ys[0](c)
        const last = xs.length - 1
        if (x >= xs[last]) return ys[last](c)
        let i = 1
        while (i < last && x > xs[i]) i++
        const lo = xs[i - 1], hi = xs[i]
        const span = hi - lo
        const t = span === 0 ? 0 : base === 1 ? (x - lo) / span : (Math.pow(base, x - lo) - 1) / (Math.pow(base, span) - 1)
        return lerpValue(ys[i - 1](c), ys[i](c), t)
      }
    }
    case '+': case '*': {
      const fs = expr.slice(1).map(compile)
      return c => fs.reduce((acc, f) => (op === '+' ? acc + Number(f(c)) : acc * Number(f(c))), op === '+' ? 0 : 1)
    }
    case '-': { const a = arg(1), b = expr.length > 2 ? arg(2) : null; return c => (b ? Number(a(c)) - Number(b(c)) : -Number(a(c))) }
    case '/': { const a = arg(1), b = arg(2); return c => Number(a(c)) / Number(b(c)) }
    default:
      return () => undefined
  }
}
