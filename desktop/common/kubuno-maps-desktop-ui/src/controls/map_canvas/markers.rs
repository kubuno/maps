//! The markers over the map: where a place is on screen, and the pin of the picked place.

use kubuno_desktop::ui::graphics::{Brush, Color, Graphics, GraphicsPath, PointF};
use kubuno_desktop::ui::Rect;

use kubuno_maps_core::geo::LngLat;
use kubuno_maps_core::tiles::{mercator_x, mercator_y};
use kubuno_maps_desktop_common::state::MapView;

/// Where a place is on screen (the nearest copy of the world), if inside the view (with a margin for the markers).
pub(super) fn project(view: &MapView, b: Rect, p: LngLat) -> Option<(f32, f32)> {
    let ws = MapView::world_size(view.zoom);
    let (cx, cy) = view.center_px();
    let mut dx = mercator_x(p[0]) * ws - cx;
    dx -= (dx / ws).round() * ws;
    let dy = mercator_y(p[1]) * ws - cy;
    let x = (b.left + b.right) / 2.0 + dx as f32;
    let y = (b.top + b.bottom) / 2.0 + dy as f32;
    let m = 40.0;
    (x > b.left - m && x < b.right + m && y > b.top - m && y < b.bottom + m).then_some((x, y))
}

/// The pin of the picked place, its tip at `(x, y)`: a red drop with a white heart and a soft shadow.
pub(super) fn draw_pin(g: &Graphics<'_>, x: f32, y: f32) {
    let r = 11.0;
    let cy = y - 26.0;
    g.fill_ellipse(Brush::solid(Color::argb(0x40, 0, 0, 0)), Rect::new(x - 6.0, y - 2.5, x + 6.0, y + 2.5));
    let mut drop = GraphicsPath::new();
    drop.add_polygon(&[PointF::new(x - r * 0.82, cy + r * 0.58), PointF::new(x, y), PointF::new(x + r * 0.82, cy + r * 0.58)]);
    let red = Brush::solid(Color::rgb(0xd9, 0x30, 0x25));
    g.fill_path(red.clone(), &drop);
    g.fill_ellipse(red, Rect::new(x - r, cy - r, x + r, cy + r));
    g.fill_ellipse(Brush::solid(Color::rgb(0xff, 0xff, 0xff)), Rect::new(x - 4.0, cy - 4.0, x + 4.0, cy + 4.0));
}
