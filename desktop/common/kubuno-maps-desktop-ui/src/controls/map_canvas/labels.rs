//! The labels of the vector basemaps: collected from the tiles on screen, then placed most important first, never
//! overlapping or cut by the map edge.

use std::sync::Arc;

use kubuno_desktop::ui::graphics::{Brush, Font, FontStyle, Graphics, PointF, StringFormat};
use kubuno_desktop::ui::Rect;

use kubuno_maps_core::mvt::Tile;
use kubuno_maps_core::style::{self, Label, Palette};
use kubuno_maps_desktop_common::tile_store::TileData;

use super::tiles::color;

/// The most labels drawn at once.
const MAX_LABELS: usize = 160;

/// A label placed on screen.
struct Placed {
    label: Label,
    x: f32,
    y: f32,
}

/// Draw the labels of the vector tiles `drawn` (tile, x, y, size on screen) over the map box `b`, most important
/// first, never overlapping or cut. `taken` holds the boxes the labels keep out of (the pin comes first).
pub(super) fn draw(g: &Graphics<'_>, b: Rect, zoom: f32, palette: &Palette, drawn: &[(Arc<TileData>, f32, f32, f32)], mut taken: Vec<Rect>) {
    let culture = crate::Resources::culture();
    let lang = culture.split(['-', '_']).next().unwrap_or("en").to_ascii_lowercase();
        let mut candidates: Vec<Placed> = drawn
            .iter()
            .filter_map(|(data, ox, oy, ts)| match &**data {
                TileData::Vector(tile) => Some((tile, *ox, *oy, *ts)),
                TileData::Raster(_) => None,
            })
            .flat_map(|(tile, ox, oy, ts): (&Tile, f32, f32, f32)| {
                style::tile_labels(tile, zoom, palette, &lang)
                    .into_iter()
                    .map(move |label| Placed { x: ox + label.at[0] * ts, y: oy + label.at[1] * ts, label })
            })
            .filter(|p| p.x >= b.left && p.x <= b.right && p.y >= b.top && p.y <= b.bottom)
            .collect();
        candidates.sort_by_key(|p| p.label.priority);
        let format = StringFormat::default();
        // The pin comes first: a label never hides it.
        let reserved = taken.len();
        for p in candidates {
            if taken.len() - reserved >= MAX_LABELS {
                break;
            }
            let style = if p.label.bold { FontStyle::BOLD } else if p.label.italic { FontStyle::ITALIC } else { FontStyle::REGULAR };
            let font = Font::with_dip("Segoe UI", p.label.size, style);
            let size = g.measure_string(&p.label.text, &font, None, &format);
            let r = Rect::new(p.x - size.width / 2.0, p.y - size.height / 2.0, p.x + size.width / 2.0, p.y + size.height / 2.0);
            // Whole labels only: one cut by the map edge is left out.
            if r.left < b.left || r.right > b.right || r.top < b.top || r.bottom > b.bottom {
                continue;
            }
            let pad = 4.0;
            if taken.iter().any(|t| r.left - pad < t.right && t.left < r.right + pad && r.top - pad < t.bottom && t.top < r.bottom + pad) {
                continue;
            }
            let halo = Brush::solid(color(p.label.halo));
            for (dx, dy) in [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0), (-1.0, -1.0), (1.0, 1.0), (-1.0, 1.0), (1.0, -1.0)] {
                g.draw_string_at(&p.label.text, &font, halo.clone(), PointF::new(r.left + dx, r.top + dy));
            }
            g.draw_string_at(&p.label.text, &font, Brush::solid(color(p.label.color)), PointF::new(r.left, r.top));
            taken.push(r);
        }
}
