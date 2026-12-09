//! `MapView` - the live, interactive map of the Maps mobile app, a host control of the shared renderer
//! (`kubuno_mobile_render::HostControl`).
//!
//! A "slippy map" over the OpenFreeMap vector tiles the web and desktop clients draw, styled with the module's shared
//! engine (`kubuno_maps_core::style`, the Kubuno theme) and rasterised with tiny-skia (see [`crate::tiles`]). The shell
//! routes finger gestures to it (drag to pan, pinch to zoom); it keeps the viewport (centre + zoom), asks the tile store
//! for the cells in view and blits the bitmaps it has, full-bleed behind the screen's floating overlays; tiles that
//! arrive later wake the UI and the next frame shows them. Over the basemap it draws what the app puts on the map: the
//! computed route (with its origin and destination), a GPX track, the selected place's pin, the saved places, and the
//! basemap's place names (placed without overlaps). The data credit is always drawn on top.
//!
//! Nothing here touches the network: the tile store does, in the background, through a provider (OpenFreeMap in the
//! app, fixtures in tests and screenshots).

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;

use kubuno_maps_core::style::ATTRIBUTION;
use kubuno_maps_core::tiles::{mercator_lat, mercator_lng, mercator_x, mercator_y};
use kubuno_mobile_render::{HostCanvas, HostControl, HostElement, HostRect, Rgba};

use crate::tiles::{self, Bitmap, TileKey, TileStore, FALLBACK_LEVELS, MAX_ZOOM, MIN_ZOOM};

/// The Kubuno accent (route line, origin marker), the destination / pin reds and the track violet, from the web theme.
const ACCENT: Rgba = Rgba::rgb(0x1a, 0x73, 0xe8);
const DESTINATION: Rgba = Rgba::rgb(0xea, 0x43, 0x35);
const PIN: Rgba = Rgba::rgb(0xff, 0x37, 0x5f);
const TRACK: Rgba = Rgba::rgb(0x7b, 0x61, 0xff);
/// The land tone shown where no tile has arrived yet.
const LAND: Rgba = Rgba::rgb(0xe6, 0xea, 0xe3);

/// The map zoom the app starts at (city scale), and the one a selected place is brought to when the map is further out.
const START_ZOOM: f64 = 13.0;
const PLACE_ZOOM: f64 = 15.0;
/// The zoom the map keeps while following the user in navigation.
const FOLLOW_ZOOM: f64 = 16.0;
/// The blue dot of the user's position (same blue as the Android system dot), and its translucent accuracy circle.
const ME: Rgba = Rgba::rgb(0x42, 0x85, 0xf4);
const ME_HALO: Rgba = Rgba(0x42, 0x85, 0xf4, 0x33);
/// Metres per equator-circumference: the ground size of the world, to turn an accuracy radius into pixels.
const EQUATOR_M: f64 = 40_075_016.686;
/// The most place names drawn at once.
const MAX_LABELS: usize = 70;

/// The map viewport: `cx`,`cy` is the Mercator centre (0..1, y down) and `zoom` the map zoom (the world is
/// `512 * 2^zoom` design px wide). The density (`dpr`) is the surface's and is applied where pixels are needed.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Viewport {
    cx: f64,
    cy: f64,
    zoom: f64,
}

impl Viewport {
    fn initial() -> Self {
        Viewport { cx: mercator_x(2.3522), cy: mercator_y(48.8566), zoom: START_ZOOM }
    }

    /// Keep the zoom in range and the centre on the map.
    fn clamped(mut self) -> Self {
        self.zoom = self.zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        self.cx = self.cx.clamp(0.0, 1.0);
        self.cy = self.cy.clamp(0.0, 1.0);
        self
    }

    /// A `lon,lat` on a `w`×`h` surface drawn with the world `world` px wide.
    fn project(&self, lon: f64, lat: f64, world: f64, w: f32, h: f32) -> (f32, f32) {
        let sx = f64::from(w) / 2.0 + (mercator_x(lon) - self.cx) * world;
        let sy = f64::from(h) / 2.0 + (mercator_y(lat) - self.cy) * world;
        (sx as f32, sy as f32)
    }
}

/// A geometry: `lon,lat` points.
type Line = Rc<Vec<(f64, f64)>>;

// ── Live overlay (the real view-model's route, track, markers and camera) ────────────────────────────────────────
//
// The app owns no handle to the registered `MapView`, so the live data it draws - the computed route, the track, the
// selected place pin, the saved places, and where to put the camera - lives in this thread-local overlay (UI thread
// only, like the host-control registry). The app sets it from its event handlers; `MapView::paint` reads it; a version
// counter folded into `MapView::version` makes the painter re-rasterise when it changes.

/// A requested camera move, applied once on the next paint (so the user can pan away afterwards).
#[derive(Clone, Copy, Debug, PartialEq)]
enum Camera {
    /// Centre on a point; `zoom` sets the zoom, `min_zoom` only raises it when the map is further out.
    At { lon: f64, lat: f64, zoom: Option<f64>, min_zoom: Option<f64> },
    /// Frame a bounding box `(west, south, east, north)`.
    Fit { w: f64, s: f64, e: f64, n: f64 },
}

#[derive(Default)]
struct Overlay {
    /// The computed route, `(lon, lat)` per point.
    route: Option<Line>,
    /// A GPX track.
    track: Option<Line>,
    /// The selected place pin.
    marker: Option<(f64, f64)>,
    /// The account's saved places.
    saved: Vec<(f64, f64)>,
    /// The user's position `(lon, lat, accuracy radius in metres)`: the blue dot and its accuracy circle.
    me: Option<(f64, f64, f64)>,
    /// The pending camera move and how many were requested (so each is applied exactly once).
    camera: Option<Camera>,
    camera_seq: u64,
    /// Bumped on every change, part of [`MapView::version`].
    version: u64,
}

thread_local! {
    static OVERLAY: RefCell<Overlay> = RefCell::new(Overlay::default());
}

fn overlay_version() -> u64 {
    OVERLAY.with(|o| o.borrow().version)
}

fn with_overlay_mut(f: impl FnOnce(&mut Overlay)) {
    OVERLAY.with(|o| {
        let mut o = o.borrow_mut();
        f(&mut o);
        o.version = o.version.wrapping_add(1);
    });
}

fn move_camera(c: Camera) {
    with_overlay_mut(|o| {
        o.camera = Some(c);
        o.camera_seq += 1;
    });
}

/// Draw `points` (`lon, lat`) as the map's route (on the screens that show the route).
pub fn set_route(points: Vec<(f64, f64)>) {
    with_overlay_mut(|o| o.route = Some(Rc::new(points)));
}

/// Clear the route.
pub fn clear_route() {
    with_overlay_mut(|o| o.route = None);
}

/// Draw `points` (`lon, lat`) as a GPX track.
pub fn set_track(points: Vec<(f64, f64)>) {
    with_overlay_mut(|o| o.track = Some(Rc::new(points)));
}

/// Drop the selected-place pin at `(lon, lat)`.
pub fn set_marker(lon: f64, lat: f64) {
    with_overlay_mut(|o| o.marker = Some((lon, lat)));
}

/// Clear the selected-place pin.
pub fn clear_marker() {
    with_overlay_mut(|o| o.marker = None);
}

/// Show the account's saved places on the map (`(lon, lat)` each). Does nothing when they are the ones already shown.
pub fn set_saved(points: Vec<(f64, f64)>) {
    if OVERLAY.with(|o| o.borrow().saved == points) {
        return;
    }
    with_overlay_mut(|o| o.saved = points);
}

/// Centre the map on `(lon, lat)` (applied once, then the user may pan freely), zooming in to street level when the
/// map is further out.
pub fn focus(lon: f64, lat: f64) {
    move_camera(Camera::At { lon, lat, zoom: None, min_zoom: Some(PLACE_ZOOM) });
}

/// Keep the map on the user while navigating: centre on `(lon, lat)`, at street level or closer (applied once per call).
pub fn follow(lon: f64, lat: f64) {
    move_camera(Camera::At { lon, lat, zoom: None, min_zoom: Some(FOLLOW_ZOOM) });
}

/// Show the user's position (`(lon, lat, accuracy radius in metres)`) as a blue dot with its accuracy circle; `None`
/// removes it. Does nothing when it is the position already shown.
pub fn set_me(me: Option<(f64, f64, f64)>) {
    if OVERLAY.with(|o| o.borrow().me == me) {
        return;
    }
    with_overlay_mut(|o| o.me = me);
}

/// The position the blue dot shows (tests).
#[cfg(test)]
pub(crate) fn me() -> Option<(f64, f64, f64)> {
    OVERLAY.with(|o| o.borrow().me)
}

/// Centre the map on `(lon, lat)` at exactly `zoom` (applied once).
#[cfg(any(test, feature = "preview"))]
pub fn look_at(lon: f64, lat: f64, zoom: f64) {
    move_camera(Camera::At { lon, lat, zoom: Some(zoom), min_zoom: None });
}

/// Frame `points` (`lon, lat`) on the map (applied once). Nothing happens for an empty list.
pub fn fit(points: &[(f64, f64)]) {
    let Some(&(lon0, lat0)) = points.first() else { return };
    let init = (lon0, lat0, lon0, lat0);
    let (w, s, e, n) = points.iter().fold(init, |(w, s, e, n), &(lo, la)| (w.min(lo), s.min(la), e.max(lo), n.max(la)));
    move_camera(Camera::Fit { w, s, e, n });
}

/// Clear the route, the track, the selected pin and any pending camera move (returning to the home map). The saved
/// places stay: they belong to the account, not to a screen.
pub fn clear() {
    with_overlay_mut(|o| {
        o.route = None;
        o.track = None;
        o.marker = None;
        o.camera = None;
    });
}

/// Forget everything the overlay holds, saved places included (signing out).
pub fn clear_all() {
    clear();
    with_overlay_mut(|o| {
        o.saved.clear();
        o.me = None;
    });
}

/// What the map last painted: the viewport, the world size and the surface size (physical px). The app reads it to turn
/// a touch into a point of the map (the long press) and to know where the map is centred (what the explore chips
/// search around).
#[derive(Clone, Copy)]
struct Painted {
    viewport: Viewport,
    world: f64,
    w: f32,
    h: f32,
}

thread_local! {
    static PAINTED: Cell<Option<Painted>> = const { Cell::new(None) };
}

/// Where the map is centred, `(lon, lat)`; `None` before the first paint.
pub fn center() -> Option<(f64, f64)> {
    PAINTED.with(|p| p.get()).map(|p| (mercator_lng(p.viewport.cx), mercator_lat(p.viewport.cy)))
}

/// The point of the map under a touch at `(x, y)` (physical px, the surface's frame), `(lon, lat)`; `None` before the
/// first paint.
pub fn geo_at(x: f32, y: f32) -> Option<(f64, f64)> {
    let p = PAINTED.with(|p| p.get())?;
    let mx = p.viewport.cx + (f64::from(x) - f64::from(p.w) / 2.0) / p.world;
    let my = p.viewport.cy + (f64::from(y) - f64::from(p.h) / 2.0) / p.world;
    Some((mercator_lng(mx), mercator_lat(my)))
}

/// The map zoom last painted (tests and tools).
#[cfg(test)]
pub(crate) fn zoom_level() -> Option<f64> {
    PAINTED.with(|p| p.get()).map(|p| p.viewport.zoom)
}

/// The `MapView` host control (see the module doc). Register it with [`crate::setup`].
pub struct MapView {
    viewport: Cell<Viewport>,
    version: Cell<u64>,
    /// Physical pixels per design pixel of the surface last painted (the viewport itself is density independent).
    dpr: Cell<f32>,
    /// The overlay camera request last applied.
    camera_seen: Cell<u64>,
    store: TileStore,
}

impl Default for MapView {
    fn default() -> Self {
        Self::with_store(default_store())
    }
}

/// The store of the app: OpenFreeMap tiles kept in the app's cache directory. Tests get a store without network.
fn default_store() -> TileStore {
    #[cfg(test)]
    {
        TileStore::new(tiles::NoTiles, None, "fr")
    }
    #[cfg(not(test))]
    {
        TileStore::new(Arc::new(tiles::OpenFreeMap::default()), Some(kubuno_mobile_platform::storage::AppDir::cache()), "fr")
    }
}

impl MapView {
    /// A map drawing the tiles of `store` (see [`TileStore::new`]).
    pub fn with_store(store: TileStore) -> Self {
        Self {
            viewport: Cell::new(Viewport::initial()),
            version: Cell::new(0),
            dpr: Cell::new(2.5),
            camera_seen: Cell::new(0),
            store,
        }
    }

    fn set(&self, v: Viewport) {
        self.viewport.set(v.clamped());
        self.version.set(self.version.get().wrapping_add(1));
    }

    /// Apply a pending camera move once, on the surface `w`×`h`. The viewport changes without bumping the version
    /// (the paint in progress already draws the new one, so it cannot loop).
    fn apply_camera(&self, w: f32, h: f32) {
        let (camera, seq) = OVERLAY.with(|o| {
            let o = o.borrow();
            (o.camera, o.camera_seq)
        });
        if seq == self.camera_seen.get() {
            return;
        }
        self.camera_seen.set(seq);
        let Some(camera) = camera else { return };
        let mut v = self.viewport.get();
        match camera {
            Camera::At { lon, lat, zoom, min_zoom } => {
                v.cx = mercator_x(lon);
                v.cy = mercator_y(lat);
                if let Some(z) = zoom {
                    v.zoom = z;
                }
                if let Some(z) = min_zoom {
                    v.zoom = v.zoom.max(z);
                }
            }
            Camera::Fit { w: lo_w, s, e, n } => {
                v.cx = (mercator_x(lo_w) + mercator_x(e)) / 2.0;
                v.cy = (mercator_y(s) + mercator_y(n)) / 2.0;
                // The part of the screen the floating cards leave free: about 70% of the width, 30% of the height.
                let span_x = (mercator_x(e) - mercator_x(lo_w)).max(1e-7);
                let span_y = (mercator_y(s) - mercator_y(n)).abs().max(1e-7);
                let dpr = f64::from(self.dpr.get());
                let fit_x = f64::from(w) * 0.7 / (span_x * 512.0 * dpr);
                let fit_y = f64::from(h) * 0.3 / (span_y * 512.0 * dpr);
                v.zoom = fit_x.min(fit_y).log2().min(MAX_ZOOM - 1.0);
                // The top card and, more, the bottom sheet cover the screen: frame the content with its centre at about a third of the height.
                v.cy += 0.15 * f64::from(h) / (512.0 * dpr * v.zoom.exp2());
            }
        }
        self.viewport.set(v.clamped());
    }

    /// Blit what the store has for the cells in view, coarsest first so exact cells end up on top; returns the exact
    /// ones (their labels are drawn).
    fn draw_tiles(&self, canvas: &mut HostCanvas<'_, '_>, v: Viewport, world: f64, d: f32) -> Vec<(TileKey, Arc<Bitmap>)> {
        let (w, h) = (canvas.width(), canvas.height());
        let g = tiles::grid_zoom(v.zoom);
        let px = tiles::bitmap_px(d);
        let cell_px = (world / f64::from(1u32 << g)) as f32;
        // Ask for the visible cells and a half-cell margin (so a pan finds its tiles ready), nearest first.
        self.store.want(&tiles::cells_in_view(g, v.cx, v.cy, world, w, h, cell_px * 0.5), px, d);
        let visible = tiles::cells_in_view(g, v.cx, v.cy, world, w, h, 0.0);
        let mut exact: Vec<(TileKey, Arc<Bitmap>)> = Vec::new();
        let mut stand_ins: Vec<(TileKey, Arc<Bitmap>)> = Vec::new();
        let mut seen: HashSet<TileKey> = HashSet::new();
        for &cell in &visible {
            if let Some(b) = self.store.bitmap(cell) {
                exact.push((cell, b));
                continue;
            }
            // Missing: a coarser cell covers it (zooming in, offline), else the four finer ones (zooming out).
            let coarser = (1..=FALLBACK_LEVELS).filter_map(|up| cell.ancestor(up)).find_map(|a| self.store.bitmap(a).map(|b| (a, b)));
            match coarser {
                Some((a, b)) => {
                    if seen.insert(a) {
                        stand_ins.push((a, b));
                    }
                }
                None => {
                    for child in cell.children() {
                        if let Some(b) = self.store.bitmap(child) {
                            if seen.insert(child) {
                                stand_ins.push((child, b));
                            }
                        }
                    }
                }
            }
        }
        stand_ins.sort_by_key(|(k, _)| k.z);
        for (key, b) in stand_ins.iter().chain(exact.iter()) {
            let (sx, sy, size) = tiles::cell_rect(*key, v.cx, v.cy, world, w, h);
            canvas.draw_image(&b.pixmap, sx, sy, size / px as f32);
        }
        exact
    }

    /// The basemap's place names of the exact cells, most important first, skipping any that would overlap one already
    /// placed.
    fn draw_labels(&self, canvas: &mut HostCanvas<'_, '_>, exact: &[(TileKey, Arc<Bitmap>)], v: Viewport, world: f64, d: f32) {
        if !canvas.has_font() {
            return;
        }
        let (w, h) = (canvas.width(), canvas.height());
        let mut candidates = Vec::new();
        for (key, b) in exact {
            let (sx, sy, size) = tiles::cell_rect(*key, v.cx, v.cy, world, w, h);
            for l in &b.labels {
                let (x, y) = (sx + l.at[0] * size, sy + l.at[1] * size);
                if x > -50.0 && x < w + 50.0 && y > -20.0 && y < h + 20.0 {
                    candidates.push((l, x, y));
                }
            }
        }
        candidates.sort_by_key(|(l, _, _)| l.priority);
        let mut placed: Vec<(f32, f32, f32, f32)> = Vec::new();
        for (l, x, y) in candidates {
            if placed.len() >= MAX_LABELS {
                break;
            }
            let px = l.size * d;
            let tw = canvas.text_width(&l.text, px, l.bold);
            let (x0, y0, x1, y1) = (x - tw / 2.0 - 4.0 * d, y - px * 0.6, x + tw / 2.0 + 4.0 * d, y + px * 0.6);
            if placed.iter().any(|&(a, b, c, e)| x0 < c && x1 > a && y0 < e && y1 > b) {
                continue;
            }
            placed.push((x0, y0, x1, y1));
            let (tx, ty) = (x - tw / 2.0, y + px * 0.35);
            let halo = Rgba(l.halo.r, l.halo.g, l.halo.b, l.halo.a);
            let o = 1.3 * d;
            for (dx, dy) in [(-o, 0.0), (o, 0.0), (0.0, -o), (0.0, o)] {
                canvas.draw_text(&l.text, tx + dx, ty + dy, px, halo, l.bold);
            }
            canvas.draw_text(&l.text, tx, ty, px, Rgba(l.color.r, l.color.g, l.color.b, l.color.a), l.bold);
        }
    }
}

impl HostControl for MapView {
    /// The map fills the whole screen behind the search bar, the sheets and the buttons.
    fn is_background(&self) -> bool {
        true
    }

    fn paint(&self, canvas: &mut HostCanvas<'_, '_>, el: &HostElement<'_>, _rect: HostRect) {
        // Full-bleed: the whole surface, behind the system bars too.
        let (sw, sh) = (canvas.width(), canvas.height());
        let d = canvas.dpr();
        self.dpr.set(d);
        self.apply_camera(sw, sh);
        canvas.fill_rect(0.0, 0.0, sw, sh, 0.0, LAND);
        let v = self.viewport.get();
        let world = tiles::world_px(v.zoom, d);
        PAINTED.with(|p| p.set(Some(Painted { viewport: v, world, w: sw, h: sh })));
        let exact = self.draw_tiles(canvas, v, world, d);
        self.draw_labels(canvas, &exact, v, world, d);

        let (route, track, marker, saved, me) = OVERLAY.with(|o| {
            let o = o.borrow();
            (o.route.clone(), o.track.clone(), o.marker, o.saved.clone(), o.me)
        });
        let project = |&(lo, la): &(f64, f64)| v.project(lo, la, world, sw, sh);
        let on_route_screen = el.attr("Route").as_deref() == Some("true");
        if let Some(track) = track {
            let pts: Vec<(f32, f32)> = track.iter().map(project).collect();
            if pts.len() >= 2 {
                canvas.stroke_polyline(&pts, 9.0 * d, Rgba::WHITE);
                canvas.stroke_polyline(&pts, 5.5 * d, TRACK);
                if let (Some(&(ox, oy)), Some(&(dx, dy))) = (pts.first(), pts.last()) {
                    canvas.fill_circle(ox, oy, 8.0 * d, Rgba::WHITE);
                    canvas.fill_circle(ox, oy, 5.5 * d, TRACK);
                    canvas.fill_circle(dx, dy, 8.0 * d, Rgba::WHITE);
                    canvas.fill_circle(dx, dy, 5.5 * d, DESTINATION);
                }
            }
        }
        if on_route_screen {
            if let Some(route) = route {
                let pts: Vec<(f32, f32)> = route.iter().map(project).collect();
                if pts.len() >= 2 {
                    canvas.stroke_polyline(&pts, 11.0 * d, Rgba::WHITE);
                    canvas.stroke_polyline(&pts, 7.0 * d, ACCENT);
                }
                if let (Some(&(ox, oy)), Some(&(dx, dy))) = (pts.first(), pts.last()) {
                    canvas.fill_circle(ox, oy, 9.0 * d, Rgba::WHITE);
                    canvas.fill_circle(ox, oy, 6.0 * d, ACCENT);
                    canvas.fill_circle(dx, dy, 9.0 * d, Rgba::WHITE);
                    canvas.fill_circle(dx, dy, 6.0 * d, DESTINATION);
                }
            }
        } else {
            // Saved places: a small round badge; the selected place's pin goes over them.
            for pt in &saved {
                let (x, y) = project(pt);
                if x > -20.0 && x < sw + 20.0 && y > -20.0 && y < sh + 20.0 {
                    canvas.fill_circle(x, y, 11.0 * d, Rgba::WHITE);
                    canvas.fill_circle(x, y, 9.0 * d, PIN);
                    canvas.draw_icon("Bookmark", x - 7.0 * d, y - 7.0 * d, 14.0 * d, 14.0 * d, 11.0 * d, Rgba::WHITE);
                }
            }
            if let Some(m) = marker {
                // A selected place: its pin, its tip at the projected point.
                let (px, py) = project(&m);
                let s = 48.0 * d;
                canvas.draw_icon("MapPin", px - s / 2.0, py - s, s, s, s, PIN);
            }
        }
        // The user's position goes on top of everything but the data credit, on every screen.
        if let Some((lon, lat, accuracy)) = me {
            let (x, y) = project(&(lon, lat));
            if x > -200.0 * d && x < sw + 200.0 * d && y > -200.0 * d && y < sh + 200.0 * d {
                // Ground metres per physical pixel at this latitude and zoom.
                let metres_per_px = lat.to_radians().cos() * EQUATOR_M / world;
                let radius = if accuracy.is_finite() && metres_per_px > 0.0 { (accuracy / metres_per_px) as f32 } else { 0.0 };
                if radius > 12.0 * d {
                    canvas.fill_circle(x, y, radius.min(sw.max(sh)), ME_HALO);
                }
                canvas.fill_circle(x, y, 11.0 * d, Rgba::WHITE);
                canvas.fill_circle(x, y, 8.0 * d, ME);
            }
        }
    }

    /// The data credit chip at the bottom-left, above the gesture inset - drawn after the overlays so it is always
    /// visible (the basemap is OpenStreetMap data, served by OpenFreeMap, as OpenMapTiles).
    fn paint_overlay(&self, canvas: &mut HostCanvas<'_, '_>) {
        if !canvas.has_font() || canvas.width() <= 0.0 || canvas.height() <= 0.0 {
            return;
        }
        let d = canvas.dpr();
        let px = 9.5 * d;
        let pad = 4.0 * d;
        let tw = canvas.text_width(ATTRIBUTION, px, false);
        let bx = 6.0 * d;
        let bh = px + 2.0 * pad;
        let by = canvas.height() - canvas.bottom_inset() - bh - 6.0 * d;
        canvas.fill_rect(bx, by, bx + tw + 2.0 * pad, by + bh, 3.0 * d, Rgba(0xff, 0xff, 0xff, 0xe0));
        canvas.draw_text(ATTRIBUTION, bx + pad, by + pad + px * 0.82, px, Rgba::rgb(0x5f, 0x63, 0x68), false);
    }

    fn version(&self) -> u64 {
        // The viewport, the live overlay and the tile store: any of them changing re-rasterises the map.
        self.version.get().wrapping_mul(31).wrapping_add(overlay_version()).wrapping_mul(31).wrapping_add(self.store.version())
    }

    fn pan(&self, dx: f32, dy: f32) {
        let mut v = self.viewport.get();
        let world = tiles::world_px(v.zoom, self.dpr.get());
        v.cx -= f64::from(dx) / world;
        v.cy -= f64::from(dy) / world;
        self.set(v);
    }

    /// Pinch-zoom about the focus point, keeping that point fixed under the fingers.
    fn zoom(&self, factor: f32, focus_x: f32, focus_y: f32, w: f32, h: f32) {
        if factor <= 0.0 || !factor.is_finite() {
            return;
        }
        let mut v = self.viewport.get();
        let dpr = self.dpr.get();
        let fx = f64::from(focus_x) - f64::from(w) / 2.0;
        let fy = f64::from(focus_y) - f64::from(h) / 2.0;
        let before = tiles::world_px(v.zoom, dpr);
        let (fmx, fmy) = (v.cx + fx / before, v.cy + fy / before);
        v.zoom = (v.zoom + f64::from(factor).log2()).clamp(MIN_ZOOM, MAX_ZOOM);
        let after = tiles::world_px(v.zoom, dpr);
        v.cx = fmx - fx / after;
        v.cy = fmy - fy / after;
        self.set(v);
    }

    fn reset(&self) {
        self.set(Viewport::initial());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pinch_keeps_the_focus_point_fixed_and_respects_the_zoom_range() {
        let map = MapView::default();
        let (w, h) = (1080.0, 2340.0);
        let before = map.viewport.get();
        let focus = (300.0_f32, 900.0_f32);
        let dpr = map.dpr.get();
        let geo = |v: Viewport| {
            let world = tiles::world_px(v.zoom, dpr);
            (v.cx + (f64::from(focus.0) - w / 2.0) / world, v.cy + (f64::from(focus.1) - h / 2.0) / world)
        };
        let v0 = map.version();
        map.zoom(1.5, focus.0, focus.1, w as f32, h as f32);
        let after = map.viewport.get();
        assert!(map.version() != v0, "a gesture bumps the version");
        assert!(after.zoom > before.zoom);
        let (a, b) = (geo(before), geo(after));
        assert!((a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9, "focus stays under the fingers");
        for _ in 0..40 {
            map.zoom(2.0, w as f32 / 2.0, h as f32 / 2.0, w as f32, h as f32);
        }
        assert!((map.viewport.get().zoom - MAX_ZOOM).abs() < 1e-9, "zoom is capped");
        for _ in 0..40 {
            map.zoom(0.5, w as f32 / 2.0, h as f32 / 2.0, w as f32, h as f32);
        }
        assert!((map.viewport.get().zoom - MIN_ZOOM).abs() < 1e-9, "zoom-out is capped");
        map.reset();
        assert_eq!(map.viewport.get(), Viewport::initial().clamped());
    }

    #[test]
    fn a_drag_moves_the_centre_by_the_finger_distance() {
        let map = MapView::default();
        let v = map.viewport.get();
        let world = tiles::world_px(v.zoom, map.dpr.get());
        map.pan(100.0, -50.0);
        let after = map.viewport.get();
        assert!((after.cx - (v.cx - 100.0 / world)).abs() < 1e-12);
        assert!((after.cy - (v.cy + 50.0 / world)).abs() < 1e-12);
        // Dragging far past the poles keeps the centre on the map.
        for _ in 0..200 {
            map.pan(0.0, 5000.0);
        }
        assert!(map.viewport.get().cy >= 0.0);
    }

    #[test]
    fn the_camera_requests_centre_zoom_and_fit() {
        let map = MapView::default();
        clear();
        look_at(2.3522, 48.8566, 12.0);
        map.apply_camera(1080.0, 2340.0);
        let v = map.viewport.get();
        assert!((v.zoom - 12.0).abs() < 1e-9 && (mercator_lng(v.cx) - 2.3522).abs() < 1e-6);
        // The same request is not applied twice: the user may pan away.
        map.pan(300.0, 0.0);
        let panned = map.viewport.get();
        map.apply_camera(1080.0, 2340.0);
        assert_eq!(map.viewport.get(), panned);
        // `focus` only zooms in.
        focus(2.30, 48.80);
        map.apply_camera(1080.0, 2340.0);
        assert!((map.viewport.get().zoom - PLACE_ZOOM).abs() < 1e-9);
        // `fit` frames a track: a 5 km line fits the free part of the screen, centred on its middle.
        fit(&[(2.30, 48.85), (2.36, 48.85)]);
        map.apply_camera(1080.0, 2340.0);
        let v = map.viewport.get();
        assert!((mercator_lng(v.cx) - 2.33).abs() < 1e-6);
        let world = tiles::world_px(v.zoom, map.dpr.get());
        let span = (mercator_x(2.36) - mercator_x(2.30)) * world;
        assert!(span <= 1080.0 * 0.7 + 1.0 && span > 1080.0 * 0.3, "the line spans {span} px");
        clear();
    }

    /// A provider serving the fixture tile of Paris (zoom 11) and nothing else.
    struct Paris;

    impl tiles::TileProvider for Paris {
        fn fetch(&self, key: TileKey) -> tiles::FetchFuture {
            Box::pin(async move { (key == TileKey { z: 11, x: 1037, y: 704 }).then(|| crate::raster::tests::PARIS_Z11.to_vec()) })
        }
    }

    /// How many distinct colours the map band of the home screen (between the chips and the sheet) shows.
    fn colours_in_map_band(pm: &kubuno_mobile_render::tiny_skia::Pixmap) -> usize {
        let w = pm.width() as usize;
        let mut seen = HashSet::new();
        for y in 300..650usize {
            for x in 0..w {
                let i = (y * w + x) * 4;
                if let Some(px) = pm.data().get(i..i + 4) {
                    seen.insert([px[0], px[1], px[2], px[3]]);
                }
            }
        }
        seen.len()
    }

    #[test]
    fn the_map_draws_the_tiles_its_store_fetches_and_shows_them_when_they_arrive() {
        let store = TileStore::new(Paris, None, "fr");
        kubuno_mobile_render::register_host_control("MapView", MapView::with_store(store.clone()));
        clear_all();
        look_at(2.3522, 48.8566, 12.0);
        let render = || kubuno_mobile_render::render_view(crate::HOME, 540, 1170, None, None).expect("render");
        assert_eq!(colours_in_map_band(&render()), 1, "before any tile arrives the map is the plain land tone");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        let mut colours = 0;
        while std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(40));
            colours = colours_in_map_band(&render());
            if colours > 30 {
                break;
            }
        }
        assert!(colours > 30, "the styled tile shows ({colours} colours)");
        assert_eq!(zoom_level(), Some(12.0));
        // Where a touch lands on the map is where the map says it is: the surface centre is the camera centre.
        let (lon, lat) = geo_at(270.0, 585.0).expect("painted");
        assert!((lon - 2.3522).abs() < 1e-4 && (lat - 48.8566).abs() < 1e-4, "{lon} {lat}");
        clear_all();
    }

    #[test]
    fn overlay_changes_bump_the_map_version() {
        let map = MapView::default();
        let v0 = map.version();
        set_marker(2.35, 48.85);
        assert!(map.version() != v0);
        let v1 = map.version();
        set_saved(vec![(2.35, 48.85)]);
        assert!(map.version() != v1);
        let v2 = map.version();
        set_saved(vec![(2.35, 48.85)]);
        assert_eq!(map.version(), v2, "unchanged saved places do not repaint");
        clear_all();
    }
}
