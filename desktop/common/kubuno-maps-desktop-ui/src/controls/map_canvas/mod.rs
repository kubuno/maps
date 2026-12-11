//! `MapCanvas` - the live map surface, drawn natively (Direct2D, so the GPU rasterises it - never a web view).
//!
//! Each basemap of the layers panel draws from a tile source of the portable [`TileStore`] (background download,
//! memory + disk cache), created when first shown:
//! - « Plan » and « Clair »: the OpenFreeMap vector tiles (the very data the web basemap draws), painted with the
//!   module's shared native style (`kubuno_maps_core::style`) in the Kubuno or the light palette;
//! - « Relief » (OpenTopoMap) and « Satellite » (Esri imagery, plus Esri's place names when labels are on): raster
//!   tiles of the shared catalogue, drawn as images;
//! - « Hors ligne »: the vector map from the disk cache only, never the network.
//!
//! The labels of the vector basemaps are placed over all tiles (most important first, never overlapping, never cut by
//! the edge); the saved places are dots under the labels and the picked place a pin over them (the places panel sets
//! both, [`MapCanvas::set_markers`]), and the basemap's attribution is drawn last. While a tile downloads, an already cached ancestor stands
//! in, scaled up, so the view is never blank. The pointer pans the map (drag) and zooms it about the pointer (wheel);
//! the camera and the layer choice are the shared [`MapView`] the toolbar and the layers panel read and write.
//!
//! This module is the control itself (state, the paint sequence, the pointer input); the painting pieces are its
//! submodules: `tiles` (the layer kinds, the tile grid, one tile's painting), `labels` (label collection and
//! placement) and `markers` (the projection of a place and the pin).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use kubuno_desktop::ui::graphics::{Brush, Color, Font, FontStyle, PointF, StringFormat};
use kubuno_desktop::ui::{Canvas, Rect, Size};
use kubuno_desktop::views::component::{Control, ControlCore, EventCx, PaintEventCx};
use kubuno_desktop::views::events::{MouseButton, MouseEventArgs};

use kubuno_maps_core::basemap::BaseMap;
use kubuno_maps_core::geo::LngLat;
use kubuno_maps_core::style::{self, Palette, Rgba};
use kubuno_maps_desktop_common::state::MapView;
use kubuno_maps_desktop_common::tile_store::{Source, TileData, TileStore};

use crate::controls::model::Shared;

mod labels;
mod markers;
mod tiles;

use markers::{draw_pin, project};
use tiles::{color, draw_tile, grid, Layer, LayerSpec};

/// How many ancestor levels may stand in for a tile still downloading.
const ANCESTOR_LEVELS: u8 = 5;
/// Wheel zoom per notch, in zoom levels.
const WHEEL_ZOOM: f64 = 0.5;

/// A tile hook shared by every store: called from a worker thread when a tile arrives.
type Notify = Arc<dyn Fn() + Send + Sync>;

/// The live map surface (see the module doc).
#[derive(kubuno_desktop::views::component::Component, Default)]
#[kubuno(extends = Control, overrides(Control))]
#[category("Maps")]
#[toolbox(icon = "map")]
pub struct MapCanvas {
    base: ControlCore,
    model: Option<Shared>,
    /// The tile stores by key (`vector`, `vector-offline`, or a raster source id), created when first needed.
    stores: HashMap<&'static str, TileStore>,
    notify: Option<Notify>,
    cache_dir: Option<PathBuf>,
    /// The pointer position of an ongoing drag.
    drag: Option<(f32, f32)>,
    /// Called after the user moved the camera (the window refreshes its read-out).
    on_camera: Option<Box<dyn Fn()>>,
    /// The saved places, drawn as dots.
    saved: Vec<LngLat>,
    /// The picked place, drawn as a pin.
    pin: Option<LngLat>,
}

impl MapCanvas {
    /// Shares the window's map view state; repaints when the state changes.
    pub fn set_model(&mut self, model: Shared) {
        self.model = Some(model);
        self.invalidate();
    }

    /// Where tiles are cached, and the hook told (from a worker thread) when one arrives.
    pub fn set_tile_source(&mut self, cache_dir: Option<PathBuf>, notify: impl Fn() + Send + Sync + 'static) {
        self.cache_dir = cache_dir;
        self.notify = Some(Arc::new(notify));
        self.stores.clear();
        self.invalidate();
    }

    /// Called after each camera move made with the pointer.
    pub fn set_on_camera(&mut self, f: impl Fn() + 'static) {
        self.on_camera = Some(Box::new(f));
    }

    /// The places marked on the map: the saved ones (dots) and the picked one (a pin).
    pub fn set_markers(&mut self, saved: Vec<LngLat>, pin: Option<LngLat>) {
        self.saved = saved;
        self.pin = pin;
        self.invalidate();
    }

    /// The screen box of the pin (labels keep out of it; the saved-place dots lie under the labels instead, so a dot
    /// never hides a city name).
    fn pin_box(&self, view: &MapView, b: Rect) -> Vec<Rect> {
        self.pin.and_then(|p| project(view, b, p)).map(|(x, y)| Rect::new(x - 12.0, y - 38.0, x + 12.0, y + 3.0)).into_iter().collect()
    }

    fn camera_moved(&mut self) {
        self.invalidate();
        if let Some(f) = &self.on_camera {
            f();
        }
    }

    /// Start the store behind `key` if it is not running yet.
    fn ensure_store(&mut self, key: &'static str, source: Source, offline: bool) {
        let (Some(notify), dir) = (self.notify.clone(), self.cache_dir.clone()) else { return };
        self.stores.entry(key).or_insert_with(|| TileStore::new(source, offline, dir, move || notify()));
    }

    /// The layers of `basemap` (bottom first) and its attribution.
    fn layers(basemap: BaseMap, labels: bool) -> (Vec<LayerSpec>, String) {
        let vector_attribution = style::ATTRIBUTION.to_string();
        match basemap {
            BaseMap::Default => (vec![("vector", Source::Vector, false, Layer::Vector(&Palette::KUBUNO))], vector_attribution),
            BaseMap::Light => (vec![("vector", Source::Vector, false, Layer::Vector(&Palette::LIGHT))], vector_attribution),
            BaseMap::Offline => (vec![("vector-offline", Source::Vector, true, Layer::Vector(&Palette::KUBUNO))], vector_attribution),
            BaseMap::Terrain | BaseMap::Satellite => {
                let sources = basemap.raster_sources();
                let layers = sources
                    .iter()
                    .filter(|s| labels || !s.is_reference)
                    .map(|s| (s.id, Source::Raster(*s), false, Layer::Raster))
                    .collect();
                let attribution = sources.iter().find(|s| !s.is_reference).map_or_else(String::new, |s| s.attribution.to_string());
                (layers, attribution)
            }
        }
    }
}

impl Control for MapCanvas {
    fn get_preferred_size(&self, _canvas: &dyn Canvas, proposed: Size) -> Size {
        proposed
    }

    fn on_paint(&mut self, e: &mut PaintEventCx<'_>) {
        let b = e.clip_rectangle;
        let Some(model) = self.model.clone() else {
            e.graphics.fill_rectangle(Brush::solid(color(style::background(&Palette::KUBUNO))), b);
            e.raise(self, "OnPaint");
            return;
        };
        let view = model.borrow().clone();
        let (layers, attribution) = Self::layers(view.basemap, view.labels);
        for (key, source, offline, _) in &layers {
            self.ensure_store(key, *source, *offline);
        }
        let g = e.graphics;
        let (w, h) = (b.right - b.left, b.bottom - b.top);
        let land = match layers.first() {
            Some((_, _, _, Layer::Vector(p))) => style::background(p),
            _ => Rgba::hex("#2b2f36"),
        };
        g.fill_rectangle(Brush::solid(color(land)), b);
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        let state = g.save();
        g.set_clip(b);
        let zoom = view.zoom as f32;

        let mut drawn: Vec<(Arc<TileData>, f32, f32, f32)> = Vec::new();
        for (key, source, _, layer) in &layers {
            let Some(store) = self.stores.get(key) else { continue };
            let grid = grid(&view, b, *source);
            store.set_wanted(&grid.tiles.iter().map(|t| t.0).collect::<Vec<_>>());
            for &(tk, ox, oy) in &grid.tiles {
                if let Some(data) = store.tile(tk) {
                    draw_tile(g, &data, *layer, zoom, ox, oy, grid.ts, None);
                    if matches!(layer, Layer::Vector(_)) {
                        drawn.push((data, ox, oy, grid.ts));
                    }
                    continue;
                }
                // Stand-in: the nearest cached ancestor, scaled up and clipped to this tile.
                for k in 1..=ANCESTOR_LEVELS.min(grid.z) {
                    let parent = (grid.z - k, tk.1 >> k, tk.2 >> k);
                    let Some(data) = store.tile(parent) else { continue };
                    let (scale, mask) = ((1u32 << k) as f32, (1u32 << k) - 1);
                    let (sx, sy) = ((tk.1 & mask) as f32, (tk.2 & mask) as f32);
                    let inner = g.save();
                    g.set_clip(Rect::new(ox.max(b.left), oy.max(b.top), (ox + grid.ts).min(b.right), (oy + grid.ts).min(b.bottom)));
                    match &*data {
                        TileData::Vector(_) => draw_tile(g, &data, *layer, zoom, ox - sx * grid.ts, oy - sy * grid.ts, grid.ts * scale, None),
                        TileData::Raster(_) => {
                            // The part of the parent image this tile covers, stretched over it.
                            let part = 256.0 / scale;
                            let src = Rect::new(sx * part, sy * part, (sx + 1.0) * part, (sy + 1.0) * part);
                            draw_tile(g, &data, *layer, zoom, ox, oy, grid.ts, Some(src));
                        }
                    }
                    g.restore(inner);
                    break;
                }
            }
        }

        // The saved places (the one under the pin is the pin), under the labels.
        let marker_fill = Brush::solid(Color::rgb(0x1a, 0x73, 0xe8));
        let white = Brush::solid(Color::rgb(0xff, 0xff, 0xff));
        for &p in self.saved.iter().filter(|&&p| Some(p) != self.pin) {
            if let Some((x, y)) = project(&view, b, p) {
                g.fill_ellipse(white.clone(), Rect::new(x - 7.0, y - 7.0, x + 7.0, y + 7.0));
                g.fill_ellipse(marker_fill.clone(), Rect::new(x - 5.0, y - 5.0, x + 5.0, y + 5.0));
            }
        }

        // Labels of the vector basemaps, over every tile, most important first, never overlapping or cut.
        if view.labels {
            let palette = match layers.first() {
                Some((_, _, _, Layer::Vector(p))) => *p,
                _ => &Palette::KUBUNO,
            };
            // The pin comes first: a label never hides it.
            labels::draw(g, b, zoom, palette, &drawn, self.pin_box(&view, b));
        }

        // The picked place, over the labels.
        if let Some((x, y)) = self.pin.and_then(|p| project(&view, b, p)) {
            draw_pin(g, x, y);
        }

        // Offline: say why some areas stay empty.
        let format = StringFormat::default();
        if view.basemap == BaseMap::Offline {
            let font = Font::with_dip("Segoe UI", 12.0, FontStyle::REGULAR);
            let text = crate::Resources::offline_hint().to_string();
            let size = g.measure_string(&text, &font, None, &format);
            let chip = Rect::new(b.left + 12.0, b.top + 12.0, b.left + size.width + 32.0, b.top + size.height + 20.0);
            g.fill_rounded_rectangle(Brush::solid(Color::argb(0xee, 0xff, 0xff, 0xff)), chip, 8.0);
            g.draw_string_at(&text, &font, Brush::solid(Color::rgb(0x3c, 0x40, 0x43)), PointF::new(chip.left + 10.0, chip.top + 4.0));
        }

        // The data attribution, bottom-right, always on top.
        let font = Font::with_dip("Segoe UI", 11.0, FontStyle::REGULAR);
        let size = g.measure_string(&attribution, &font, None, &format);
        let chip = Rect::new(b.right - size.width - 14.0, b.bottom - size.height - 8.0, b.right - 4.0, b.bottom - 4.0);
        g.fill_rounded_rectangle(Brush::solid(Color::argb(0xd8, 0xff, 0xff, 0xff)), chip, 4.0);
        g.draw_string_at(&attribution, &font, Brush::solid(Color::rgb(0x5f, 0x63, 0x68)), PointF::new(chip.left + 5.0, chip.top + 2.0));

        g.restore(state);
        e.raise(self, "OnPaint");
    }

    fn on_mouse_down(&mut self, e: &mut EventCx<'_, MouseEventArgs>) {
        if e.args().button == MouseButton::Left {
            self.drag = Some((e.args().x, e.args().y));
        }
    }

    fn on_mouse_move(&mut self, e: &mut EventCx<'_, MouseEventArgs>) {
        let (x, y) = (e.args().x, e.args().y);
        let Some((lx, ly)) = self.drag else { return };
        self.drag = Some((x, y));
        if let Some(model) = &self.model {
            model.borrow_mut().pan_px(f64::from(x - lx), f64::from(y - ly));
        }
        self.camera_moved();
    }

    fn on_mouse_up(&mut self, _e: &mut EventCx<'_, MouseEventArgs>) {
        self.drag = None;
    }

    fn on_mouse_wheel(&mut self, e: &mut EventCx<'_, MouseEventArgs>) {
        let a = *e.args();
        let s = self.size();
        if let Some(model) = &self.model {
            // Wheel up (negative notches, web convention) zooms in.
            model.borrow_mut().zoom_about(-f64::from(a.delta) * WHEEL_ZOOM, f64::from(a.x), f64::from(a.y), f64::from(s.width), f64::from(s.height));
        }
        self.camera_moved();
    }
}
