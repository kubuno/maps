//! How the tiles of a layer reach the screen: the layer kinds, the grid of the tiles covering the view, and the
//! painting of one tile (vector geometry through the window's `Graphics`, or a raster image).

use kubuno_desktop::ui::graphics::{Brush, Color, FillMode, Graphics, GraphicsPath, Image, LineCap, LineJoin, Pen, PointF};
use kubuno_desktop::ui::Rect;

use kubuno_maps_core::mvt::Point;
use kubuno_maps_core::style::{self, Palette, Rgba, TileCanvas};
use kubuno_maps_desktop_common::state::MapView;
use kubuno_maps_desktop_common::tile_store::{Source, TileData, TileKey};

/// How the tiles of one layer are painted.
#[derive(Clone, Copy)]
pub(super) enum Layer {
    /// Vector tiles in a palette; their labels are collected.
    Vector(&'static Palette),
    /// Raster images.
    Raster,
}

/// One layer of a basemap: its store key, source, whether it is offline, and how it is painted.
pub(super) type LayerSpec = (&'static str, Source, bool, Layer);

pub(super) fn color(c: Rgba) -> Color {
    Color::argb(c.a, c.r, c.g, c.b)
}

/// Paints one vector tile through the window's `Graphics`: tile-normalised geometry scaled to `size` DIP at `(ox, oy)`.
struct D2dTile<'g, 'a> {
    g: &'g Graphics<'a>,
    ox: f32,
    oy: f32,
    size: f32,
}

impl D2dTile<'_, '_> {
    fn pt(&self, p: Point) -> PointF {
        PointF::new(self.ox + p[0] * self.size, self.oy + p[1] * self.size)
    }

    fn rings(&self, polygons: &[Vec<Vec<Point>>]) -> GraphicsPath {
        let mut path = GraphicsPath::new().with_fill_mode(FillMode::Alternate);
        for ring in polygons.iter().flatten().filter(|r| r.len() >= 3) {
            let pts: Vec<PointF> = ring.iter().map(|&p| self.pt(p)).collect();
            path.add_polygon(&pts);
        }
        path
    }
}

impl TileCanvas for D2dTile<'_, '_> {
    fn fill_polygons(&mut self, c: Rgba, polygons: &[Vec<Vec<Point>>]) {
        let path = self.rings(polygons);
        if !path.is_empty() {
            self.g.fill_path(Brush::solid(color(c)), &path);
        }
    }

    fn stroke_lines(&mut self, c: Rgba, width: f32, lines: &[Vec<Point>]) {
        let mut path = GraphicsPath::new();
        for line in lines.iter().filter(|l| l.len() >= 2) {
            path.move_to(self.pt(line[0]));
            for &p in &line[1..] {
                path.line_to(self.pt(p));
            }
        }
        if !path.is_empty() {
            let pen = Pen::new(color(c), width).with_caps(LineCap::Round).with_join(LineJoin::Round);
            self.g.draw_path(&pen, &path);
        }
    }

    fn stroke_polygons(&mut self, c: Rgba, width: f32, polygons: &[Vec<Vec<Point>>]) {
        let path = self.rings(polygons);
        if !path.is_empty() {
            self.g.draw_path(&Pen::new(color(c), width), &path);
        }
    }
}

/// The tiles of one source covering the view: their level, size on screen and positions, nearest the centre first.
pub(super) struct Grid {
    pub z: u8,
    pub ts: f32,
    pub tiles: Vec<(TileKey, f32, f32)>,
}

pub(super) fn grid(view: &MapView, b: Rect, source: Source) -> Grid {
    let (w, h) = (f64::from(b.right - b.left), f64::from(b.bottom - b.top));
    // A 256-px tile at level z+1 covers what a 512-px one does at z: pick the level shown at ≥ 1:1 (crisp), capped
    // at the deepest the source has (deeper views over-zoom it).
    let level = view.zoom + (512.0 / source.tile_size()).log2();
    let z = (level.floor().max(0.0) as u8).min(source.max_zoom());
    let n = 1i64 << z;
    let ts = MapView::world_size(view.zoom) / n as f64;
    let (cx, cy) = view.center_px();
    let (left, top) = (cx - w / 2.0, cy - h / 2.0);
    let (x0, x1) = ((left / ts).floor() as i64, ((left + w) / ts).floor() as i64);
    let (y0, y1) = (((top / ts).floor() as i64).max(0), (((top + h) / ts).floor() as i64).min(n - 1));
    let (mx, my) = ((x0 + x1) as f64 / 2.0, (y0 + y1) as f64 / 2.0);
    let mut tiles: Vec<(f64, (TileKey, f32, f32))> = (y0..=y1)
        .flat_map(|ty| (x0..=x1).map(move |tx| (tx, ty)))
        .map(|(tx, ty)| {
            let key = (z, tx.rem_euclid(n) as u32, ty as u32);
            let ox = b.left + (tx as f64 * ts - left) as f32;
            let oy = b.top + (ty as f64 * ts - top) as f32;
            ((tx as f64 - mx).powi(2) + (ty as f64 - my).powi(2), (key, ox, oy))
        })
        .collect();
    tiles.sort_by(|a, b| a.0.total_cmp(&b.0));
    Grid { z, ts: ts as f32, tiles: tiles.into_iter().map(|t| t.1).collect() }
}

/// Draw one tile at `(ox, oy)`, `size` DIP wide; for an image, `src` is the part of it to stretch over that box.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_tile(g: &Graphics<'_>, data: &TileData, layer: Layer, zoom: f32, ox: f32, oy: f32, size: f32, src: Option<Rect>) {
    match (data, layer) {
        (TileData::Vector(tile), Layer::Vector(palette)) => style::paint_tile(tile, zoom, palette, &mut D2dTile { g, ox, oy, size }),
        (TileData::Raster(path), _) => {
            let image = Image::from_file(path.to_string_lossy());
            g.draw_image_with(&image, Rect::new(ox, oy, ox + size, oy + size), src, 1.0);
        }
        _ => {}
    }
}
