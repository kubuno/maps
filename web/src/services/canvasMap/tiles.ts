// Raster tile store of the Canvas 2D fallback map: LRU cache, bounded concurrency and a
// "newest request first" queue so that tiles of the current view win over stale ones.

import { fetchTileBlob } from '../mapOffline'

const State = { Idle: 0, Loading: 1, Ok: 2, Error: 3 } as const
type State = (typeof State)[keyof typeof State]

export interface TileEntry {
  img: CanvasImageSource | null
  state: State
  wanted: number
  failedAt: number
  url: string
}

const MAX_ACTIVE = 8
const RETRY_MS = 15000

/** URLs served from (or read through) the offline cache; others go through an <img>. */
function usesFetch(url: string): boolean {
  return url.startsWith('kbtile://') || url.startsWith('https://tile.openstreetmap.org/')
}

function loadImage(url: string): Promise<HTMLImageElement> {
  return new Promise((resolve, reject) => {
    const img = new Image()
    img.decoding = 'async'
    img.onload = () => resolve(img)
    img.onerror = () => reject(new Error('tile image error'))
    img.src = url
  })
}

export function imageSize(img: CanvasImageSource): [number, number] {
  if (img instanceof HTMLImageElement) return [img.naturalWidth, img.naturalHeight]
  const s = img as ImageBitmap
  return [s.width, s.height]
}

export class TileStore {
  private entries = new Map<string, TileEntry>()
  private queue: TileEntry[] = []
  private active = 0
  private destroyed = false
  /** Bumped once per rendered frame; tiles wanted in a recent frame are never evicted or dropped. */
  frame = 0

  constructor(private onLoad: () => void, private max = 360) {}

  /** The tile for `url`, starting its download when it is not known yet. */
  request(url: string): TileEntry {
    let e = this.entries.get(url)
    if (e) {
      this.entries.delete(url)      // LRU touch
      this.entries.set(url, e)
      e.wanted = this.frame
      if (e.state === State.Error && performance.now() - e.failedAt > RETRY_MS) this.enqueue(e)
      return e
    }
    e = { img: null, state: State.Idle, wanted: this.frame, failedAt: 0, url }
    this.entries.set(url, e)
    this.enqueue(e)
    this.evict()
    return e
  }

  /** The decoded image for `url` if it is already cached (no download is started). */
  peek(url: string): CanvasImageSource | null {
    const e = this.entries.get(url)
    return e && e.state === State.Ok ? e.img : null
  }

  destroy(): void {
    this.destroyed = true
    this.queue.length = 0
    for (const e of this.entries.values()) this.release(e)
    this.entries.clear()
  }

  private enqueue(e: TileEntry): void {
    e.state = State.Idle
    this.queue.push(e)
    this.pump()
  }

  private pump(): void {
    while (this.active < MAX_ACTIVE && this.queue.length) {
      // Newest wanted first; entries that fell out of view are dropped back to idle.
      let best = -1
      for (let i = 0; i < this.queue.length; i++) {
        if (best < 0 || this.queue[i].wanted > this.queue[best].wanted) best = i
      }
      const e = this.queue.splice(best, 1)[0]
      if (e.wanted < this.frame - 2) { this.entries.delete(e.url); continue }
      this.start(e)
    }
  }

  private start(e: TileEntry): void {
    e.state = State.Loading
    this.active++
    const done = (img: CanvasImageSource | null) => {
      this.active--
      if (this.destroyed) { if (img) this.closeImage(img); return }
      if (img) { e.img = img; e.state = State.Ok } else { e.state = State.Error; e.failedAt = performance.now() }
      this.pump()
      this.onLoad()
    }
    const task = usesFetch(e.url)
      ? fetchTileBlob(e.url).then(b => createImageBitmap(b)).catch(() => loadImage(e.url.replace(/^kbtile:\/\//, '')))
      : loadImage(e.url)
    task.then(done, () => done(null))
  }

  private evict(): void {
    if (this.entries.size <= this.max) return
    for (const [k, e] of this.entries) {
      if (this.entries.size <= this.max) break
      if (e.state === State.Loading || e.wanted >= this.frame - 1) continue
      this.release(e)
      this.entries.delete(k)
    }
  }

  private release(e: TileEntry): void {
    if (e.img) this.closeImage(e.img)
    e.img = null
  }

  private closeImage(img: CanvasImageSource): void {
    if (typeof ImageBitmap !== 'undefined' && img instanceof ImageBitmap) img.close()
  }
}
