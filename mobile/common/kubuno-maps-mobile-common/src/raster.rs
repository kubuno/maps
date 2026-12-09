//! Rasterising one vector tile with the shared Kubuno basemap style (`kubuno_maps_core::style`) into a bitmap.
//!
//! The style engine is the module's shared one (the same `paint_tile` the desktop map draws with); this file only
//! provides the tiny-skia [`TileCanvas`] it paints onto. A bitmap covers one cell of the map's tile grid: when the
//! grid is finer than the data (the vector tiles stop at zoom 14), the cell is a sub-rectangle of a coarser data tile
//! and only that part is drawn ("over-zoom"). Runs on a worker thread, never on the UI thread.

use kubuno_maps_core::mvt::{Point, Tile};
use kubuno_maps_core::style::{self, Label, Palette, Rgba, TileCanvas};
use kubuno_mobile_render::tiny_skia as sk;

/// Features further than this (in bitmap pixels) from the bitmap are skipped without building their path.
const CULL_PAD: f32 = 96.0;

/// A tiny-skia canvas drawing the tile-normalised geometry of one data tile into the bitmap of one grid cell.
struct Skia {
    pm: sk::Pixmap,
    /// Bitmap pixels per tile-normalised unit (bitmap size × the over-zoom factor).
    scale: f32,
    /// The cell's offset inside the (scaled) data tile, in bitmap pixels.
    off: (f32, f32),
    /// Physical pixels per design pixel: the style's line widths are in design pixels.
    dpr: f32,
}

impl Skia {
    fn paint(c: Rgba) -> sk::Paint<'static> {
        let mut p = sk::Paint::default();
        p.set_color_rgba8(c.r, c.g, c.b, c.a);
        p.anti_alias = true;
        p
    }

    /// One path made of the given rings (closed or not), skipping those entirely outside the bitmap.
    fn path<'a>(&self, rings: impl Iterator<Item = (bool, &'a [Point])>) -> Option<sk::Path> {
        let (w, h) = (self.pm.width() as f32, self.pm.height() as f32);
        let mut pb = sk::PathBuilder::new();
        for (close, ring) in rings {
            let (mut lo_x, mut lo_y, mut hi_x, mut hi_y) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
            for p in ring {
                let (x, y) = (p[0] * self.scale - self.off.0, p[1] * self.scale - self.off.1);
                lo_x = lo_x.min(x);
                hi_x = hi_x.max(x);
                lo_y = lo_y.min(y);
                hi_y = hi_y.max(y);
            }
            if ring.len() < 2 || hi_x < -CULL_PAD || hi_y < -CULL_PAD || lo_x > w + CULL_PAD || lo_y > h + CULL_PAD {
                continue;
            }
            for (i, p) in ring.iter().enumerate() {
                let (x, y) = (p[0] * self.scale - self.off.0, p[1] * self.scale - self.off.1);
                if i == 0 {
                    pb.move_to(x, y);
                } else {
                    pb.line_to(x, y);
                }
            }
            if close {
                pb.close();
            }
        }
        pb.finish()
    }
}

impl TileCanvas for Skia {
    fn fill_polygons(&mut self, color: Rgba, polygons: &[Vec<Vec<Point>>]) {
        if let Some(path) = self.path(polygons.iter().flatten().map(|r| (true, r.as_slice()))) {
            self.pm.fill_path(&path, &Self::paint(color), sk::FillRule::EvenOdd, sk::Transform::identity(), None);
        }
    }

    fn stroke_lines(&mut self, color: Rgba, width: f32, lines: &[Vec<Point>]) {
        if let Some(path) = self.path(lines.iter().map(|l| (false, l.as_slice()))) {
            let stroke = sk::Stroke { width: width * self.dpr, line_cap: sk::LineCap::Round, line_join: sk::LineJoin::Round, ..Default::default() };
            self.pm.stroke_path(&path, &Self::paint(color), &stroke, sk::Transform::identity(), None);
        }
    }

    fn stroke_polygons(&mut self, color: Rgba, width: f32, polygons: &[Vec<Vec<Point>>]) {
        if let Some(path) = self.path(polygons.iter().flatten().map(|r| (true, r.as_slice()))) {
            let stroke = sk::Stroke { width: width * self.dpr, ..Default::default() };
            self.pm.stroke_path(&path, &Self::paint(color), &stroke, sk::Transform::identity(), None);
        }
    }
}

/// Which part of a data tile a bitmap shows: the grid is `k` times finer than the data (a power of two), the cell is
/// column `ox`, row `oy` of that `k`×`k` subdivision. `k == 1` is the whole tile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell {
    pub k: u32,
    pub ox: u32,
    pub oy: u32,
}

/// What the style engine drew for one grid cell.
pub struct Rendered {
    pub pixmap: sk::Pixmap,
    /// The labels whose anchor falls in the cell, anchors re-expressed as fractions (`0..1`) of the cell.
    pub labels: Vec<Label>,
}

/// Draw `cell` of `tile` into a `px`×`px` bitmap at the style zoom `zoom` (`dpr` = physical pixels per design pixel,
/// `lang` = the label language). `None` only when the bitmap cannot be allocated.
pub fn render_cell(tile: &Tile, cell: Cell, px: u32, zoom: f32, dpr: f32, lang: &str) -> Option<Rendered> {
    let palette = &Palette::KUBUNO;
    let mut pm = sk::Pixmap::new(px, px)?;
    let bg = style::background(palette);
    pm.fill(sk::Color::from_rgba8(bg.r, bg.g, bg.b, 255));
    let scale = px as f32 * cell.k as f32;
    let mut canvas = Skia { pm, scale, off: (cell.ox as f32 * px as f32, cell.oy as f32 * px as f32), dpr };
    style::paint_tile(tile, zoom, palette, &mut canvas);
    let k = cell.k as f32;
    let labels = style::tile_labels(tile, zoom, palette, lang)
        .into_iter()
        .filter_map(|mut l| {
            let (x, y) = (l.at[0] * k - cell.ox as f32, l.at[1] * k - cell.oy as f32);
            ((0.0..1.0).contains(&x) && (0.0..1.0).contains(&y)).then(|| {
                l.at = [x, y];
                l
            })
        })
        .collect();
    Some(Rendered { pixmap: canvas.pm, labels })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use kubuno_maps_core::mvt;

    /// A tile of central Paris at zoom 11 (OpenFreeMap), shared with the engine's own tests.
    pub(crate) const PARIS_Z11: &[u8] = include_bytes!("../../../../common/core/tests/fixtures/paris-11-1037-704.pbf");

    fn pixel(pm: &sk::Pixmap, x: u32, y: u32) -> [u8; 4] {
        let p = pm.pixel(x, y).map(|c| c.demultiply()).expect("inside");
        [p.red(), p.green(), p.blue(), p.alpha()]
    }

    #[test]
    fn a_fixture_tile_is_styled_into_a_bitmap() {
        let tile = mvt::decode(PARIS_Z11).expect("decode");
        let r = render_cell(&tile, Cell { k: 1, ox: 0, oy: 0 }, 512, 11.0, 2.0, "fr").expect("render");
        assert_eq!((r.pixmap.width(), r.pixmap.height()), (512, 512));
        let bg = style::background(&Palette::KUBUNO);
        // Water, parks and roads make the bitmap more than the flat background.
        let distinct = (0..512).step_by(8).flat_map(|y| (0..512).step_by(8).map(move |x| (x, y))).filter(|&(x, y)| pixel(&r.pixmap, x, y)[..3] != [bg.r, bg.g, bg.b]).count();
        assert!(distinct > 200, "{distinct} sampled pixels differ from the background");
        assert!(!r.labels.is_empty(), "Paris has place names at zoom 11");
        assert!(r.labels.iter().all(|l| (0.0..1.0).contains(&l.at[0]) && (0.0..1.0).contains(&l.at[1])));
    }

    #[test]
    fn an_over_zoomed_cell_shows_only_its_quarter_of_the_tile() {
        let tile = mvt::decode(PARIS_Z11).expect("decode");
        let whole = render_cell(&tile, Cell { k: 1, ox: 0, oy: 0 }, 256, 11.0, 1.0, "fr").expect("whole");
        let cells: Vec<Rendered> =
            [(0, 0), (1, 0), (0, 1), (1, 1)].iter().map(|&(ox, oy)| render_cell(&tile, Cell { k: 2, ox, oy }, 256, 12.0, 1.0, "fr").expect("cell")).collect();
        // The four quarters cover the whole tile: their label anchors, mapped back, are the whole tile's (same style
        // zoom thresholds aside) and each lies inside its own cell.
        let total: usize = cells.iter().map(|c| c.labels.len()).sum();
        assert!(total >= whole.labels.len(), "{total} vs {}", whole.labels.len());
        assert!(cells.iter().all(|c| c.labels.iter().all(|l| (0.0..1.0).contains(&l.at[0]))));
        // The top-left quarter differs from the bottom-right one.
        assert_ne!(cells[0].pixmap.data(), cells[3].pixmap.data());
    }
}
