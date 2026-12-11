// Engine-neutral Marker / Popup. Call sites construct them before they know which engine
// the map uses, so these facades defer the real object (MapLibre's or the Canvas 2D
// fallback's) until `addTo(map)`.

import maplibregl from 'maplibre-gl'
import { CanvasMap } from './CanvasMap'
import { CanvasMarker, CanvasPopup, type Anchor } from './overlay'
import type { LngLatLike } from './geo'

export interface KitMarkerOptions {
  element?: HTMLElement
  color?: string
  anchor?: Anchor
  draggable?: boolean
  rotationAlignment?: 'map' | 'viewport' | 'auto'
}

export interface KitPopupOptions {
  closeButton?: boolean
  closeOnClick?: boolean
  offset?: number
  maxWidth?: string
}

type Content = { kind: 'html' | 'text'; value: string } | { kind: 'dom'; value: Node } | null

export class Popup {
  private content: Content = null
  private ll: LngLatLike | null = null
  private canvas: CanvasPopup | null = null
  private gl: maplibregl.Popup | null = null

  constructor(private opts: KitPopupOptions = {}) {}

  setLngLat(ll: LngLatLike): this { this.ll = ll; this.canvas?.setLngLat(ll); this.gl?.setLngLat(ll as maplibregl.LngLatLike); return this }
  setHTML(html: string): this { this.content = { kind: 'html', value: html }; this.canvas?.setHTML(html); this.gl?.setHTML(html); return this }
  setText(text: string): this { this.content = { kind: 'text', value: text }; this.canvas?.setText(text); this.gl?.setText(text); return this }
  setDOMContent(node: Node): this { this.content = { kind: 'dom', value: node }; this.canvas?.setDOMContent(node); this.gl?.setDOMContent(node); return this }

  addTo(map: maplibregl.Map): this {
    const impl = this.implFor(map)
    if (impl instanceof CanvasPopup) impl.addTo(map as unknown as CanvasMap)
    else impl.addTo(map)
    return this
  }

  remove(): this { this.canvas?.remove(); this.gl?.remove(); return this }

  /** The engine popup for `map`, created on first use and filled with the stored state. */
  implFor(map: maplibregl.Map): CanvasPopup | maplibregl.Popup {
    const isCanvas = (map as unknown) instanceof CanvasMap
    const p = isCanvas
      ? (this.canvas ??= new CanvasPopup(this.opts))
      : (this.gl ??= new maplibregl.Popup(this.opts))
    const c = this.content
    if (c?.kind === 'html') p.setHTML(c.value)
    else if (c?.kind === 'text') p.setText(c.value)
    else if (c?.kind === 'dom') p.setDOMContent(c.value)
    if (this.ll) p.setLngLat(this.ll as maplibregl.LngLatLike)
    return p
  }
}

export class Marker {
  private ll: LngLatLike | null = null
  private popup: Popup | null = null
  private draggable: boolean
  private handlers: Array<[string, () => void]> = []
  private impl: CanvasMarker | maplibregl.Marker | null = null

  constructor(private opts: KitMarkerOptions = {}) { this.draggable = !!opts.draggable }

  setLngLat(ll: LngLatLike): this { this.ll = ll; this.impl?.setLngLat(ll as maplibregl.LngLatLike); return this }
  getLngLat(): { lng: number; lat: number } {
    if (this.impl) return this.impl.getLngLat()
    const l = this.ll
    if (!l) return { lng: 0, lat: 0 }
    return Array.isArray(l) ? { lng: l[0], lat: l[1] } : 'lng' in l ? { lng: l.lng, lat: l.lat } : { lng: l.lon, lat: l.lat }
  }
  setPopup(p: Popup | null): this { this.popup = p; return this }
  setDraggable(d: boolean): this { this.draggable = d; this.impl?.setDraggable(d); return this }
  on(type: string, fn: () => void): this { this.handlers.push([type, fn]); return this }
  getElement(): HTMLElement | undefined { return this.impl?.getElement() ?? this.opts.element }

  addTo(map: maplibregl.Map): this {
    this.remove()
    if ((map as unknown) instanceof CanvasMap) {
      const m = new CanvasMarker({ ...this.opts, draggable: this.draggable })
      for (const [t, f] of this.handlers) m.on(t, f)
      if (this.ll) m.setLngLat(this.ll)
      if (this.popup) m.setPopup(this.popup.implFor(map) as CanvasPopup)
      m.addTo(map as unknown as CanvasMap)
      this.impl = m
    } else {
      const m = new maplibregl.Marker({ ...this.opts, draggable: this.draggable })
      for (const [t, f] of this.handlers) m.on(t as 'dragend', f)
      if (this.ll) m.setLngLat(this.ll as maplibregl.LngLatLike)
      if (this.popup) m.setPopup(this.popup.implFor(map) as maplibregl.Popup)
      m.addTo(map)
      this.impl = m
    }
    return this
  }

  remove(): this { this.impl?.remove(); this.impl = null; return this }
}
