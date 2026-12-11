// Single creation point for every map of the module: MapLibre (WebGL) when it can start,
// otherwise the Canvas 2D fallback. The failure is detected by the constructor throwing,
// never by user-agent sniffing.

import maplibregl from 'maplibre-gl'
import { CanvasMap } from './CanvasMap'

export interface CreateMapResult {
  /** Typed as MapLibre's map; in fallback mode it is a `CanvasMap` implementing the used subset. */
  map: maplibregl.Map
  /** False when the fallback engine is in use (no 3D, globe, hillshade or vector styles). */
  webgl: boolean
}

export interface CreateMapExtras {
  /** Minimum zoom of the fallback engine only (MapLibre keeps its own `minZoom`). */
  fallbackMinZoom?: number
}

export function createMap(options: maplibregl.MapOptions, extras: CreateMapExtras = {}): CreateMapResult {
  try {
    return { map: new maplibregl.Map(options), webgl: true }
  } catch (err) {
    console.warn('[maps] WebGL unavailable, using the 2D fallback map:', err)
  }
  // A failed MapLibre constructor may have left its own DOM and class in the container.
  const el = typeof options.container === 'string' ? document.getElementById(options.container) : options.container
  if (el) {
    el.replaceChildren()
    el.classList.remove('maplibregl-map', 'maplibregl-interactive')
  }
  const center = options.center
  const fallback = new CanvasMap({
    container: options.container,
    style: options.style,
    center: center ?? undefined,
    zoom: options.zoom,
    minZoom: extras.fallbackMinZoom ?? options.minZoom ?? undefined,
    maxZoom: options.maxZoom ?? undefined,
    interactive: options.interactive,
  })
  return { map: fallback as unknown as maplibregl.Map, webgl: false }
}
