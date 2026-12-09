//! `ElevationChart` - the elevation profile of the opened GPX track, a host control of the shared renderer.
//!
//! It draws the track's `(distance, elevation)` series as a filled area under a line, with the lowest and highest
//! elevation written at its left. The app gives it the series with [`set_profile`] when a track is opened (the control
//! has no other way to get data: it lives in the renderer's registry, not in the app).

use std::cell::RefCell;

use kubuno_mobile_render::{HostCanvas, HostControl, HostElement, HostRect, Rgba};

/// The line and the area under it (the Kubuno accent).
const LINE: Rgba = Rgba::rgb(0x1a, 0x73, 0xe8);
const AREA: Rgba = Rgba(0x1a, 0x73, 0xe8, 0x33);
const LABEL: Rgba = Rgba::rgb(0x5f, 0x63, 0x68);

thread_local! {
    static PROFILE: RefCell<(Vec<(f64, f64)>, u64)> = const { RefCell::new((Vec::new(), 0)) };
}

/// Show `points` (`(distance in m, elevation in m)`, ascending distance) in the chart.
pub fn set_profile(points: Vec<(f64, f64)>) {
    PROFILE.with(|p| {
        let mut p = p.borrow_mut();
        p.0 = points;
        p.1 = p.1.wrapping_add(1);
    });
}

/// Empty the chart.
pub fn clear() {
    set_profile(Vec::new());
}

/// Where each `(distance, elevation)` lands in a `w`×`h` box: x along the distance, y from the lowest (bottom) to the
/// highest elevation (top), with a margin so the line never touches the edges. A flat profile sits in the middle.
fn plot(points: &[(f64, f64)], x0: f32, y0: f32, w: f32, h: f32) -> Vec<(f32, f32)> {
    let (Some(first), Some(last)) = (points.first(), points.last()) else { return Vec::new() };
    let (lo, hi) = points.iter().fold((f64::MAX, f64::MIN), |(lo, hi), p| (lo.min(p.1), hi.max(p.1)));
    let span_d = (last.0 - first.0).max(1.0);
    let span_e = hi - lo;
    let pad = h * 0.12;
    points
        .iter()
        .map(|&(d, e)| {
            let fx = ((d - first.0) / span_d) as f32;
            let fy = if span_e > 0.0 { ((e - lo) / span_e) as f32 } else { 0.5 };
            (x0 + fx * w, y0 + h - pad - fy * (h - 2.0 * pad))
        })
        .collect()
}

/// The elevation chart control (see the module doc). Register it with [`crate::setup`].
#[derive(Default)]
pub struct ElevationChart;

impl HostControl for ElevationChart {
    fn paint(&self, canvas: &mut HostCanvas<'_, '_>, _el: &HostElement<'_>, rect: HostRect) {
        let points = PROFILE.with(|p| p.borrow().0.clone());
        let pts = plot(&points, rect.x, rect.y, rect.w, rect.h);
        if pts.len() < 2 {
            return;
        }
        // The area: one thin column per couple of pixels, from the line down to the bottom edge.
        let bottom = rect.y + rect.h;
        let step = (2.0 * canvas.dpr()).max(1.0);
        let mut i = 0;
        let mut x = rect.x;
        while x < rect.x + rect.w {
            while i + 1 < pts.len() && pts[i + 1].0 < x {
                i += 1;
            }
            let y = if i + 1 < pts.len() {
                let (a, b) = (pts[i], pts[i + 1]);
                let t = if b.0 > a.0 { ((x - a.0) / (b.0 - a.0)).clamp(0.0, 1.0) } else { 0.0 };
                a.1 + (b.1 - a.1) * t
            } else {
                pts[i].1
            };
            canvas.fill_rect(x, y, x + step, bottom, 0.0, AREA);
            x += step;
        }
        canvas.stroke_polyline(&pts, 2.5 * canvas.dpr(), LINE);
        if canvas.has_font() {
            let (lo, hi) = points.iter().fold((f64::MAX, f64::MIN), |(lo, hi), p| (lo.min(p.1), hi.max(p.1)));
            let px = 10.0 * canvas.dpr();
            let pad = 6.0 * canvas.dpr();
            canvas.draw_text(&format!("{} m", hi.round() as i64), rect.x + pad, rect.y + pad + px * 0.8, px, LABEL, false);
            canvas.draw_text(&format!("{} m", lo.round() as i64), rect.x + pad, bottom - pad, px, LABEL, false);
        }
    }

    fn version(&self) -> u64 {
        PROFILE.with(|p| p.borrow().1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_profile_fits_its_box_with_the_highest_point_at_the_top() {
        let pts = plot(&[(0.0, 100.0), (500.0, 300.0), (1000.0, 200.0)], 10.0, 20.0, 200.0, 100.0);
        assert_eq!(pts.len(), 3);
        assert!((pts[0].0 - 10.0).abs() < 1e-3 && (pts[2].0 - 210.0).abs() < 1e-3, "spans the width");
        assert!(pts[1].1 < pts[0].1 && pts[1].1 < pts[2].1, "the peak is the highest on screen");
        assert!(pts.iter().all(|p| p.1 >= 20.0 && p.1 <= 120.0), "stays inside the box");
    }

    #[test]
    fn a_flat_or_empty_profile_does_not_divide_by_zero() {
        assert!(plot(&[], 0.0, 0.0, 10.0, 10.0).is_empty());
        let flat = plot(&[(0.0, 50.0), (10.0, 50.0)], 0.0, 0.0, 100.0, 100.0);
        assert_eq!(flat[0].1, flat[1].1);
    }
}
