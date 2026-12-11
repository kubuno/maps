//! The home screen (`home.kbview`): the full-screen map under the search bar. Going back to it resets the other
//! screens' state; a long press on the map drops a pin.

use kubuno_mobile_account::{spawn, ApiError};
use kubuno_mobile_render::post_ui;

use crate::controls::{elevation, map_view};
use crate::net::{self, Place};
use crate::publish::publish;
use crate::screens::account::begin_sign_in;
use crate::screens::place::select_place;
use crate::state::{api, session_expired, Screen, STATE};
use crate::{locate, nav};

/// Back to the home map: drop the selected place, the route and the navigation, and clear the map overlay.
pub(crate) fn go_home() {
    nav::stop();
    locate::resume_browsing();
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.screen = Screen::Home;
        s.selected = None;
        s.place_notice.clear();
        s.dir_dest = None;
        s.dir_reversed = false;
        s.routes.clear();
        s.route_sel = 0;
        s.dir_status.clear();
        s.nav_active = false;
        s.nav_gen = s.nav_gen.wrapping_add(1);
        s.loc_notice.clear();
        s.track = None;
        s.explore_center = None;
        // Anything still in flight (a search, a reverse lookup, a track) is now stale.
        s.search_gen = s.search_gen.wrapping_add(1);
        s.reverse_gen = s.reverse_gen.wrapping_add(1);
        s.track_gen = s.track_gen.wrapping_add(1);
    });
    map_view::clear();
    elevation::clear();
    publish();
}

/// The track card's close button: back to the map.
pub(crate) fn close_track() {
    go_home();
}

/// A finger held on the map: drop a pin there and ask the server what is at that point.
pub(crate) fn hold_map(x: f32, y: f32) {
    let Some((lng, lat)) = map_view::geo_at(x, y) else { return };
    let Some(api) = api() else { return };
    let pending = Place {
        id: None,
        name: "Chargement…".into(),
        detail: String::new(),
        lat,
        lng,
        category: None,
        osm_type: None,
        osm_id: None,
    };
    select_place(pending, false);
    let gen = STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.reverse_gen = s.reverse_gen.wrapping_add(1);
        s.reverse_gen
    });
    spawn(async move {
        let result = net::reverse_geocode(&api, lng, lat).await;
        post_ui(move || finish_reverse(gen, (lng, lat), result));
    });
}

pub(crate) fn finish_reverse(gen: u64, at: (f64, f64), result: Result<Option<Place>, ApiError>) {
    if STATE.with(|s| s.borrow().reverse_gen) != gen {
        return;
    }
    let found = match result {
        Ok(found) => found,
        Err(e) if session_expired(&e) => return begin_sign_in(),
        Err(e) => {
            log::warn!("KUBUNO: reverse lookup failed: {e}");
            None
        }
    };
    // The pin stays where the finger was, whatever the lookup found there.
    let place = match found {
        Some(p) => Place { lat: at.1, lng: at.0, ..p },
        None => Place {
            id: None,
            name: "Lieu sans nom".into(),
            detail: String::new(),
            lat: at.1,
            lng: at.0,
            category: None,
            osm_type: None,
            osm_id: None,
        },
    };
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        if s.screen == Screen::Place {
            s.selected = Some(place);
        }
    });
    publish();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::screen;
    use crate::testing::{self, setup_controls_only, signed_in_on};
    use crate::HOME;
    use kubuno_mobile_render::render_view;

    #[test]
    fn home_draws_the_map_full_bleed() {
        let pm = render_view(HOME, 1080, 2340, None, None).expect("render");
        // Mid-screen sits on the map (the themed basemap snapshot), not on a flat white page.
        let p = pm.pixel(540, 1000).expect("pixel");
        assert!(!(p.red() == 0xff && p.green() == 0xff && p.blue() == 0xff), "the map is painted behind the overlays");
    }

    #[test]
    fn a_long_press_on_the_map_drops_a_pin_and_names_the_spot() {
        let _ui = testing::ui_lock();
        let mock = testing::serve(|req| match req.path() {
            "/api/v1/maps/geocode/reverse" => (
                200,
                r#"{ "result": { "display_name": "Rue de Rivoli, Paris, France", "lat": "48.86", "lon": "2.36", "type": "road" } }"#.into(),
            ),
            _ => (404, "{}".into()),
        });
        signed_in_on(&mock);
        setup_controls_only();
        // Paint the map once, as the shell does, so the viewport is known.
        let _ = kubuno_mobile_render::render_view(HOME, 1080, 2340, None, None);
        assert!(map_view::center().is_some(), "the map reports where it is centred");
        hold_map(540.0, 1170.0);
        assert_eq!(screen(), Screen::Place);
        testing::wait_until(|| STATE.with(|s| s.borrow().selected.as_ref().is_some_and(|p| p.name == "Rue de Rivoli")));
        let q = mock.seen().into_iter().find(|r| r.path() == "/api/v1/maps/geocode/reverse").expect("asked").query().to_string();
        assert!(q.contains("lat=48.8") && q.contains("lng=2.3"), "{q}");
        // The pin stays where the finger was, not where the geocoder snapped the answer.
        let pin = STATE.with(|s| s.borrow().selected.clone()).expect("selected");
        assert!((pin.lat - 48.8590).abs() < 0.01 && (pin.lng - 2.3610).abs() < 0.01, "{pin:?}");
    }
}
