//! Publishing the app state to the data-bound views (`{Bind ...}` / `Repeater`).

use kubuno_maps_core::format::fmt_distance;
use kubuno_mobile_render::{set_data, Scope};

use crate::controls::map_view;
use crate::net::Place;
use crate::screens::place::category_label;
use crate::state::{flag, screen, Screen, State, MODE_CYCLING, MODE_DRIVING, MODE_FOOT, STATE};
use crate::tracks::{self, Tab};
use crate::{locate, share};

/// The button colour of a travel mode in the directions card: the chosen one is the darker.
pub(crate) fn mode_color(chosen: &str, mode: &str) -> &'static str {
    if chosen == mode {
        "#0B57D0"
    } else {
        "#3B8BF0"
    }
}

/// The colours of a library tab: the label, and the bar under it.
pub(crate) fn tab_colors(on: bool) -> (&'static str, &'static str) {
    if on {
        ("#1A73E8", "#1A73E8")
    } else {
        ("#5F6368", "#FFFFFF")
    }
}

/// Publish the app state to the views (`{Bind …}` / `Repeater`). While signing in, the shared sign-in publishes its
/// own data instead.
pub(crate) fn publish() {
    if screen() == Screen::SignIn {
        return;
    }
    // The saved places are pins on the map (shown on the screens without a route).
    let saved_pins: Vec<(f64, f64)> = STATE.with(|s| s.borrow().saved.iter().map(Place::lnglat).collect());
    map_view::set_saved(saved_pins);
    let scope = STATE.with(|s| {
        let s = s.borrow();
        let sel = s.selected.as_ref();
        let steps = s.routes.get(s.route_sel).map(|r| r.steps.as_slice()).unwrap_or(&[]);
        let (origin, dest) = endpoint_labels(&s);
        let (places_color, places_bar) = tab_colors(s.library_tab == Tab::Places);
        let (tracks_color, tracks_bar) = tab_colors(s.library_tab == Tab::Tracks);
        let (track_distance, track_gain, track_duration) =
            s.track.as_ref().map(|t| tracks::stats(&t.track)).unwrap_or_default();
        Scope::new()
            .set("account_label", s.account_label.clone())
            .set("account_server", s.account_server.clone())
            // Search: the status line, the results (an explore result shows its distance from the centre), the recent
            // searches and the category chips (shown while nothing is listed).
            .set("status", s.search_status.clone())
            .list(
                "results",
                s.results
                    .iter()
                    .map(|p| {
                        let detail = match s.explore_center {
                            Some(c) => fmt_distance(kubuno_maps_core::geo::haversine([c.0, c.1], [p.lng, p.lat])),
                            None => p.detail.clone(),
                        };
                        Scope::new().set("name", p.name.clone()).set("detail", detail)
                    })
                    .collect(),
            )
            .set("show_suggestions", flag(s.results.is_empty()))
            .set("has_history", flag(s.results.is_empty() && !s.history.is_empty()))
            .list(
                "history",
                s.history
                    .iter()
                    .map(|h| {
                        let detail = h.place.as_ref().map(|p| p.name.clone()).unwrap_or_default();
                        Scope::new().set("history_query", h.query.clone()).set("history_place", detail)
                    })
                    .collect(),
            )
            // Selected place.
            .set("place_name", sel.map(|p| p.name.clone()).unwrap_or_default())
            .set("place_category", category_label(sel.and_then(|p| p.category.as_deref())))
            .set("place_address", sel.map(|p| p.detail.clone()).unwrap_or_default())
            .set("place_coordinates", sel.map(share::coordinates_text).unwrap_or_default())
            .set("save_label", if s.place_saved { "Enregistré" } else { "Enregistrer" })
            .set("place_notice", s.place_notice.clone())
            .set("has_place_notice", flag(!s.place_notice.is_empty()))
            // Directions.
            .set("dir_origin", origin)
            .set("dir_dest", dest)
            .set("dir_status", s.dir_status.clone())
            .set("mode_bg_driving", mode_color(s.dir_mode, MODE_DRIVING))
            .set("mode_bg_cycling", mode_color(s.dir_mode, MODE_CYCLING))
            .set("mode_bg_foot", mode_color(s.dir_mode, MODE_FOOT))
            .list(
                "routes",
                s.routes
                    .iter()
                    .enumerate()
                    .map(|(i, r)| {
                        Scope::new()
                            .set("route_duration", r.duration_text())
                            .set("route_distance", r.distance_text())
                            .set("route_bg", if i == s.route_sel { "#D3E3FD" } else { "#F1F3F4" })
                    })
                    .collect(),
            )
            .list(
                "steps",
                steps
                    .iter()
                    .map(|st| {
                        Scope::new()
                            .set("step_instruction", st.instruction.clone())
                            .set("step_distance", fmt_distance(st.distance_m))
                    })
                    .collect(),
            )
            // The user's position: the button (shown when the device can locate itself) and the line under the map.
            .set("has_locator", flag(locate::has_locator()))
            .set("locate_color", if s.me.is_some() { "#1A73E8" } else { "#5F6368" })
            .set("loc_notice", s.loc_notice.clone())
            .set("has_loc_notice", flag(!s.loc_notice.is_empty()))
            // Navigation.
            .set("nav_distance", s.nav_distance.clone())
            .set("nav_instruction", s.nav_instruction.clone())
            .set("nav_icon_left", flag(s.nav_icon == "CornerUpLeft"))
            .set("nav_icon_right", flag(s.nav_icon == "CornerUpRight"))
            .set("nav_icon_straight", flag(s.nav_icon == "ArrowUp"))
            .set("nav_icon_uturn", flag(s.nav_icon == "Undo2"))
            .set("nav_icon_round", flag(s.nav_icon == "RefreshCw"))
            .set("nav_icon_arrive", flag(s.nav_icon == "Flag"))
            .set("nav_eta", s.nav_eta.clone())
            .set("nav_remaining", s.nav_remaining.clone())
            // Library: the two tabs, the saved places and the tracks.
            .set("library_status", s.library_status.clone())
            .set("show_places", flag(s.library_tab == Tab::Places))
            .set("show_tracks", flag(s.library_tab == Tab::Tracks))
            .set("tab_places_color", places_color)
            .set("tab_places_bar", places_bar)
            .set("tab_tracks_color", tracks_color)
            .set("tab_tracks_bar", tracks_bar)
            .set("traces_status", s.traces_status.clone())
            .list(
                "saved",
                s.saved.iter().map(|p| Scope::new().set("name", p.name.clone()).set("detail", p.detail.clone())).collect(),
            )
            .list(
                "traces",
                s.traces
                    .iter()
                    .map(|t| Scope::new().set("trace_name", t.name.clone()).set("trace_detail", tracks::summary(t)))
                    .collect(),
            )
            // The opened track's card.
            .set("track_name", s.track.as_ref().map(|t| t.trace.name.clone()).unwrap_or_default())
            .set("track_distance", track_distance)
            .set("track_gain", track_gain)
            .set("track_duration", track_duration)
    });
    set_data(scope);
}

/// The two ends of the trip as the directions card writes them, `(origin, destination)`: the user's position when it is
/// known, the map centre otherwise; the swap button turns the trip round.
pub(crate) fn endpoint_labels(s: &State) -> (String, String) {
    let here = if s.me.is_some() { "Ma position" } else { "Centre de la carte" };
    let place = s.dir_dest.as_ref().map(|p| p.name.clone()).unwrap_or_default();
    if s.dir_reversed {
        (place, here.to_string())
    } else {
        (here.to_string(), place)
    }
}
