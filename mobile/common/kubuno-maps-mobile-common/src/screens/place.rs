//! The place card (`place.kbview`): the selected place, saving it to the account, and its category label.

use kubuno_mobile_account::spawn;
use kubuno_mobile_render::post_ui;

use crate::controls::map_view;
use crate::net::{self, Place};
use crate::publish::publish;
use crate::screens::account::begin_sign_in;
use crate::state::{api, screen, session_expired, Screen, STATE};

// ── Selected place ───────────────────────────────────────────────────────────────────────────────────────────────

/// Show a place's card: drop its pin, centre the map on it, and remember whether it is already saved.
pub(crate) fn select_place(place: Place, saved: bool) {
    let (lng, lat) = place.lnglat();
    // Without a location source the trip starts where the map was looking before it flew to the place.
    if matches!(screen(), Screen::Home | Screen::Search | Screen::Library) {
        if let Some(c) = map_view::center() {
            STATE.with(|s| s.borrow_mut().center = c);
        }
    }
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.selected = Some(place);
        s.place_saved = saved;
        s.place_notice.clear();
        s.screen = Screen::Place;
    });
    map_view::clear_route();
    map_view::set_marker(lng, lat);
    map_view::focus(lng, lat);
    publish();
}

/// The save button of the card: save the selected place to the account (`POST /places`) and read « Enregistré », or,
/// when it is already saved, remove it again (`DELETE /places/{id}`).
pub(crate) fn do_save_place() {
    let (place, saved) = STATE.with(|s| {
        let s = s.borrow();
        (s.selected.clone(), s.place_saved)
    });
    let (Some(place), Some(api)) = (place, api()) else { return };
    if saved {
        let Some(id) = place.id.clone() else { return };
        spawn(async move {
            let result = net::delete_place(&api, &id).await;
            post_ui(move || {
                match result {
                    Ok(()) => STATE.with(|s| {
                        let mut s = s.borrow_mut();
                        s.place_saved = false;
                        s.saved.retain(|p| p.id.as_deref() != Some(id.as_str()));
                        if let Some(sel) = s.selected.as_mut() {
                            sel.id = None;
                        }
                    }),
                    Err(e) if session_expired(&e) => return begin_sign_in(),
                    Err(e) => log::warn!("KUBUNO: remove place failed: {e}"),
                }
                publish();
            });
        });
        return;
    }
    spawn(async move {
        let result = net::save_place(&api, &place).await;
        post_ui(move || {
            match result {
                Ok(id) => {
                    STATE.with(|s| {
                        let mut s = s.borrow_mut();
                        s.place_saved = true;
                        if let Some(sel) = s.selected.as_mut() {
                            sel.id = id;
                        }
                    });
                    log::info!("KUBUNO: place saved");
                }
                Err(e) if session_expired(&e) => return begin_sign_in(),
                Err(e) => log::warn!("KUBUNO: save place failed: {e}"),
            }
            publish();
        });
    });
}

/// The friendly French label for a place category (an OSM `category`/`type`); « Lieu » when unknown.
pub(crate) fn category_label(category: Option<&str>) -> String {
    match category.unwrap_or("").trim() {
        "" => "Lieu".into(),
        "amenity" => "Service".into(),
        "shop" => "Commerce".into(),
        "tourism" => "Tourisme".into(),
        "leisure" => "Loisir".into(),
        "historic" => "Patrimoine".into(),
        "natural" => "Nature".into(),
        "building" => "Bâtiment".into(),
        "highway" => "Voie".into(),
        "railway" => "Transport".into(),
        "place" | "boundary" | "administrative" => "Lieu".into(),
        other => {
            let mut c = other.chars();
            match c.next() {
                Some(first) => first.to_uppercase().collect::<String>() + c.as_str(),
                None => "Lieu".into(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{self, setup_controls_only, signed_in_on, eiffel};
    use crate::{HOME, PLACE};

    #[test]
    fn category_labels_are_french() {
        assert_eq!(category_label(None), "Lieu");
        assert_eq!(category_label(Some("tourism")), "Tourisme");
        assert_eq!(category_label(Some("restaurant")), "Restaurant");
    }

    #[test]
    fn saving_a_place_keeps_its_id_and_a_second_tap_removes_it() {
        let _ui = testing::ui_lock();
        let mock = testing::serve(|req| match (req.method.as_str(), req.path()) {
            ("POST", "/api/v1/maps/places") => (200, r#"{ "place": { "id": "pl-1", "name": "Tour Eiffel", "lat": 48.8584, "lng": 2.2945 } }"#.into()),
            ("DELETE", "/api/v1/maps/places/pl-1") => (200, r#"{ "deleted": true }"#.into()),
            _ => (404, "{}".into()),
        });
        signed_in_on(&mock);
        select_place(eiffel(), false);
        do_save_place();
        testing::wait_until(|| STATE.with(|s| s.borrow().place_saved));
        assert_eq!(STATE.with(|s| s.borrow().selected.as_ref().and_then(|p| p.id.clone())).as_deref(), Some("pl-1"));
        let posted = mock.seen().into_iter().find(|r| r.method == "POST").expect("the place was posted");
        assert_eq!(posted.json()["name"], "Tour Eiffel");
        assert_eq!(posted.json()["osm_id"], 5013364);

        do_save_place(); // saved already: the button now removes it
        testing::wait_until(|| !STATE.with(|s| s.borrow().place_saved));
        assert!(mock.seen().iter().any(|r| r.method == "DELETE" && r.path() == "/api/v1/maps/places/pl-1"));
    }

    #[test]
    fn the_map_and_the_place_card_declare_the_long_press_and_the_share_buttons() {
        setup_controls_only();
        let hits = kubuno_mobile_render::view_hits(HOME, 1080, 2340, None, None);
        assert!(hits.iter().any(|h| h.events.iter().any(|(e, f)| e == "LongPress" && f == "hold_map")), "home map");
        let hits = kubuno_mobile_render::view_hits(PLACE, 1080, 2340, None, None);
        for handler in ["share_place", "copy_place", "save_place", "start_directions"] {
            assert!(hits.iter().any(|h| h.events.iter().any(|(_, f)| f == handler)), "{handler}");
        }
    }
}
