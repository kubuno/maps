// DOM overlays (markers and popups) of the Canvas 2D fallback map. They live in an
// absolutely positioned layer above the canvas and are re-positioned on every frame.

import { LngLat, toLngLat, type LngLatLike } from './geo'

export interface Pt { x: number; y: number }

/** What an overlay needs from the map that hosts it. */
export interface OverlayHost {
  readonly overlayLayer: HTMLElement
  /** Projects into `out` using the nearest world copy of the longitude. */
  projectInto(lng: number, lat: number, out: Pt): void
  pointFromClient(clientX: number, clientY: number): Pt
  unproject(p: [number, number] | Pt): LngLat
  addOverlay(o: Overlay): void
  removeOverlay(o: Overlay): void
}

export interface Overlay { update(): void }

export type Anchor = 'center' | 'top' | 'bottom' | 'left' | 'right' | 'top-left' | 'top-right' | 'bottom-left' | 'bottom-right'

const ANCHOR_TRANSLATE: Record<Anchor, string> = {
  center: '-50%,-50%', top: '-50%,0', bottom: '-50%,-100%', left: '0,-50%', right: '-100%,-50%',
  'top-left': '0,0', 'top-right': '-100%,0', 'bottom-left': '0,-100%', 'bottom-right': '-100%,-100%',
}

// ── Popup ───────────────────────────────────────────────────────────────────────

export interface PopupOptions {
  closeButton?: boolean
  closeOnClick?: boolean
  offset?: number | [number, number]
  maxWidth?: string
}

export class CanvasPopup implements Overlay {
  private root: HTMLDivElement
  private body: HTMLDivElement
  private host: OverlayHost | null = null
  private lngLat = new LngLat(0, 0)
  private pt: Pt = { x: 0, y: 0 }
  private last = ''
  private closeListeners: (() => void)[] = []
  readonly closeOnClick: boolean

  constructor(private opts: PopupOptions = {}) {
    this.closeOnClick = opts.closeOnClick !== false
    this.root = document.createElement('div')
    this.root.setAttribute('data-cm-ui', '')
    this.root.style.cssText = 'position:absolute;left:0;top:0;pointer-events:auto;z-index:3;will-change:transform'
    const card = document.createElement('div')
    card.style.cssText = `position:relative;background:#fff;color:#202124;border-radius:8px;padding:10px 14px;font:13px/1.4 "Segoe UI",Roboto,Arial,sans-serif;box-shadow:0 2px 10px rgba(0,0,0,.3);max-width:${opts.maxWidth ?? '240px'}`
    this.body = document.createElement('div')
    card.appendChild(this.body)
    if (opts.closeButton !== false) {
      const x = document.createElement('button')
      x.type = 'button'
      x.setAttribute('aria-label', 'Close')
      x.textContent = '×'
      x.style.cssText = 'position:absolute;top:0;right:2px;border:0;background:none;font-size:18px;line-height:22px;width:22px;cursor:pointer;color:#5f6368'
      x.addEventListener('click', e => { e.stopPropagation(); this.remove() })
      card.appendChild(x)
      this.body.style.paddingRight = '12px'
    }
    const arrow = document.createElement('div')
    arrow.style.cssText = 'position:absolute;left:50%;bottom:-6px;width:12px;height:12px;background:#fff;transform:translateX(-50%) rotate(45deg);box-shadow:2px 2px 3px rgba(0,0,0,.15)'
    this.root.append(card, arrow)
    arrow.style.zIndex = '-1'
  }

  setLngLat(ll: LngLatLike): this { this.lngLat = toLngLat(ll); this.update(); return this }
  getLngLat(): LngLat { return this.lngLat }
  setHTML(html: string): this { this.body.innerHTML = html; return this }
  setText(text: string): this { this.body.textContent = text; return this }
  setDOMContent(node: Node): this { this.body.replaceChildren(node); return this }
  isOpen(): boolean { return this.host !== null }
  on(type: 'close', fn: () => void): this { if (type === 'close') this.closeListeners.push(fn); return this }

  addTo(host: OverlayHost): this {
    if (this.host === host) return this
    this.remove()
    this.host = host
    host.overlayLayer.appendChild(this.root)
    host.addOverlay(this)
    this.last = ''
    this.update()
    return this
  }

  remove(): this {
    const host = this.host
    if (!host) return this
    this.host = null
    this.root.remove()
    host.removeOverlay(this)
    for (const fn of this.closeListeners) fn()
    return this
  }

  update(): void {
    if (!this.host) return
    this.host.projectInto(this.lngLat.lng, this.lngLat.lat, this.pt)
    const o = this.opts.offset
    const ox = Array.isArray(o) ? o[0] : 0
    const oy = Array.isArray(o) ? o[1] : -(o ?? 0)
    // 8px leaves room for the arrow.
    const t = `translate(${Math.round(this.pt.x + ox)}px,${Math.round(this.pt.y + oy - 8)}px) translate(-50%,-100%)`
    if (t !== this.last) { this.last = t; this.root.style.transform = t }
  }
}

// ── Marker ──────────────────────────────────────────────────────────────────────

export interface MarkerOptions {
  element?: HTMLElement
  color?: string
  anchor?: Anchor
  offset?: [number, number]
  draggable?: boolean
}

function defaultPin(color: string): HTMLElement {
  const el = document.createElement('div')
  el.innerHTML = `<svg width="27" height="41" viewBox="0 0 27 41" xmlns="http://www.w3.org/2000/svg" style="display:block"><path d="M13.5 0C6 0 0 6 0 13.5 0 23.6 13.5 41 13.5 41S27 23.6 27 13.5C27 6 21 0 13.5 0z" fill="${color}" stroke="#fff" stroke-opacity=".6"/><circle cx="13.5" cy="13.5" r="5" fill="#fff"/></svg>`
  return el
}

export class CanvasMarker implements Overlay {
  private wrap: HTMLDivElement
  private host: OverlayHost | null = null
  private lngLat = new LngLat(0, 0)
  private pt: Pt = { x: 0, y: 0 }
  private last = ''
  private popup: CanvasPopup | null = null
  private draggable: boolean
  private dragging = false
  private justDragged = false
  private listeners: Record<string, (() => void)[]> = {}
  private anchorCss: string

  constructor(opts: MarkerOptions = {}) {
    this.draggable = !!opts.draggable
    this.anchorCss = ANCHOR_TRANSLATE[opts.anchor ?? (opts.element ? 'center' : 'bottom')]
    this.offset = opts.offset ?? [0, 0]
    this.wrap = document.createElement('div')
    this.wrap.setAttribute('data-cm-ui', '')
    this.wrap.style.cssText = 'position:absolute;left:0;top:0;pointer-events:auto;will-change:transform;z-index:2'
    this.wrap.appendChild(opts.element ?? defaultPin(opts.color ?? '#3FB1CE'))
    this.wrap.style.cursor = this.draggable ? 'grab' : ''
    this.wrap.addEventListener('pointerdown', e => this.onDown(e))
    this.wrap.addEventListener('click', () => {
      if (this.justDragged) { this.justDragged = false; return }
      if (!this.popup || !this.host) return
      if (this.popup.isOpen()) this.popup.remove()
      else this.popup.setLngLat(this.lngLat).addTo(this.host)
    })
  }

  private offset: [number, number]

  getElement(): HTMLElement { return this.wrap.firstElementChild as HTMLElement }
  getLngLat(): LngLat { return this.lngLat }
  setLngLat(ll: LngLatLike): this { this.lngLat = toLngLat(ll); this.update(); return this }
  setPopup(p: CanvasPopup | null): this { this.popup = p; return this }
  setDraggable(d: boolean): this { this.draggable = d; this.wrap.style.cursor = d ? 'grab' : ''; return this }
  isDraggable(): boolean { return this.draggable }
  on(type: string, fn: () => void): this { (this.listeners[type] ??= []).push(fn); return this }

  addTo(host: OverlayHost): this {
    this.remove()
    this.host = host
    host.overlayLayer.appendChild(this.wrap)
    host.addOverlay(this)
    this.last = ''
    this.update()
    return this
  }

  remove(): this {
    const host = this.host
    if (!host) return this
    this.host = null
    this.popup?.remove()
    this.wrap.remove()
    host.removeOverlay(this)
    return this
  }

  update(): void {
    if (!this.host) return
    this.host.projectInto(this.lngLat.lng, this.lngLat.lat, this.pt)
    const t = `translate(${Math.round(this.pt.x + this.offset[0])}px,${Math.round(this.pt.y + this.offset[1])}px) translate(${this.anchorCss})`
    if (t !== this.last) { this.last = t; this.wrap.style.transform = t }
  }

  private emit(type: string): void { for (const fn of this.listeners[type] ?? []) fn() }

  private onDown(e: PointerEvent): void {
    if (!this.draggable || !this.host || e.button !== 0) return
    e.stopPropagation()
    e.preventDefault()
    this.dragging = true
    this.justDragged = false
    const id = e.pointerId
    this.wrap.setPointerCapture(id)
    const move = (ev: PointerEvent) => {
      if (!this.dragging || !this.host) return
      this.justDragged = true
      const p = this.host.pointFromClient(ev.clientX, ev.clientY)
      this.lngLat = this.host.unproject(p)
      this.update()
      this.emit('drag')
    }
    const up = () => {
      this.wrap.removeEventListener('pointermove', move)
      this.wrap.removeEventListener('pointerup', up)
      this.wrap.removeEventListener('pointercancel', up)
      this.dragging = false
      if (this.justDragged) this.emit('dragend')
    }
    this.wrap.addEventListener('pointermove', move)
    this.wrap.addEventListener('pointerup', up)
    this.wrap.addEventListener('pointercancel', up)
  }
}
