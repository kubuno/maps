//! The search screen (`search.kbview`): the field, the geocoding results, the explore chips' results and the
//! account's recent searches.

use kubuno_mobile_account::spawn;
use kubuno_mobile_platform::storage::AppDir;
use kubuno_mobile_render::{input_focus, post_ui};

use crate::net::{self, HistoryEntry, Place};
use crate::publish::publish;
use crate::screens::account::{account_key, begin_sign_in};
use crate::screens::place::select_place;
use crate::state::{api, session_expired, set_screen, Screen, STATE};
use crate::cache;

// ── Search ────────────────────────────────────────────────────────────────────────────────────────────────────────

/// Open the full-screen search, focus the field (brings up the keyboard) and show the prompt.
pub(crate) fn open_search() {
    set_screen(Screen::Search);
    input_focus("query");
    let cached = STATE.with(|s| s.borrow().session.as_ref().map(cache::account_key)).and_then(|a| cache::load_history(&AppDir::cache(), &a));
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.search_status = "Saisissez un lieu ou une adresse, puis validez".into();
        s.results.clear();
        s.explore_center = None;
        // The searches kept on the phone show at once; the server's list replaces them when it answers.
        if s.history.is_empty() {
            if let Some(rows) = cached {
                s.history = rows;
            }
        }
    });
    publish();
    load_history();
}

/// Fetch the account's recent searches (`GET /search/history`); an offline phone keeps the ones it has.
pub(crate) fn load_history() {
    let Some(api) = api() else { return };
    spawn(async move {
        let result = net::search_history(&api).await;
        post_ui(move || match result {
            Ok(rows) => {
                cache::remember_history(account_key(), rows.clone());
                STATE.with(|s| s.borrow_mut().history = rows);
                publish();
            }
            Err(e) if session_expired(&e) => begin_sign_in(),
            Err(e) => log::warn!("KUBUNO: history failed: {e}"),
        });
    });
}


/// A recent search was tapped: open the place it led to, or run the search again when it kept none.
pub(crate) fn pick_history(item: Option<usize>) {
    let entry = STATE.with(|s| item.and_then(|i| s.borrow().history.get(i).cloned()));
    match entry {
        Some(HistoryEntry { place: Some(place), .. }) => select_place(place, false),
        Some(HistoryEntry { query, place: None }) => start_search(&query),
        None => {}
    }
}

/// « Effacer »: forget the recent searches here and on the server.
pub(crate) fn clear_history() {
    STATE.with(|s| s.borrow_mut().history.clear());
    cache::remember_history(account_key(), Vec::new());
    publish();
    let Some(api) = api() else { return };
    spawn(async move {
        if let Err(e) = net::clear_history(&api).await {
            log::warn!("KUBUNO: clearing the history failed: {e}");
        }
    });
}

/// Start a geocoding search for `query` (submitted from the field). The loading line shows now; the real
/// `/geocode/search` call runs on a worker and posts the results back, which re-renders the list.
pub(crate) fn start_search(query: &str) {
    let query = query.trim().to_string();
    if query.is_empty() {
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            s.search_status = "Saisissez un lieu ou une adresse, puis validez".into();
            s.results.clear();
        });
        return publish();
    }
    let Some(api) = api() else { return };
    let gen = STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.search_gen = s.search_gen.wrapping_add(1);
        s.search_status = format!("Recherche de « {query} »…");
        s.results.clear();
        s.explore_center = None;
        s.search_gen
    });
    publish();
    let q = query.clone();
    spawn(async move {
        let result = net::geocode_search(&api, &q).await;
        post_ui(move || finish_search(gen, query, result));
    });
}

pub(crate) fn finish_search(gen: u64, query: String, result: Result<Vec<Place>, kubuno_mobile_account::ApiError>) {
    if STATE.with(|s| s.borrow().search_gen) != gen {
        return; // a newer search (or a back) superseded this one
    }
    match result {
        Ok(places) => STATE.with(|s| {
            let mut s = s.borrow_mut();
            s.search_status = if places.is_empty() {
                format!("Aucun résultat pour « {query} »")
            } else {
                format!("Résultats pour « {query} »")
            };
            s.results = places;
        }),
        Err(e) if session_expired(&e) => return begin_sign_in(),
        Err(e) => {
            log::warn!("KUBUNO: search failed: {e}");
            STATE.with(|s| s.borrow_mut().search_status = "Recherche indisponible. Réessayez.".into());
        }
    }
    publish();
}

/// A result row was tapped: select that place and show its card, with its pin on the map.
pub(crate) fn pick_result(item: Option<usize>) {
    let place = STATE.with(|s| item.and_then(|i| s.borrow().results.get(i).cloned()));
    if let Some(place) = place {
        select_place(place, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::screen;
    use crate::testing::{self, reset, signed_in_on};
    use crate::events::view_index;
    use crate::{explore, net::Place};

    #[test]
    fn picking_a_result_opens_its_place_card() {
        reset();
        let place = Place {
            id: None,
            name: "Tour Eiffel".into(),
            detail: "Champ de Mars, 75007 Paris".into(),
            lat: 48.8584,
            lng: 2.2945,
            category: Some("tourism".into()),
            osm_type: Some("way".into()),
            osm_id: Some(1),
        };
        STATE.with(|s| s.borrow_mut().results = vec![place.clone()]);
        pick_result(Some(0));
        assert_eq!(screen(), Screen::Place);
        assert_eq!(view_index(), 5);
        assert_eq!(STATE.with(|s| s.borrow().selected.clone()), Some(place));
        assert!(!STATE.with(|s| s.borrow().place_saved));
    }

    #[test]
    fn an_explore_chip_lists_the_category_nearest_first() {
        let _ui = testing::ui_lock();
        let mock = testing::serve(|req| match req.path() {
            "/api/v1/maps/overpass/nearby" => (
                200,
                r#"{ "count": 2, "results": [
                    { "osm_type": "node", "osm_id": 2, "lat": 48.900, "lng": 2.40, "name": "Loin", "category": "cafe" },
                    { "osm_type": "node", "osm_id": 1, "lat": 48.857, "lng": 2.353, "name": "Près", "category": "cafe" } ] }"#
                    .into(),
            ),
            _ => (404, "{}".into()),
        });
        signed_in_on(&mock);
        let (id, label) = explore::category_of_handler("cat_cafe").expect("a known chip");
        explore::explore(id, label);
        assert_eq!(screen(), Screen::Search);
        testing::wait_until(|| !STATE.with(|s| s.borrow().results.is_empty()));
        let names: Vec<String> = STATE.with(|s| s.borrow().results.iter().map(|p| p.name.clone()).collect());
        assert_eq!(names, ["Près", "Loin"], "the nearest place comes first");
        let seen = mock.seen();
        let q = seen.iter().find(|r| r.path() == "/api/v1/maps/overpass/nearby").expect("asked the server").query().to_string();
        assert!(q.contains("categories=cafe") && q.contains("radius=1500"), "{q}");
        assert!(STATE.with(|s| s.borrow().explore_center.is_some()), "the rows show their distance from the centre");
    }

    #[test]
    fn the_search_screen_shows_the_account_history_and_can_clear_it() {
        let _ui = testing::ui_lock();
        let mock = testing::serve(|req| match (req.method.as_str(), req.path()) {
            ("GET", "/api/v1/maps/search/history") => (
                200,
                r#"{ "history": [ { "query": "tour eiffel", "result_name": "Tour Eiffel", "result_lat": 48.85, "result_lng": 2.29 } ] }"#.into(),
            ),
            ("DELETE", "/api/v1/maps/search/history") => (200, "{}".into()),
            _ => (404, "{}".into()),
        });
        signed_in_on(&mock);
        open_search();
        testing::wait_until(|| !STATE.with(|s| s.borrow().history.is_empty()));
        pick_history(Some(0));
        assert_eq!(screen(), Screen::Place, "a history entry with a place opens its card");
        set_screen(Screen::Search);
        clear_history();
        assert!(STATE.with(|s| s.borrow().history.is_empty()));
        testing::wait_until(|| mock.seen().iter().any(|r| r.method == "DELETE"));
    }
}
