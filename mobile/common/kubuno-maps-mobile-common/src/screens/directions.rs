//! Directions (`directions.kbview`): the route from the user's position (or the map centre) to the selected place,
//! the transport modes and the route alternatives.

use kubuno_mobile_account::spawn;
use kubuno_mobile_render::post_ui;

use crate::controls::map_view;
use crate::locate;
use crate::net::{self, RouteOption};
use crate::publish::publish;
use crate::screens::account::begin_sign_in;
use crate::state::{api, here_or_centre, screen, session_expired, Screen, MODE_DRIVING, STATE};

// ── Directions / routing ─────────────────────────────────────────────────────────────────────────────────────────

/// Start directions to the selected place (from the map centre), in the current mode, and compute the route.
pub(crate) fn start_directions() {
    let dest = STATE.with(|s| s.borrow().selected.clone());
    let Some(dest) = dest else { return };
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.dir_dest = Some(dest);
        s.dir_reversed = false;
        s.dir_mode = MODE_DRIVING;
        s.routes.clear();
        s.route_sel = 0;
        s.loc_notice.clear();
        s.screen = Screen::Directions;
    });
    // The trip starts at the user's position when it is (or can quickly be) known; the route is computed once that is
    // settled, from the map centre when there is no position.
    let gen = STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.dir_gen = s.dir_gen.wrapping_add(1);
        if s.me.is_none() {
            s.dir_status = "Recherche de votre position…".into();
        }
        s.dir_gen
    });
    publish();
    locate::with_position(move |_| {
        // Still the same trip on screen?
        if screen() == Screen::Directions && STATE.with(|s| s.borrow().dir_gen) == gen {
            recompute_route();
        }
    });
}

/// The swap button: run the trip the other way round (from the place to the start point) and recompute.
pub(crate) fn swap_endpoints() {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.dir_reversed = !s.dir_reversed;
    });
    recompute_route();
}

pub(crate) fn set_mode(mode: &'static str) {
    STATE.with(|s| s.borrow_mut().dir_mode = mode);
    recompute_route();
}

/// Compute the route for the current destination and mode (`POST /routes`); a straight placeholder line shows while
/// the real geometry is fetched, then the alternatives and the steps fill in.
pub(crate) fn recompute_route() {
    let (dest, mode, origin, reversed) = STATE.with(|s| {
        let s = s.borrow();
        (s.dir_dest.clone(), s.dir_mode, here_or_centre(&s), s.dir_reversed)
    });
    let (Some(dest), Some(api)) = (dest, api()) else { return };
    let gen = STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.dir_gen = s.dir_gen.wrapping_add(1);
        s.dir_status = "Calcul de l'itinéraire…".into();
        s.routes.clear();
        s.route_sel = 0;
        s.dir_gen
    });
    // A straight hint line between the two points until the real geometry arrives.
    map_view::clear_marker();
    let hint = if reversed { vec![dest.lnglat(), origin] } else { vec![origin, dest.lnglat()] };
    map_view::set_route(hint);
    publish();
    // The swap button runs the trip the other way: from the place to the map centre.
    let (from, to) = if reversed { (dest.lnglat(), origin) } else { (origin, dest.lnglat()) };
    spawn(async move {
        let result = net::compute_route(&api, from, to, mode).await;
        post_ui(move || finish_route(gen, result));
    });
}

pub(crate) fn finish_route(gen: u64, result: Result<Vec<RouteOption>, kubuno_mobile_account::ApiError>) {
    if STATE.with(|s| s.borrow().dir_gen) != gen {
        return;
    }
    match result {
        Ok(routes) if !routes.is_empty() => {
            STATE.with(|s| {
                let mut s = s.borrow_mut();
                s.routes = routes;
                s.route_sel = 0;
                s.dir_status.clear();
            });
            draw_selected_route();
        }
        Ok(_) => STATE.with(|s| s.borrow_mut().dir_status = "Aucun itinéraire trouvé.".into()),
        Err(e) if session_expired(&e) => return begin_sign_in(),
        Err(e) => {
            log::warn!("KUBUNO: route failed: {e}");
            STATE.with(|s| s.borrow_mut().dir_status = "Itinéraire indisponible. Réessayez.".into());
        }
    }
    publish();
}

pub(crate) fn select_route(item: Option<usize>) {
    let changed = STATE.with(|s| {
        let mut s = s.borrow_mut();
        match item {
            Some(i) if i < s.routes.len() && i != s.route_sel => {
                s.route_sel = i;
                true
            }
            _ => false,
        }
    });
    if changed {
        draw_selected_route();
        publish();
    }
}

/// Draw the selected route's geometry on the map and frame it.
pub(crate) fn draw_selected_route() {
    let geometry = STATE.with(|s| {
        let s = s.borrow();
        s.routes.get(s.route_sel).map(|r| r.geometry.clone())
    });
    if let Some(geometry) = geometry {
        map_view::fit(&geometry);
        map_view::set_route(geometry);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::Place;
    use crate::state::MODE_FOOT;
    use crate::testing::{self, reset, signed_in_on, eiffel};

    #[test]
    fn changing_mode_updates_the_state_even_without_a_session() {
        reset();
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            s.screen = Screen::Directions;
            s.dir_dest = Some(Place {
                id: None,
                name: "Dest".into(),
                detail: String::new(),
                lat: 48.86,
                lng: 2.36,
                category: None,
                osm_type: None,
                osm_id: None,
            });
        });
        set_mode(MODE_FOOT); // no session: recompute bails, but the mode is kept
        assert_eq!(STATE.with(|s| s.borrow().dir_mode), MODE_FOOT);
    }

    #[test]
    fn swapping_runs_the_trip_the_other_way_round() {
        let _ui = testing::ui_lock();
        let mock = testing::serve(|req| match req.path() {
            "/api/v1/maps/routes" => (200, r#"{ "mode": "driving", "routes": [] }"#.into()),
            _ => (404, "{}".into()),
        });
        signed_in_on(&mock);
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            s.center = (2.30, 48.80);
            s.dir_dest = Some(eiffel());
            s.screen = Screen::Directions;
        });
        recompute_route();
        testing::wait_until(|| mock.seen().iter().any(|r| r.method == "POST"));
        swap_endpoints();
        testing::wait_until(|| mock.seen().iter().filter(|r| r.method == "POST").count() >= 2);
        let posts: Vec<_> = mock.seen().into_iter().filter(|r| r.method == "POST").collect();
        assert_eq!(posts[0].json()["waypoints"][0]["lat"], 48.80, "first leg starts at the map centre");
        assert_eq!(posts[1].json()["waypoints"][0]["lat"], 48.8584, "swapped: it starts at the place");
    }
}
