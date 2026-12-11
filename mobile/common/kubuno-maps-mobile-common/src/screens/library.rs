//! The library (`library.kbview`): the saved places and the tracks tab of the signed-in account.

use kubuno_mobile_account::spawn;
use kubuno_mobile_platform::storage::AppDir;
use kubuno_mobile_render::post_ui;

use crate::cache;
use crate::net::{self, Place};
use crate::publish::publish;
use crate::screens::account::{account_key, begin_sign_in};
use crate::screens::place::select_place;
use crate::state::{api, session_expired, set_screen, Screen, STATE};
use crate::tracks::{self, Tab};

/// The home sheet's « Traces GPX »: the library, on its tracks tab.
pub(crate) fn open_tracks() {
    STATE.with(|s| s.borrow_mut().library_tab = Tab::Tracks);
    open_library();
}

// ── Library (saved places) ───────────────────────────────────────────────────────────────────────────────────────

/// Open the library sheet: the saved places and tracks kept on the phone show at once, the server's lists replace
/// them when they arrive (`GET /places`, `GET /gpx`).
pub(crate) fn open_library() {
    set_screen(Screen::Library);
    let Some(api) = api() else {
        return publish();
    };
    let account = account_key();
    let cached = account.as_deref().and_then(|a| cache::load_places(&AppDir::cache(), a));
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        if s.saved.is_empty() {
            if let Some(rows) = cached {
                s.saved = rows;
            }
        }
        s.library_status = if s.saved.is_empty() { "Chargement…".into() } else { String::new() };
    });
    publish();
    if STATE.with(|s| s.borrow().library_tab) == Tab::Tracks {
        tracks::load_traces();
    }
    spawn(async move {
        let result = net::saved_places(&api).await;
        post_ui(move || finish_saved(result));
    });
}

pub(crate) fn finish_saved(result: Result<Vec<Place>, kubuno_mobile_account::ApiError>) {
    match result {
        Ok(places) => {
            cache::remember_places(account_key(), places.clone());
            STATE.with(|s| {
                let mut s = s.borrow_mut();
                s.library_status = if places.is_empty() { "Aucun lieu enregistré.".into() } else { String::new() };
                s.saved = places;
            });
        }
        Err(e) if session_expired(&e) => return begin_sign_in(),
        Err(e) => {
            log::warn!("KUBUNO: saved places failed: {e}");
            STATE.with(|s| {
                let mut s = s.borrow_mut();
                s.library_status = if s.saved.is_empty() {
                    "Lieux enregistrés indisponibles.".into()
                } else {
                    "Hors ligne : dernière liste connue.".into()
                };
            });
        }
    }
    publish();
}

/// A saved-place row was tapped: open its card (already saved).
pub(crate) fn pick_saved(item: Option<usize>) {
    let place = STATE.with(|s| item.and_then(|i| s.borrow().saved.get(i).cloned()));
    if let Some(place) = place {
        select_place(place, true);
    }
}

/// The trash button of a saved-place row: remove the place from the account (`DELETE /places/{id}`).
pub(crate) fn delete_saved(item: Option<usize>) {
    let place = STATE.with(|s| item.and_then(|i| s.borrow().saved.get(i).cloned()));
    let (Some(place), Some(api)) = (place, api()) else { return };
    let Some(id) = place.id.clone() else { return };
    STATE.with(|s| s.borrow_mut().saved.retain(|p| p.id.as_deref() != Some(id.as_str())));
    publish();
    spawn(async move {
        let result = net::delete_place(&api, &id).await;
        post_ui(move || match result {
            Ok(()) => open_library(),
            Err(e) if session_expired(&e) => begin_sign_in(),
            Err(e) => {
                log::warn!("KUBUNO: remove place failed: {e}");
                STATE.with(|s| s.borrow_mut().library_status = "Suppression impossible.".into());
                open_library();
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::Trace;
    use crate::state::screen;
    use crate::testing::{self, reset, signed_in_on};
    use crate::LIBRARY;
    use kubuno_mobile_render::render_view;

    /// The longest horizontal run of pixels of exactly `rgb` in `pm`.
    fn longest_run(pm: &kubuno_mobile_render::tiny_skia::Pixmap, rgb: [u8; 3]) -> usize {
        let w = pm.width() as usize;
        let (mut best, mut run) = (0, 0);
        for (i, px) in pm.data().as_chunks::<4>().0.iter().enumerate() {
            if i % w == 0 {
                run = 0;
            }
            if px[..3] == rgb && px[3] == 0xff {
                run += 1;
                best = best.max(run);
            } else {
                run = 0;
            }
        }
        best
    }

    #[test]
    fn the_active_library_tab_shows_its_underline_bar() {
        reset();
        for tab in [Tab::Places, Tab::Tracks] {
            STATE.with(|s| {
                let mut s = s.borrow_mut();
                s.screen = Screen::Library;
                s.library_tab = tab;
            });
            publish();
            let pm = render_view(LIBRARY, 1080, 2340, None, None).expect("render");
            // The bar is as wide as its tab (half the sheet): a long run of the accent colour. (It used to collapse to
            // nothing because the tab centred its children, giving the bar no width.)
            let run = longest_run(&pm, [0x1a, 0x73, 0xe8]);
            assert!(run >= 400, "{tab:?}: the active tab's bar is {run} px wide");
        }
    }

    #[test]
    fn tracks_list_open_import_and_delete() {
        let _ui = testing::ui_lock();
        let mock = testing::serve(|req| match (req.method.as_str(), req.path()) {
            ("GET", "/api/v1/maps/gpx") => (
                200,
                r#"{ "traces": [ { "id": "t1", "name": "Boucle", "distance_meters": 12400.0, "elevation_gain": 620.0, "duration_secs": 11400 } ] }"#.into(),
            ),
            ("GET", "/api/v1/maps/gpx/t1/track") => (
                200,
                r#"{ "track": { "points": [
                    { "lat": 45.0, "lng": 6.0, "ele": 1000.0, "dist": 0.0 },
                    { "lat": 45.01, "lng": 6.01, "ele": 1100.0, "dist": 1500.0 } ],
                  "distance_meters": 12400.0, "elevation_gain": 620.0, "elevation_loss": 600.0, "duration_secs": 11400 } }"#
                    .into(),
            ),
            ("POST", "/api/v1/maps/gpx") => (200, r#"{ "trace": { "id": "t2", "name": "Nouvelle" } }"#.into()),
            ("DELETE", "/api/v1/maps/gpx/t1") => (200, r#"{ "deleted": true }"#.into()),
            _ => (404, "{}".into()),
        });
        signed_in_on(&mock);
        STATE.with(|s| s.borrow_mut().screen = Screen::Library);
        tracks::show_tab(Tab::Tracks);
        testing::wait_until(|| !STATE.with(|s| s.borrow().traces.is_empty()));
        assert_eq!(tracks::summary(&STATE.with(|s| s.borrow().traces[0].clone())), "12 km · 620 m D+ · 3 h 10");

        tracks::open(Some(0));
        testing::wait_until(|| screen() == Screen::Track);
        assert_eq!(STATE.with(|s| s.borrow().track.as_ref().map(|t| t.track.points.len())), Some(2));

        tracks::upload("Nouvelle".into(), b"<gpx/>".to_vec());
        testing::wait_until(|| mock.seen().iter().filter(|r| r.method == "GET" && r.path() == "/api/v1/maps/gpx").count() >= 2);
        let up = mock.seen().into_iter().find(|r| r.method == "POST").expect("the file was posted");
        assert_eq!(up.target, "/api/v1/maps/gpx?name=Nouvelle");
        assert_eq!(up.body, "<gpx/>", "the raw file is the body");

        STATE.with(|s| s.borrow_mut().traces = vec![Trace { id: "t1".into(), name: "Boucle".into(), distance_m: 1.0, elevation_gain_m: 0.0, duration_secs: None }]);
        tracks::delete(Some(0));
        testing::wait_until(|| mock.seen().iter().any(|r| r.method == "DELETE" && r.path() == "/api/v1/maps/gpx/t1"));
    }
}
