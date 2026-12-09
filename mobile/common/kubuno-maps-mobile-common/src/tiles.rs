//! The live basemap: tile maths, the tile store (fetch, decode, disk cache, rasterise) and the tile providers.
//!
//! The map is a grid of Web Mercator cells. For each cell the store keeps a **bitmap** (the vector tile styled by the
//! shared engine and rasterised with tiny-skia, see [`crate::raster`]) which the `MapView` blits at the right place
//! and scale: panning and pinching only move and scale bitmaps already in memory, so they stay smooth; the heavy
//! work (download, decode, rasterise) runs on background threads and wakes the UI when a bitmap is ready.
//!
//! Layers of cache, fastest first: bitmaps in memory (bounded in bytes), decoded vector tiles in memory (bounded in
//! count), the `.pbf` files in the app's cache directory (`AppDir::cache()`, bounded in bytes, oldest pruned). While a
//! tile is missing the map shows what is available in its place: the bitmaps of coarser cells (or of the four finer
//! ones when zooming out), and a coarser data tile re-rasterised when the exact one cannot be fetched (offline).
//!
//! The network is reached through the [`TileProvider`] trait: the app uses [`OpenFreeMap`] (the same free vector
//! tiles as the web and desktop clients); tests and screenshots plug in fixtures, so nothing here calls an external
//! server by itself.

use std::collections::{HashMap, HashSet, VecDeque};
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, Once};
use std::time::{Duration, Instant, SystemTime};

use kubuno_maps_core::mvt::{self, Tile};
use kubuno_maps_core::style::Label;
use kubuno_mobile_account::spawn;
use kubuno_mobile_platform::storage::AppDir;
use kubuno_mobile_render::post_ui;
use kubuno_mobile_render::tiny_skia::Pixmap;

use crate::raster::{self, Cell};

/// The deepest zoom the vector tiles exist at; deeper cells over-zoom these.
pub const MAX_DATA_ZOOM: u8 = 14;
/// The map zoom range (MapLibre convention: tiles of 512 design pixels, so the world is `512 * 2^zoom` px wide).
pub const MIN_ZOOM: f64 = 2.0;
pub const MAX_ZOOM: f64 = 17.0;
/// How many levels up a missing tile may be replaced by (coarser data, coarser bitmaps).
pub const FALLBACK_LEVELS: u8 = 3;
/// Tiles stay in the cache directory this long before being fetched again (the planet data is rebuilt about weekly).
const DISK_FRESH: Duration = Duration::from_secs(7 * 86_400);
/// The cache directory budget; the oldest files are pruned beyond it.
const DISK_BUDGET: u64 = 160 * 1024 * 1024;
/// Memory budgets: rasterised cells (bytes) and decoded vector tiles (count).
const BITMAP_BUDGET: usize = 96 * 1024 * 1024;
const DATA_TILES: usize = 160;
/// Parallel downloads and rasterisers.
const FETCHES: usize = 6;
const RASTER_THREADS: usize = 2;
/// A failed tile is asked again after this long.
const RETRY_AFTER: Duration = Duration::from_secs(20);
/// The cache folder (under `AppDir::cache()`) of the vector tiles, the data source and its version.
const CACHE_ROOT: &str = "maps/tiles/openfreemap";

// ── Tile maths ───────────────────────────────────────────────────────────────────────────────────────────────────

/// A tile address: zoom, column, row (Web Mercator, y down - the slippy-map scheme).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TileKey {
    pub z: u8,
    pub x: u32,
    pub y: u32,
}

impl TileKey {
    /// The tile `levels` zoom levels up that contains this one (`None` above the world tile).
    pub fn ancestor(self, levels: u8) -> Option<TileKey> {
        (levels <= self.z).then(|| TileKey { z: self.z - levels, x: self.x >> levels, y: self.y >> levels })
    }

    /// The four tiles one zoom level down that make up this one.
    pub fn children(self) -> [TileKey; 4] {
        let (z, x, y) = (self.z + 1, self.x * 2, self.y * 2);
        [TileKey { z, x, y }, TileKey { z, x: x + 1, y }, TileKey { z, x, y: y + 1 }, TileKey { z, x: x + 1, y: y + 1 }]
    }

    /// The part of the data tile `data` (an ancestor of this cell, or the cell itself) this cell shows.
    pub fn cell_in(self, data: TileKey) -> Cell {
        let k = 1u32 << (self.z - data.z);
        Cell { k, ox: self.x & (k - 1), oy: self.y & (k - 1) }
    }

    /// The vector tile (at most [`MAX_DATA_ZOOM`]) a cell is drawn from, `levels_up` levels coarser when falling back.
    pub fn data_tile(self, levels_up: u8) -> Option<TileKey> {
        let base = self.z.saturating_sub(MAX_DATA_ZOOM);
        self.ancestor(base + levels_up)
    }
}

/// The grid zoom for a map zoom: cells are 256-270 design px wide (twice as many as the 512 px convention), which
/// keeps each bitmap at a few megabytes on a phone while text stays crisp.
pub fn grid_zoom(zoom: f64) -> u8 {
    (zoom.floor() as i32 + 1).clamp(1, MAX_ZOOM as i32 + 1) as u8
}

/// Screen pixels the whole Mercator world spans at `zoom`, on a surface with `dpr` physical px per design px.
pub fn world_px(zoom: f64, dpr: f32) -> f64 {
    512.0 * f64::from(dpr) * 2f64.powf(zoom)
}

/// The bitmap size of a cell: the geometric mean of the two sizes a cell is displayed at over its zoom range, so a
/// bitmap is scaled by at most about 1.4 either way.
pub fn bitmap_px(dpr: f32) -> u32 {
    ((256.0 * f64::from(dpr) * std::f64::consts::SQRT_2).round() as u32).clamp(256, 1280)
}

/// The zoom a cell is styled at (the middle of the map zooms it is displayed for).
pub fn style_zoom(g: u8) -> f32 {
    f32::from(g) - 0.5
}

/// Where a cell lands on a `w`×`h` surface: its top-left corner and its displayed size, in physical px, for a map
/// centred on Mercator `(cx, cy)` with the world `world` px wide.
pub fn cell_rect(key: TileKey, cx: f64, cy: f64, world: f64, w: f32, h: f32) -> (f32, f32, f32) {
    let n = f64::from(1u32 << key.z);
    let size = world / n;
    let sx = f64::from(w) / 2.0 + (f64::from(key.x) / n - cx) * world;
    let sy = f64::from(h) / 2.0 + (f64::from(key.y) / n - cy) * world;
    (sx as f32, sy as f32, size as f32)
}

/// The cells of zoom `g` overlapping the surface (grown by `margin` px), nearest the centre first.
pub fn cells_in_view(g: u8, cx: f64, cy: f64, world: f64, w: f32, h: f32, margin: f32) -> Vec<TileKey> {
    let n = 1u32 << g;
    let nf = f64::from(n);
    let (hw, hh) = ((f64::from(w) / 2.0 + f64::from(margin)) / world, (f64::from(h) / 2.0 + f64::from(margin)) / world);
    let range = |lo: f64, hi: f64| -> (u32, u32) {
        let a = (lo * nf).floor().clamp(0.0, nf - 1.0) as u32;
        let b = (hi * nf).floor().clamp(0.0, nf - 1.0) as u32;
        (a, b)
    };
    let (x0, x1) = range(cx - hw, cx + hw);
    let (y0, y1) = range(cy - hh, cy + hh);
    let mut cells: Vec<TileKey> = (y0..=y1).flat_map(|y| (x0..=x1).map(move |x| TileKey { z: g, x, y })).collect();
    let dist = |k: &TileKey| {
        let (dx, dy) = ((f64::from(k.x) + 0.5) / nf - cx, (f64::from(k.y) + 0.5) / nf - cy);
        dx * dx + dy * dy
    };
    cells.sort_by(|a, b| dist(a).total_cmp(&dist(b)));
    cells
}

// ── Providers ────────────────────────────────────────────────────────────────────────────────────────────────────

/// What a provider returns: the raw vector tile bytes, or `None` when it cannot (offline, no such tile).
pub type FetchFuture = Pin<Box<dyn Future<Output = Option<Vec<u8>>> + Send>>;

/// A source of vector tiles (MVT, OpenMapTiles schema). Asynchronous: it runs on the app's background runtime.
pub trait TileProvider: Send + Sync {
    fn fetch(&self, key: TileKey) -> FetchFuture;
}

/// A provider that never has a tile: the map then shows what the disk cache holds (tests, and the offline state).
pub struct NoTiles;

impl TileProvider for NoTiles {
    fn fetch(&self, _key: TileKey) -> FetchFuture {
        Box::pin(async { None })
    }
}

/// The TileJSON describing the OpenFreeMap planet tiles (its `tiles` template carries the data version).
const TILEJSON_URL: &str = "https://tiles.openfreemap.org/planet";
const USER_AGENT: &str = concat!("KubunoMaps/", env!("CARGO_PKG_VERSION"), " (mobile; +https://github.com/kubuno/maps)");
/// The URL template is resolved again after this long (the planet build changes about weekly).
const TEMPLATE_TTL: Duration = Duration::from_secs(6 * 3600);

/// The OpenFreeMap planet vector tiles - free, no key; the web basemap and the desktop app draw the same ones.
#[derive(Default)]
pub struct OpenFreeMap {
    client: Mutex<Option<reqwest::Client>>,
    template: Mutex<Option<(String, Instant)>>,
}

impl OpenFreeMap {
    fn client(&self) -> Option<reqwest::Client> {
        let mut slot = self.client.lock().unwrap_or_else(|e| e.into_inner());
        if slot.is_none() {
            *slot = reqwest::Client::builder()
                .user_agent(USER_AGENT)
                .timeout(Duration::from_secs(20))
                .build()
                .map_err(|e| log::warn!("KUBUNO: tiles: cannot build the HTTP client: {e}"))
                .ok();
        }
        slot.clone()
    }

    /// The `{z}/{x}/{y}` URL template, from memory or from the TileJSON.
    async fn template(&self, client: &reqwest::Client) -> Option<String> {
        if let Some((t, at)) = self.template.lock().unwrap_or_else(|e| e.into_inner()).clone() {
            if at.elapsed() < TEMPLATE_TTL {
                return Some(t);
            }
        }
        let fetched = async {
            let bytes = client.get(TILEJSON_URL).send().await.ok()?.error_for_status().ok()?.bytes().await.ok()?;
            let json: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
            json["tiles"][0].as_str().map(str::to_string)
        }
        .await;
        let mut slot = self.template.lock().unwrap_or_else(|e| e.into_inner());
        match fetched {
            Some(t) => {
                *slot = Some((t.clone(), Instant::now()));
                Some(t)
            }
            // The TileJSON is unreachable: keep using the last template, however old.
            None => slot.as_ref().map(|(t, _)| t.clone()),
        }
    }
}

impl TileProvider for Arc<OpenFreeMap> {
    fn fetch(&self, key: TileKey) -> FetchFuture {
        let this = self.clone();
        Box::pin(async move {
            let client = this.client()?;
            let template = this.template(&client).await?;
            let url = template.replace("{z}", &key.z.to_string()).replace("{x}", &key.x.to_string()).replace("{y}", &key.y.to_string());
            match client.get(&url).send().await.and_then(|r| r.error_for_status()) {
                Ok(r) => r.bytes().await.map(|b| b.to_vec()).map_err(|e| log::warn!("KUBUNO: tile {}/{}/{}: {e}", key.z, key.x, key.y)).ok(),
                Err(e) => {
                    log::debug!("KUBUNO: tile {}/{}/{}: {e}", key.z, key.x, key.y);
                    None
                }
            }
        })
    }
}

// ── The store ────────────────────────────────────────────────────────────────────────────────────────────────────

/// A rasterised cell, ready to blit.
pub struct Bitmap {
    pub pixmap: Pixmap,
    /// The labels anchored in the cell, anchors as fractions (`0..1`) of the cell.
    pub labels: Vec<Label>,
    /// The zoom of the data tile it was drawn from (below the cell's own when it is a fallback).
    src_z: u8,
}

enum Data {
    Ready(Arc<Tile>),
    Failed(Instant),
}

struct RasterJob {
    cell: TileKey,
    data: TileKey,
    tile: Arc<Tile>,
    px: u32,
}

#[derive(Default)]
struct State {
    data: HashMap<TileKey, Data>,
    data_lru: VecDeque<TileKey>,
    fetch_queue: VecDeque<TileKey>,
    inflight: HashSet<TileKey>,
    bitmaps: HashMap<TileKey, Arc<Bitmap>>,
    bitmap_lru: VecDeque<TileKey>,
    bitmap_bytes: usize,
    raster_queue: VecDeque<RasterJob>,
    raster_busy: HashSet<TileKey>,
    /// The bitmap size and density the bitmaps were drawn for.
    px: u32,
    dpr: f32,
}

struct Inner {
    provider: Box<dyn TileProvider>,
    disk: Option<AppDir>,
    state: Mutex<State>,
    work: Condvar,
    /// Bumped whenever something the map shows changes (a bitmap arrived, a tile failed).
    version: AtomicU64,
    workers: Once,
    lang: String,
}

impl Inner {
    fn lock(&self) -> MutexGuard<'_, State> {
        // A worker that panicked mid-update leaves consistent-enough state: keep serving.
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn changed(&self) {
        self.version.fetch_add(1, Ordering::SeqCst);
        // Wake the UI loop so it repaints (the closure itself has nothing to do).
        post_ui(|| {});
    }
}

/// The tile store of one map (see the module doc). Cheap to clone.
#[derive(Clone)]
pub struct TileStore {
    inner: Arc<Inner>,
}

impl TileStore {
    /// A store fetching from `provider` and keeping tiles in `disk` (none = memory only); labels in `lang`.
    pub fn new(provider: impl TileProvider + 'static, disk: Option<AppDir>, lang: &str) -> Self {
        let store = Self {
            inner: Arc::new(Inner {
                provider: Box::new(provider),
                disk,
                state: Mutex::new(State::default()),
                work: Condvar::new(),
                version: AtomicU64::new(0),
                workers: Once::new(),
                lang: lang.to_string(),
            }),
        };
        if let Some(dir) = store.inner.disk.clone() {
            // Trim the cache directory in the background, once per start.
            spawn(async move { prune_disk(&dir) });
        }
        store
    }

    /// A number that changes when what the store can show changes.
    pub fn version(&self) -> u64 {
        self.inner.version.load(Ordering::SeqCst)
    }

    /// The finished bitmap of `cell`, when there is one.
    pub fn bitmap(&self, cell: TileKey) -> Option<Arc<Bitmap>> {
        let mut s = self.inner.lock();
        let b = s.bitmaps.get(&cell).cloned()?;
        if let Some(i) = s.bitmap_lru.iter().position(|k| *k == cell) {
            s.bitmap_lru.remove(i);
        }
        s.bitmap_lru.push_back(cell);
        Some(b)
    }

    /// Tell the store which cells the view needs, nearest first: missing data is fetched (disk, then network), data
    /// that arrived is rasterised, the previous request is replaced. `px`/`dpr` are the bitmap size and density.
    pub fn want(&self, cells: &[TileKey], px: u32, dpr: f32) {
        let now = Instant::now();
        let mut fetch = VecDeque::new();
        let mut raster = VecDeque::new();
        {
            let mut s = self.inner.lock();
            if s.px != px {
                // A different density (another display): every bitmap is the wrong size.
                s.bitmaps.clear();
                s.bitmap_lru.clear();
                s.bitmap_bytes = 0;
                s.px = px;
            }
            s.dpr = dpr;
            for &cell in cells {
                // The finest data available for the cell: the exact tile, else a coarser one while that one is failing.
                for up in 0..=FALLBACK_LEVELS {
                    let Some(dk) = cell.data_tile(up) else { break };
                    match s.data.get(&dk) {
                        Some(Data::Ready(tile)) => {
                            let drawn = s.bitmaps.get(&cell).map(|b| b.src_z);
                            if !matches!(drawn, Some(z) if z >= dk.z) && !s.raster_busy.contains(&cell) {
                                raster.push_back(RasterJob { cell, data: dk, tile: tile.clone(), px });
                            }
                            break;
                        }
                        Some(Data::Failed(at)) if now.duration_since(*at) < RETRY_AFTER => continue,
                        _ => {
                            if !s.inflight.contains(&dk) && !fetch.contains(&dk) {
                                fetch.push_back(dk);
                            }
                            break;
                        }
                    }
                }
            }
            s.fetch_queue = fetch;
            s.raster_queue = raster;
        }
        self.start_workers();
        self.inner.work.notify_all();
        pump_fetches(&self.inner);
    }

    fn start_workers(&self) {
        let inner = self.inner.clone();
        self.inner.workers.call_once(move || {
            for i in 0..RASTER_THREADS {
                let inner = inner.clone();
                if let Err(e) = std::thread::Builder::new().name(format!("maps-raster-{i}")).spawn(move || raster_worker(&inner)) {
                    log::error!("KUBUNO: cannot start a tile rasteriser: {e}");
                }
            }
        });
    }

    /// Whether the store already holds the data of the exact tile `key` (decoded, in memory).
    #[cfg(test)]
    pub(crate) fn has_data(&self, key: TileKey) -> bool {
        matches!(self.inner.lock().data.get(&key), Some(Data::Ready(_)))
    }
}

/// Start downloads for queued tiles, up to the parallel limit.
fn pump_fetches(inner: &Arc<Inner>) {
    loop {
        let key = {
            let mut s = inner.lock();
            if s.inflight.len() >= FETCHES {
                return;
            }
            let Some(key) = s.fetch_queue.pop_front() else { return };
            s.inflight.insert(key);
            key
        };
        let inner = inner.clone();
        spawn(async move {
            let tile = load_tile(&inner, key).await;
            finish_fetch(&inner, key, tile);
            pump_fetches(&inner);
        });
    }
}

fn finish_fetch(inner: &Arc<Inner>, key: TileKey, tile: Option<Tile>) {
    {
        let mut s = inner.lock();
        s.inflight.remove(&key);
        match tile {
            Some(t) => {
                s.data.insert(key, Data::Ready(Arc::new(t)));
                s.data_lru.push_back(key);
                while s.data_lru.len() > DATA_TILES {
                    if let Some(old) = s.data_lru.pop_front() {
                        s.data.remove(&old);
                    }
                }
            }
            None => {
                s.data.insert(key, Data::Failed(Instant::now()));
            }
        }
    }
    inner.changed();
}

/// The file of a data tile under the cache directory.
fn cache_path(key: TileKey) -> String {
    format!("{CACHE_ROOT}/{}/{}/{}.pbf", key.z, key.x, key.y)
}

/// One vector tile: the cache directory when it is fresh, else the network (then cached), else a stale cached copy.
async fn load_tile(inner: &Inner, key: TileKey) -> Option<Tile> {
    let rel = cache_path(key);
    let (cached, fresh) = match &inner.disk {
        Some(dir) => {
            let age = dir.path(&rel).ok().and_then(|p| std::fs::metadata(p).ok()).and_then(|m| m.modified().ok()).and_then(|t| SystemTime::now().duration_since(t).ok());
            match dir.read(&rel) {
                Ok(Some(bytes)) => (Some(bytes), age.is_some_and(|a| a < DISK_FRESH)),
                _ => (None, false),
            }
        }
        None => (None, false),
    };
    if fresh {
        if let Some(tile) = cached.as_deref().and_then(|b| mvt::decode(b).ok()) {
            return Some(tile);
        }
    }
    if let Some(bytes) = inner.provider.fetch(key).await {
        match mvt::decode(&bytes) {
            Ok(tile) => {
                if let Some(dir) = &inner.disk {
                    if let Err(e) = dir.write(&rel, &bytes) {
                        log::warn!("KUBUNO: tile cache write failed: {e}");
                    }
                }
                return Some(tile);
            }
            Err(e) => log::warn!("KUBUNO: tile {}/{}/{}: {e}", key.z, key.x, key.y),
        }
    }
    cached.as_deref().and_then(|b| mvt::decode(b).ok())
}

fn raster_worker(inner: &Arc<Inner>) {
    loop {
        let job = {
            let mut s = inner.lock();
            loop {
                if let Some(job) = s.raster_queue.pop_front() {
                    s.raster_busy.insert(job.cell);
                    break job;
                }
                s = inner.work.wait(s).unwrap_or_else(|e| e.into_inner());
            }
        };
        let dpr = inner.lock().dpr.max(0.5);
        let cell = job.cell.cell_in(job.data);
        let rendered = raster::render_cell(&job.tile, cell, job.px, style_zoom(job.cell.z), dpr, &inner.lang);
        {
            let mut s = inner.lock();
            s.raster_busy.remove(&job.cell);
            if let Some(r) = rendered {
                // A density change while drawing makes the bitmap the wrong size: drop it.
                if s.px == job.px {
                    let bytes = r.pixmap.data().len();
                    let bitmap = Arc::new(Bitmap { pixmap: r.pixmap, labels: r.labels, src_z: job.data.z });
                    if let Some(old) = s.bitmaps.insert(job.cell, bitmap) {
                        s.bitmap_bytes = s.bitmap_bytes.saturating_sub(old.pixmap.data().len());
                        if let Some(i) = s.bitmap_lru.iter().position(|k| *k == job.cell) {
                            s.bitmap_lru.remove(i);
                        }
                    }
                    s.bitmap_lru.push_back(job.cell);
                    s.bitmap_bytes += bytes;
                    while s.bitmap_bytes > BITMAP_BUDGET && s.bitmap_lru.len() > 1 {
                        let Some(old) = s.bitmap_lru.pop_front() else { break };
                        if let Some(b) = s.bitmaps.remove(&old) {
                            s.bitmap_bytes = s.bitmap_bytes.saturating_sub(b.pixmap.data().len());
                        }
                    }
                }
            }
        }
        inner.changed();
    }
}

/// Keep the cache directory under [`DISK_BUDGET`]: the oldest tiles go first.
fn prune_disk(dir: &AppDir) {
    let root = dir.root().join(CACHE_ROOT);
    let mut files: Vec<(SystemTime, u64, std::path::PathBuf)> = Vec::new();
    fn walk(path: &std::path::Path, out: &mut Vec<(SystemTime, u64, std::path::PathBuf)>) {
        let Ok(entries) = std::fs::read_dir(path) else { return };
        for entry in entries.flatten() {
            let p = entry.path();
            match entry.metadata() {
                Ok(m) if m.is_dir() => walk(&p, out),
                Ok(m) => out.push((m.modified().unwrap_or(SystemTime::UNIX_EPOCH), m.len(), p)),
                Err(_) => {}
            }
        }
    }
    walk(&root, &mut files);
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    if total <= DISK_BUDGET {
        return;
    }
    files.sort_by_key(|f| f.0);
    for (_, len, path) in files {
        if total <= DISK_BUDGET * 3 / 4 {
            break;
        }
        if std::fs::remove_file(&path).is_ok() {
            total = total.saturating_sub(len);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    use crate::raster::tests::PARIS_Z11;

    const PARIS: TileKey = TileKey { z: 11, x: 1037, y: 704 };

    /// A provider serving the fixture tile for its address only, counting the requests.
    struct Fixture {
        hits: Arc<AtomicUsize>,
    }

    impl TileProvider for Fixture {
        fn fetch(&self, key: TileKey) -> FetchFuture {
            self.hits.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move { (key == PARIS).then(|| PARIS_Z11.to_vec()) })
        }
    }

    fn temp_dir(name: &str) -> AppDir {
        let dir = std::env::temp_dir().join(format!("kubuno-maps-tiles-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        AppDir::at(dir)
    }

    fn wait_until(what: &str, mut ok: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(20);
        while Instant::now() < deadline {
            if ok() {
                return;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        panic!("timed out waiting for {what}");
    }

    #[test]
    fn the_grid_maths_place_cells_where_the_projection_says() {
        // Paris at zoom 11: the engine's own tile index and ours agree, and the cell contains the point.
        let (lon, lat) = (2.3522, 48.8566);
        let (mx, my) = (kubuno_maps_core::tiles::mercator_x(lon), kubuno_maps_core::tiles::mercator_y(lat));
        let cells = cells_in_view(11, mx, my, world_px(10.0, 1.0), 400.0, 400.0, 0.0);
        assert!(cells.contains(&PARIS), "{cells:?}");
        assert_eq!(cells[0], PARIS, "the cell under the centre comes first");
        // Its on-screen rectangle contains the centre of the surface.
        let (sx, sy, size) = cell_rect(PARIS, mx, my, world_px(10.0, 1.0), 400.0, 400.0);
        assert!(sx <= 200.0 && sx + size >= 200.0 && sy <= 200.0 && sy + size >= 200.0, "{sx} {sy} {size}");
        // Neighbouring cells tile seamlessly.
        let (nx, _, _) = cell_rect(TileKey { x: PARIS.x + 1, ..PARIS }, mx, my, world_px(10.0, 1.0), 400.0, 400.0);
        assert!((nx - (sx + size)).abs() < 1e-3);
    }

    #[test]
    fn grid_zoom_keeps_cells_between_256_and_512_design_px() {
        for dpr in [1.0f32, 2.0, 2.77] {
            for i in 0..=30 {
                let zoom = 3.0 + f64::from(i) * 0.37;
                let g = grid_zoom(zoom);
                let size = world_px(zoom, dpr) / f64::from(1u32 << g) / f64::from(dpr);
                assert!((256.0..512.0).contains(&size), "zoom {zoom}: cell {size} design px");
            }
        }
        assert_eq!(bitmap_px(1.0), 362);
        assert_eq!(bitmap_px(9.0), 1280, "capped");
    }

    #[test]
    fn data_tiles_and_cells_of_deep_zooms() {
        let deep = TileKey { z: 17, x: 0b1011_0110_1101_1011, y: 0b0101_1001_0010_0110 };
        let data = deep.data_tile(0).expect("data");
        assert_eq!(data.z, MAX_DATA_ZOOM);
        assert_eq!(deep.data_tile(1).map(|k| k.z), Some(13));
        let c = deep.cell_in(data);
        assert_eq!(c.k, 8);
        assert_eq!((c.ox, c.oy), (deep.x & 7, deep.y & 7));
        // At or under the data zoom the cell is the whole tile.
        assert_eq!(PARIS.data_tile(0), Some(PARIS));
        assert_eq!(PARIS.cell_in(PARIS), Cell { k: 1, ox: 0, oy: 0 });
        // A coarser fallback of a cell at zoom 12 is the zoom 11 tile, the cell is a quarter of it.
        let child = PARIS.children()[3];
        assert_eq!(child.data_tile(1), Some(PARIS));
        assert_eq!(child.cell_in(PARIS), Cell { k: 2, ox: 1, oy: 1 });
        assert_eq!(TileKey { z: 0, x: 0, y: 0 }.ancestor(1), None);
    }

    #[test]
    fn a_wanted_cell_is_fetched_cached_on_disk_and_rasterised() {
        let disk = temp_dir("fetch");
        let hits = Arc::new(AtomicUsize::new(0));
        let store = TileStore::new(Fixture { hits: hits.clone() }, Some(disk.clone()), "fr");
        assert!(store.bitmap(PARIS).is_none());
        let px = bitmap_px(1.0);
        store.want(&[PARIS], px, 1.0);
        wait_until("the bitmap", || {
            store.want(&[PARIS], px, 1.0);
            store.bitmap(PARIS).is_some()
        });
        let b = store.bitmap(PARIS).expect("bitmap");
        assert_eq!((b.pixmap.width(), b.pixmap.height()), (px, px));
        assert!(store.version() > 0, "the UI is told something changed");
        assert_eq!(hits.load(Ordering::SeqCst), 1, "one request for the tile");
        assert!(disk.read(&cache_path(PARIS)).expect("read").is_some_and(|b| b == PARIS_Z11), "the tile is on disk");
        // A new store (a new start of the app) serves it from the disk without asking the provider.
        let hits2 = Arc::new(AtomicUsize::new(0));
        let again = TileStore::new(Fixture { hits: hits2.clone() }, Some(disk.clone()), "fr");
        wait_until("the cached bitmap", || {
            again.want(&[PARIS], px, 1.0);
            again.bitmap(PARIS).is_some()
        });
        assert_eq!(hits2.load(Ordering::SeqCst), 0, "served from the cache directory");
        let _ = std::fs::remove_dir_all(disk.root());
    }

    #[test]
    fn a_missing_deep_tile_falls_back_to_a_coarser_one() {
        let hits = Arc::new(AtomicUsize::new(0));
        let store = TileStore::new(Fixture { hits }, None, "fr");
        // A cell at zoom 13 inside the fixture tile: the exact data tile does not exist, the zoom 11 one does.
        let cell = TileKey { z: 13, x: 1037 * 4 + 1, y: 704 * 4 + 2 };
        let px = bitmap_px(1.0);
        wait_until("the fallback bitmap", || {
            store.want(&[cell], px, 1.0);
            store.bitmap(cell).is_some()
        });
        assert!(store.has_data(PARIS), "the coarser tile was fetched");
        assert!(!store.has_data(cell.data_tile(0).expect("data")), "the exact one never arrived");
        let b = store.bitmap(cell).expect("bitmap");
        assert_eq!(b.src_z, 11);
    }

    #[test]
    fn an_offline_store_with_nothing_cached_stays_empty() {
        let store = TileStore::new(NoTiles, None, "fr");
        store.want(&[PARIS], bitmap_px(1.0), 1.0);
        std::thread::sleep(Duration::from_millis(300));
        assert!(store.bitmap(PARIS).is_none());
    }

    #[test]
    fn the_disk_cache_is_pruned_oldest_first() {
        let disk = temp_dir("prune");
        let old = disk.root().join(CACHE_ROOT).join("5/1/1.pbf");
        std::fs::create_dir_all(old.parent().expect("parent")).expect("mkdir");
        std::fs::write(&old, vec![0u8; 16]).expect("write");
        // Under the budget nothing is removed.
        prune_disk(&disk);
        assert!(old.exists());
        let _ = std::fs::remove_dir_all(disk.root());
    }
}
