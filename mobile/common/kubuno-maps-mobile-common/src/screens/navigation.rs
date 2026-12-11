//! Turn-by-turn navigation (`navigation.kbview`): the real guidance lives in [`crate::nav`]; the simulation ticks
//! below are its fallback when the device has no position source.

use crate::controls::map_view;
use crate::net::RouteOption;
use crate::publish::publish;
use crate::screens::directions::draw_selected_route;
use crate::state::{Screen, STATE};
use crate::{locate, nav};

// ── Navigation (real guidance in `nav`; the simulation below is its fallback) ───────────────────────────────────

/// One navigation frame: the instruction banner and the remaining line, and where to centre the map.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct NavTick {
    distance: String,
    instruction: String,
    icon: &'static str,
    eta: String,
    remaining: String,
    focus: Option<(f64, f64)>,
}

/// Build one tick per step: the distance to the step's maneuver, its instruction, and the time / distance left from
/// that step to the end (the remaining duration shares out the total in proportion to the remaining distance, as the
/// Kotlin simulation did - there is no GPS).
pub(crate) fn build_nav_ticks(route: &RouteOption) -> Vec<NavTick> {
    let total_dist = route.distance_m.max(1.0);
    let mut ticks = Vec::with_capacity(route.steps.len());
    for i in 0..route.steps.len() {
        let remaining_dist: f64 = route.steps[i..].iter().map(|s| s.distance_m).sum();
        let remaining_dur = route.duration_secs * (remaining_dist / total_dist);
        let step = &route.steps[i];
        let last = i + 1 == route.steps.len();
        ticks.push(NavTick {
            distance: if last { "Arrivée".into() } else { kubuno_maps_core::format::fmt_distance(step.distance_m) },
            instruction: step.instruction.clone(),
            icon: step.icon,
            eta: kubuno_maps_core::format::fmt_duration_short(remaining_dur),
            remaining: format!("{} restants", kubuno_maps_core::format::fmt_distance(remaining_dist)),
            focus: (step.lng != 0.0 || step.lat != 0.0).then_some((step.lng, step.lat)),
        });
    }
    ticks
}

pub(crate) fn nav_tick(gen: u64, tick: NavTick) {
    let live = STATE.with(|s| {
        let s = s.borrow();
        s.nav_active && s.nav_gen == gen
    });
    if !live {
        return; // navigation was stopped, or superseded: drop this frame
    }
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.nav_distance = tick.distance;
        s.nav_instruction = tick.instruction;
        s.nav_icon = tick.icon;
        s.nav_eta = tick.eta;
        s.nav_remaining = tick.remaining;
    });
    if let Some((lng, lat)) = tick.focus {
        map_view::focus(lng, lat);
    }
    publish();
}

/// Quit navigation: stop the guidance watch and the simulation timer (by bumping the generation), resume the passive
/// position watch and return to the directions screen.
pub(crate) fn stop_nav() {
    nav::stop();
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.nav_active = false;
        s.nav_gen = s.nav_gen.wrapping_add(1);
        s.loc_notice.clear();
        s.screen = Screen::Directions;
    });
    draw_selected_route();
    locate::resume_browsing();
    publish();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net;

    #[test]
    fn nav_ticks_count_down_the_distance_and_name_the_arrival() {
        let route = RouteOption {
            duration_secs: 600.0,
            distance_m: 1000.0,
            geometry: vec![(2.35, 48.85), (2.36, 48.86)],
            steps: vec![
                net::NavStep { instruction: "Départ sur A".into(), icon: "ArrowUp", distance_m: 600.0, lng: 2.35, lat: 48.85 },
                net::NavStep { instruction: "Tournez à droite sur B".into(), icon: "CornerUpRight", distance_m: 400.0, lng: 2.355, lat: 48.855 },
                net::NavStep { instruction: "Arrivée".into(), icon: "Flag", distance_m: 0.0, lng: 2.36, lat: 48.86 },
            ],
        };
        let ticks = build_nav_ticks(&route);
        assert_eq!(ticks.len(), 3);
        assert_eq!(ticks[0].remaining, "1.0 km restants");
        assert_eq!(ticks[0].distance, "600 m");
        assert_eq!(ticks[1].remaining, "400 m restants");
        assert_eq!(ticks[2].distance, "Arrivée", "the last step shows the arrival");
    }
}
