//! Turn-by-turn guidance from real positions: where the user is along the route polyline, which manoeuvre comes next
//! and how far it is, how much is left, whether the destination is reached and whether the user left the route.
//!
//! Pure maths, no I/O and no UI: the navigation screen (`nav.rs`) feeds it the fixes of the location watch. Distances
//! are metres on a local flat projection around the fix (a route is a few kilometres wide at most, so the error is
//! negligible next to a GPS fix). Geometry is `(lng, lat)` in degrees.

use kubuno_maps_core::format::{fmt_distance, fmt_duration_short};

use crate::net::RouteOption;

/// Mean Earth radius, in metres (the flat projection's scale).
const EARTH_RADIUS_M: f64 = 6_371_008.8;
/// Within this distance of the end of the route the user has arrived.
pub(crate) const ARRIVAL_M: f64 = 25.0;
/// A manoeuvre counts as passed slightly before its exact point (the fix is never exactly on it).
const PASSED_TOLERANCE_M: f64 = 15.0;
/// How far ahead of the last known position the matching looks first (a loop may pass near itself again later).
const LOOKAHEAD_M: f64 = 600.0;
/// Consecutive fixes away from the route before the user is declared off it (one noisy fix is not enough).
const OFF_ROUTE_FIXES: u32 = 2;

/// What one fix tells about the trip.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Progress {
    /// On the route: the banner and the bottom bar to show.
    OnRoute(Frame),
    /// The destination is reached.
    Arrived(Frame),
    /// A fix away from the route, not yet confirmed by a second one: nothing to change on screen.
    Wandering,
    /// Confirmed off the route: the route must be computed again from the fix.
    OffRoute { distance_m: f64 },
}

/// The navigation screen's texts for one position.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Frame {
    /// Distance to the next manoeuvre (« Arrivée » once there).
    pub distance: String,
    /// The next manoeuvre's instruction.
    pub instruction: String,
    /// The next manoeuvre's icon.
    pub icon: &'static str,
    /// Time left.
    pub eta: String,
    /// Distance left.
    pub remaining: String,
    /// Index of the step being driven (the one whose end is the next manoeuvre).
    pub step: usize,
}

/// A route being followed.
#[derive(Clone, Debug)]
pub(crate) struct Guide {
    geometry: Vec<(f64, f64)>,
    /// Length from the start of the route to each vertex, in metres.
    cumulative: Vec<f64>,
    total_m: f64,
    duration_secs: f64,
    /// Each step's instruction, icon and where along the route it starts, in metres.
    steps: Vec<(String, &'static str, f64)>,
    /// The segment the user was last matched to (the search never goes back more than one).
    segment: usize,
    off_count: u32,
}

/// The local flat coordinates (metres east, metres north) of `p` around `origin`.
fn local(origin: (f64, f64), p: (f64, f64)) -> (f64, f64) {
    let k = EARTH_RADIUS_M.to_radians();
    ((p.0 - origin.0) * k * origin.1.to_radians().cos(), (p.1 - origin.1) * k)
}

/// Great-circle distance in metres.
pub(crate) fn distance_m(a: (f64, f64), b: (f64, f64)) -> f64 {
    kubuno_maps_core::geo::haversine([a.0, a.1], [b.0, b.1])
}

impl Guide {
    /// A guide for `route`; `None` when its geometry is too short to follow (the caller then simulates).
    pub(crate) fn new(route: &RouteOption) -> Option<Guide> {
        let geometry: Vec<(f64, f64)> = route.geometry.iter().copied().filter(|p| p.0.is_finite() && p.1.is_finite()).collect();
        if geometry.len() < 2 {
            return None;
        }
        let mut cumulative = Vec::with_capacity(geometry.len());
        let mut sum = 0.0;
        cumulative.push(0.0);
        for pair in geometry.windows(2) {
            sum += distance_m(pair[0], pair[1]);
            cumulative.push(sum);
        }
        if sum < 1.0 {
            return None;
        }
        // Each step's start: the steps' own lengths, scaled to the polyline (they come from the same road network, the
        // two only differ by rounding). The last step (the arrival) starts at the end.
        let listed: f64 = route.steps.iter().map(|s| s.distance_m.max(0.0)).sum();
        let scale = if listed > 1.0 { sum / listed } else { 1.0 };
        let mut at = 0.0_f64;
        let mut steps = Vec::with_capacity(route.steps.len());
        for (i, s) in route.steps.iter().enumerate() {
            let start = if i + 1 == route.steps.len() { sum } else { at.min(sum) };
            steps.push((s.instruction.clone(), s.icon, start));
            at += s.distance_m.max(0.0) * scale;
        }
        Some(Guide { geometry, cumulative, total_m: sum, duration_secs: route.duration_secs, steps, segment: 0, off_count: 0 })
    }

    /// The end of the route, `(lng, lat)`.
    pub(crate) fn destination(&self) -> (f64, f64) {
        self.geometry.last().copied().unwrap_or_default()
    }

    /// The route as drawn.
    pub(crate) fn geometry(&self) -> &[(f64, f64)] {
        &self.geometry
    }

    /// The nearest point of the polyline segments `from..to`: `(distance from the fix, distance along the route,
    /// segment)`.
    fn nearest(&self, p: (f64, f64), from: usize, to: usize) -> Option<(f64, f64, usize)> {
        let mut best: Option<(f64, f64, usize)> = None;
        for i in from..to.min(self.geometry.len() - 1) {
            let (a, b) = (local(p, self.geometry[i]), local(p, self.geometry[i + 1]));
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let len2 = dx * dx + dy * dy;
            // The fix is the origin of the local frame: the projection of (0,0) on the segment a-b.
            let t = if len2 > 0.0 { (-(a.0 * dx + a.1 * dy) / len2).clamp(0.0, 1.0) } else { 0.0 };
            let (cx, cy) = (a.0 + t * dx, a.1 + t * dy);
            let d = (cx * cx + cy * cy).sqrt();
            let along = self.cumulative[i] + t * (self.cumulative[i + 1] - self.cumulative[i]);
            if best.is_none_or(|(bd, _, _)| d < bd) {
                best = Some((d, along, i));
            }
        }
        best
    }

    /// Match a fix (`(lng, lat)`, accuracy radius in metres) to the route and say what the screen shows.
    pub(crate) fn update(&mut self, at: (f64, f64), accuracy_m: f64) -> Progress {
        let segments = self.geometry.len() - 1;
        let from = self.segment.saturating_sub(1);
        let limit = self.cumulative[from] + LOOKAHEAD_M;
        let ahead = (from..segments).take_while(|&i| self.cumulative[i] <= limit).last().map_or(segments, |i| i + 1);
        // The off-route threshold grows with the fix's uncertainty, up to a point.
        let threshold = 30.0 + if accuracy_m.is_finite() { accuracy_m.clamp(0.0, 60.0) } else { 60.0 };
        let mut best = self.nearest(at, from, ahead);
        if best.is_none_or(|(d, _, _)| d > threshold) {
            // Not near the part just ahead: look at the whole rest of the route before giving up.
            if let Some(far) = self.nearest(at, from, segments) {
                if best.is_none_or(|(d, _, _)| far.0 < d) {
                    best = Some(far);
                }
            }
        }
        let Some((off, along, segment)) = best else { return Progress::Wandering };
        if off > threshold {
            self.off_count += 1;
            return if self.off_count >= OFF_ROUTE_FIXES { Progress::OffRoute { distance_m: off } } else { Progress::Wandering };
        }
        self.off_count = 0;
        self.segment = segment;
        let remaining = (self.total_m - along).max(0.0);
        if remaining <= ARRIVAL_M || distance_m(at, self.destination()) <= ARRIVAL_M {
            return Progress::Arrived(Frame {
                distance: "Arrivée".into(),
                instruction: "Vous êtes arrivé à destination".into(),
                icon: "Flag",
                eta: fmt_duration_short(0.0),
                remaining: "Destination atteinte".into(),
                step: self.steps.len().saturating_sub(1),
            });
        }
        Progress::OnRoute(self.frame(along, remaining))
    }

    /// The texts for a position `along` the route, `remaining` metres from the end.
    fn frame(&self, along: f64, remaining: f64) -> Frame {
        // The step being driven: the last one that started (a little before its exact point counts as started).
        let current = self.steps.iter().rposition(|(_, _, start)| *start <= along + PASSED_TOLERANCE_M).unwrap_or(0);
        let upcoming = (current + 1).min(self.steps.len().saturating_sub(1));
        let (instruction, icon, next_at) =
            self.steps.get(upcoming).map_or((String::new(), "ArrowUp", self.total_m), |(i, ic, a)| (i.clone(), *ic, *a));
        let to_next = (next_at - along).max(0.0);
        Frame {
            distance: fmt_distance(to_next),
            instruction,
            icon,
            eta: fmt_duration_short(self.duration_secs * (remaining / self.total_m)),
            remaining: format!("{} restants", fmt_distance(remaining)),
            step: current,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::NavStep;

    /// A straight 1.5 km route going east along the latitude 48.85 in three steps (500 m each way point).
    fn east_route() -> RouteOption {
        let lng_of = |m: f64| 2.30 + m / (111_195.0 * 48.85_f64.to_radians().cos());
        let geometry: Vec<(f64, f64)> = (0..=15).map(|i| (lng_of(f64::from(i) * 100.0), 48.85)).collect();
        RouteOption {
            duration_secs: 900.0,
            distance_m: 1500.0,
            geometry,
            steps: vec![
                NavStep { instruction: "Départ sur Rue A".into(), icon: "ArrowUp", distance_m: 500.0, lng: 2.30, lat: 48.85 },
                NavStep { instruction: "Tournez à droite sur Rue B".into(), icon: "CornerUpRight", distance_m: 1000.0, lng: lng_of(500.0), lat: 48.85 },
                NavStep { instruction: "Vous êtes arrivé".into(), icon: "Flag", distance_m: 0.0, lng: lng_of(1500.0), lat: 48.85 },
            ],
        }
    }

    fn at_metres(m: f64, north: f64) -> (f64, f64) {
        (2.30 + m / (111_195.0 * 48.85_f64.to_radians().cos()), 48.85 + north / 111_195.0)
    }

    #[test]
    fn a_short_or_empty_geometry_cannot_be_followed() {
        let mut r = east_route();
        r.geometry.truncate(1);
        assert!(Guide::new(&r).is_none());
    }

    #[test]
    fn the_steps_advance_with_the_position_along_the_route() {
        let mut g = Guide::new(&east_route()).expect("guide");
        // At the start the next manoeuvre is the turn, 500 m ahead.
        let Progress::OnRoute(f) = g.update(at_metres(2.0, 0.0), 5.0) else { panic!("on route") };
        assert_eq!((f.step, f.distance.as_str(), f.instruction.as_str()), (0, "498 m", "Tournez à droite sur Rue B"));
        assert_eq!(f.icon, "CornerUpRight");
        assert_eq!(f.remaining, "1.5 km restants");
        // 300 m later the turn is 200 m away.
        let Progress::OnRoute(f) = g.update(at_metres(300.0, 3.0), 5.0) else { panic!("on route") };
        assert_eq!((f.step, f.distance.as_str()), (0, "200 m"));
        // Past the turn the next manoeuvre is the arrival, 900 m ahead.
        let Progress::OnRoute(f) = g.update(at_metres(600.0, 0.0), 5.0) else { panic!("on route") };
        assert_eq!((f.step, f.distance.as_str(), f.instruction.as_str()), (1, "900 m", "Vous êtes arrivé"));
        assert_eq!(f.remaining, "900 m restants");
        assert_eq!(f.eta, "9 min", "540 s of the 900 s left");
    }

    #[test]
    fn the_destination_is_detected_within_a_few_metres() {
        let mut g = Guide::new(&east_route()).expect("guide");
        assert!(matches!(g.update(at_metres(1400.0, 0.0), 5.0), Progress::OnRoute(_)));
        let Progress::Arrived(f) = g.update(at_metres(1485.0, 2.0), 5.0) else { panic!("arrived") };
        assert_eq!(f.distance, "Arrivée");
    }

    #[test]
    fn leaving_the_route_needs_two_confirming_fixes_and_a_return_resets_it() {
        let mut g = Guide::new(&east_route()).expect("guide");
        assert!(matches!(g.update(at_metres(200.0, 0.0), 5.0), Progress::OnRoute(_)));
        assert_eq!(g.update(at_metres(250.0, 150.0), 5.0), Progress::Wandering);
        // Back on the road: the count starts again.
        assert!(matches!(g.update(at_metres(300.0, 0.0), 5.0), Progress::OnRoute(_)));
        assert_eq!(g.update(at_metres(350.0, 150.0), 5.0), Progress::Wandering);
        assert!(matches!(g.update(at_metres(360.0, 160.0), 5.0), Progress::OffRoute { distance_m } if distance_m > 100.0));
    }

    #[test]
    fn a_poor_fix_widens_the_corridor() {
        let mut g = Guide::new(&east_route()).expect("guide");
        // 70 m off with a 60 m accuracy radius: still the route.
        assert!(matches!(g.update(at_metres(200.0, 70.0), 60.0), Progress::OnRoute(_)));
        // The same offset with a precise fix is off the route.
        assert_eq!(g.update(at_metres(200.0, 70.0), 5.0), Progress::Wandering);
    }
}
