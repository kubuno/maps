//! Kubuno Maps for mobile - the complete app, portable (no OS, no window system).
//!
//! The app is a set of `.kbview` screens (`views/`, edited in Visual Studio like every Kubuno view) rendered by the
//! shared Kubuno mobile renderer (`kubuno-mobile-render`, core repository), plus the one control the renderer does
//! not draw itself: the interactive themed map, [`MapView`] (`controls/`), registered as a host control. The account
//! comes from the core: the shared sign-in screens (`kubuno-mobile-signin`) and the session (`kubuno-mobile-account`).
//! The Android and iOS entry points (`../android`, `../ios`) hand [`APP`] to the shared shell of their OS.
//!
//! This module is the view-model: it holds the app state on the UI thread, runs the real Maps server calls off it
//! (`net`), and publishes the state to the data-bound screens. The flow mirrors the retired Kotlin `MapsViewModel`:
//! search (`/geocode/search`), a selected place, directions (`/routes`, OSRM), a simulated turn-by-turn navigation,
//! and the account's saved places (`/places`). The map is live: vector tiles drawn with the shared style (`tiles`, `raster`).
// Clippy on the Android target wrongly reports the (already `const`) thread-local initializers as non-const.
#![allow(clippy::missing_const_for_thread_local)]

mod cache;
mod controls;
mod explore;
#[cfg(test)]
mod geo_tests;
mod guidance;
mod locate;
mod nav;
mod net;
pub mod raster;
#[cfg(feature = "preview")]
pub mod preview;
mod share;
#[cfg(test)]
#[allow(dead_code)]
mod testing;
pub mod tiles;
mod tracks;

pub use controls::elevation::ElevationChart;
pub use controls::map_view::MapView;

use std::cell::RefCell;

use kubuno_maps_core::format::fmt_distance;
use kubuno_mobile_account::{platform_store, spawn, ApiClient, ApiError, ErrorClass, Session};
use kubuno_mobile_platform::location::{Position, WatchHandle};
use kubuno_mobile_platform::storage::AppDir;
use kubuno_mobile_render::{input_focus, post_ui, register_host_control, set_data, App, Scope, TapEvent};

use controls::{elevation, map_view};
use net::{HistoryEntry, Place, RouteOption, Trace};
use tracks::Tab;

/// The home screen: the full-screen map under the search bar and the explore sheet.
pub const HOME: &str = include_str!("views/home.kbview");
/// Directions: the route on the map and the transport modes.
pub const DIRECTIONS: &str = include_str!("views/directions.kbview");
/// The base map and overlay choices.
pub const LAYERS: &str = include_str!("views/layers.kbview");
/// Saved places, lists and tracks, under the signed-in account.
pub const LIBRARY: &str = include_str!("views/library.kbview");
/// Turn-by-turn navigation.
pub const NAVIGATION: &str = include_str!("views/navigation.kbview");
/// A place's card.
pub const PLACE: &str = include_str!("views/place.kbview");
/// Search with suggestions.
pub const SEARCH: &str = include_str!("views/search.kbview");
/// A recorded track.
pub const TRACK: &str = include_str!("views/track.kbview");

/// Where the shared sign-in screens start in [`VIEWS`].
const SIGNIN_FIRST: usize = 8;

/// Every screen: the app's own (the home screen first), then the shared sign-in screens of the core.
pub const VIEWS: &[&str] = &[
    HOME,
    DIRECTIONS,
    LAYERS,
    LIBRARY,
    NAVIGATION,
    PLACE,
    SEARCH,
    TRACK,
    kubuno_mobile_signin::SERVER,
    kubuno_mobile_signin::LOGIN,
    kubuno_mobile_signin::TOTP,
];

/// A travel mode, matching OSRM's profile names the Maps server accepts.
const MODE_DRIVING: &str = "driving";
const MODE_CYCLING: &str = "cycling";
const MODE_FOOT: &str = "foot";

/// Paris, the fallback centre (there is no GPS here): the default origin for directions and the first map centre.
/// `(lng, lat)`, the order the map and the shared engine project with.
const DEFAULT_CENTER: (f64, f64) = (2.3522, 48.8566);

/// Which full-screen view is shown; the whole-screen navigation is the app's state machine (data bindings fill each
/// screen's dynamic text and lists).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Screen {
    SignIn,
    Home,
    Search,
    Place,
    Directions,
    Navigation,
    Layers,
    Library,
    Track,
}

/// The app state, on the UI thread (the shell runs `setup`, the events and the rendering on one thread). Every change
/// is published to the renderer's data context with [`publish`]; background calls post their results back here.
struct State {
    screen: Screen,
    session: Option<Session>,
    account_label: String,
    account_server: String,
    /// The fallback origin for directions, `(lng, lat)`: the map centre (Paris at first), used while the user's position
    /// is not known.
    center: (f64, f64),

    // Search.
    search_status: String,
    results: Vec<Place>,
    search_gen: u64,
    /// The map centre an explore chip searched around: the result rows then show their distance from it.
    explore_center: Option<(f64, f64)>,
    /// Recent searches of the account (shown while the field is empty).
    history: Vec<HistoryEntry>,

    // The selected place (a saved one carries its server id) and what the card last said about sharing it.
    selected: Option<Place>,
    place_saved: bool,
    place_notice: String,
    /// Bumped by each long press on the map, so a late reverse lookup does not overwrite a newer pin.
    reverse_gen: u64,

    // Directions.
    dir_dest: Option<Place>,
    /// Whether the trip runs from the place to the map centre instead (the swap button).
    dir_reversed: bool,
    dir_mode: &'static str,
    routes: Vec<RouteOption>,
    route_sel: usize,
    dir_status: String,
    dir_gen: u64,

    // The user's position: the last fix (the blue dot, the start of directions), the line saying what went wrong with
    // the location, the passive watch behind the dot and the guidance watch of the navigation.
    me: Option<Position>,
    loc_notice: String,
    loc_watch: Option<WatchHandle>,
    nav_watch: Option<WatchHandle>,

    // Navigation (real guidance from the position; simulated when there is no position source).
    nav_live: nav::Live,
    nav_active: bool,
    nav_gen: u64,
    nav_distance: String,
    nav_instruction: String,
    /// Icon of the upcoming manoeuvre in the navigation banner (the view shows the one icon matching it: the renderer
    /// does not bind an `Icon`'s `Name`).
    nav_icon: &'static str,
    nav_eta: String,
    nav_remaining: String,

    // Library (saved places).
    saved: Vec<Place>,
    library_status: String,
    library_tab: Tab,
    traces: Vec<Trace>,
    traces_status: String,
    /// The track opened on the map, and a counter so a late answer for another track is dropped.
    track: Option<tracks::Opened>,
    track_gen: u64,
}

impl State {
    const fn new() -> Self {
        State {
            screen: Screen::SignIn,
            session: None,
            account_label: String::new(),
            account_server: String::new(),
            center: DEFAULT_CENTER,
            search_status: String::new(),
            results: Vec::new(),
            search_gen: 0,
            explore_center: None,
            history: Vec::new(),
            selected: None,
            place_saved: false,
            place_notice: String::new(),
            reverse_gen: 0,
            dir_dest: None,
            dir_reversed: false,
            dir_mode: MODE_DRIVING,
            routes: Vec::new(),
            route_sel: 0,
            dir_status: String::new(),
            dir_gen: 0,
            me: None,
            loc_notice: String::new(),
            loc_watch: None,
            nav_watch: None,
            nav_live: nav::Live::new(),
            nav_active: false,
            nav_gen: 0,
            nav_distance: String::new(),
            nav_instruction: String::new(),
            nav_icon: "ArrowUp",
            nav_eta: String::new(),
            nav_remaining: String::new(),
            saved: Vec::new(),
            library_status: String::new(),
            library_tab: Tab::Places,
            traces: Vec::new(),
            traces_status: String::new(),
            track: None,
            track_gen: 0,
        }
    }
}

thread_local! {
    static STATE: RefCell<State> = const { RefCell::new(State::new()) };
}

fn screen() -> Screen {
    STATE.with(|s| s.borrow().screen)
}

fn set_screen(screen: Screen) {
    STATE.with(|s| s.borrow_mut().screen = screen);
}

/// The authenticated API client of the current session, if signed in (cheap to clone, `Send`, moved into a worker).
fn api() -> Option<ApiClient> {
    STATE.with(|s| s.borrow().session.as_ref().map(|x| x.api.clone()))
}

/// Whether a transport error means the session is over (the refresh token was rejected): the user must sign in again.
/// Any other failure (offline, a server hiccup) leaves the session intact.
fn session_expired(e: &ApiError) -> bool {
    e.class() == ErrorClass::SessionExpired
}

/// `"1"` when `on`, else empty: what a `Visible="{Bind …}"` flag reads.
fn flag(on: bool) -> &'static str {
    if on {
        "1"
    } else {
        ""
    }
}

/// The button colour of a travel mode in the directions card: the chosen one is the darker.
fn mode_color(chosen: &str, mode: &str) -> &'static str {
    if chosen == mode {
        "#0B57D0"
    } else {
        "#3B8BF0"
    }
}

/// The colours of a library tab: the label, and the bar under it.
fn tab_colors(on: bool) -> (&'static str, &'static str) {
    if on {
        ("#1A73E8", "#1A73E8")
    } else {
        ("#5F6368", "#FFFFFF")
    }
}

/// Publish the app state to the views (`{Bind …}` / `Repeater`). While signing in, the shared sign-in publishes its
/// own data instead.
fn publish() {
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
fn endpoint_labels(s: &State) -> (String, String) {
    let here = if s.me.is_some() { "Ma position" } else { "Centre de la carte" };
    let place = s.dir_dest.as_ref().map(|p| p.name.clone()).unwrap_or_default();
    if s.dir_reversed {
        (place, here.to_string())
    } else {
        (here.to_string(), place)
    }
}

/// Where a trip starts (or ends, once swapped): the user's position when it is known, else the map centre.
fn here_or_centre(s: &State) -> (f64, f64) {
    s.me.map_or(s.center, |p| (p.longitude, p.latitude))
}

/// The index into [`VIEWS`] the current screen maps to (the shell renders this).
fn view_index() -> usize {
    match screen() {
        Screen::SignIn => SIGNIN_FIRST + kubuno_mobile_signin::view_index(),
        Screen::Home => 0,
        Screen::Directions => 1,
        Screen::Layers => 2,
        Screen::Library => 3,
        Screen::Navigation => 4,
        Screen::Place => 5,
        Screen::Search => 6,
        Screen::Track => 7,
    }
}

/// Handle an event of the view on screen. While signing in, the shared sign-in handles it; otherwise this is the
/// app's whole interaction: opening screens, running a search, selecting a result or saved place, computing and
/// starting a route, and signing out.
fn on_event(ev: &TapEvent) {
    if screen() == Screen::SignIn {
        kubuno_mobile_signin::handle(ev);
        return;
    }
    if let Some((id, label)) = explore::category_of_handler(&ev.handler) {
        return explore::explore(id, label);
    }
    match ev.handler.as_str() {
        "open_search" => open_search(),
        "run_search" => start_search(ev.text.as_deref().unwrap_or_default()),
        "pick_result" => pick_result(ev.item),
        "pick_history" => pick_history(ev.item),
        "clear_history" => clear_history(),
        "open_library" => open_library(),
        "open_layers" => set_screen(Screen::Layers),
        // « Plan » is the one basemap on offer (the live vector map): choosing it just closes the panel.
        "pick_plan" => go_home(),
        "close" => go_home(),
        "hold_map" => hold_map(ev.x, ev.y),
        "start_directions" => start_directions(),
        "swap" => swap_endpoints(),
        "mode_driving" => set_mode(MODE_DRIVING),
        "mode_cycling" => set_mode(MODE_CYCLING),
        "mode_foot" => set_mode(MODE_FOOT),
        "select_route" => select_route(ev.item),
        "locate" => locate::locate_tap(),
        "start_nav" => nav::start(),
        "stop_nav" => stop_nav(),
        "save_place" => do_save_place(),
        "share_place" => share::share_place(),
        "copy_place" => share::copy_coordinates(),
        "pick_saved" => pick_saved(ev.item),
        "delete_saved" => delete_saved(ev.item),
        "tab_places" => tracks::show_tab(Tab::Places),
        "tab_tracks" => tracks::show_tab(Tab::Tracks),
        "open_tracks" => open_tracks(),
        "pick_trace" => tracks::open(ev.item),
        "delete_trace" => tracks::delete(ev.item),
        "import_gpx" => tracks::import(),
        "close_track" => close_track(),
        "sign_out" => sign_out(),
        _ => {}
    }
}

/// Back to the home map: drop the selected place, the route and the navigation, and clear the map overlay.
fn go_home() {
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

/// The home sheet's « Traces GPX »: the library, on its tracks tab.
fn open_tracks() {
    STATE.with(|s| s.borrow_mut().library_tab = Tab::Tracks);
    open_library();
}

/// The track card's close button: back to the map.
fn close_track() {
    go_home();
}

/// A finger held on the map: drop a pin there and ask the server what is at that point.
fn hold_map(x: f32, y: f32) {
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

fn finish_reverse(gen: u64, at: (f64, f64), result: Result<Option<Place>, ApiError>) {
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

// ── Search ────────────────────────────────────────────────────────────────────────────────────────────────────────

/// Open the full-screen search, focus the field (brings up the keyboard) and show the prompt.
fn open_search() {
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
fn load_history() {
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

/// The cache key of the signed-in account.
fn account_key() -> Option<String> {
    STATE.with(|s| s.borrow().session.as_ref().map(cache::account_key))
}

/// A recent search was tapped: open the place it led to, or run the search again when it kept none.
fn pick_history(item: Option<usize>) {
    let entry = STATE.with(|s| item.and_then(|i| s.borrow().history.get(i).cloned()));
    match entry {
        Some(HistoryEntry { place: Some(place), .. }) => select_place(place, false),
        Some(HistoryEntry { query, place: None }) => start_search(&query),
        None => {}
    }
}

/// « Effacer »: forget the recent searches here and on the server.
fn clear_history() {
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
fn start_search(query: &str) {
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

fn finish_search(gen: u64, query: String, result: Result<Vec<Place>, kubuno_mobile_account::ApiError>) {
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
fn pick_result(item: Option<usize>) {
    let place = STATE.with(|s| item.and_then(|i| s.borrow().results.get(i).cloned()));
    if let Some(place) = place {
        select_place(place, false);
    }
}

// ── Selected place ───────────────────────────────────────────────────────────────────────────────────────────────

/// Show a place's card: drop its pin, centre the map on it, and remember whether it is already saved.
fn select_place(place: Place, saved: bool) {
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
fn do_save_place() {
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

// ── Directions / routing ─────────────────────────────────────────────────────────────────────────────────────────

/// Start directions to the selected place (from the map centre), in the current mode, and compute the route.
fn start_directions() {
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
fn swap_endpoints() {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.dir_reversed = !s.dir_reversed;
    });
    recompute_route();
}

fn set_mode(mode: &'static str) {
    STATE.with(|s| s.borrow_mut().dir_mode = mode);
    recompute_route();
}

/// Compute the route for the current destination and mode (`POST /routes`); a straight placeholder line shows while
/// the real geometry is fetched, then the alternatives and the steps fill in.
fn recompute_route() {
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

fn finish_route(gen: u64, result: Result<Vec<RouteOption>, kubuno_mobile_account::ApiError>) {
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

fn select_route(item: Option<usize>) {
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
fn draw_selected_route() {
    let geometry = STATE.with(|s| {
        let s = s.borrow();
        s.routes.get(s.route_sel).map(|r| r.geometry.clone())
    });
    if let Some(geometry) = geometry {
        map_view::fit(&geometry);
        map_view::set_route(geometry);
    }
}

// ── Navigation (real guidance in `nav`; the simulation below is its fallback) ───────────────────────────────────

/// One navigation frame: the instruction banner and the remaining line, and where to centre the map.
#[derive(Clone, Debug, PartialEq)]
struct NavTick {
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
fn build_nav_ticks(route: &RouteOption) -> Vec<NavTick> {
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

fn nav_tick(gen: u64, tick: NavTick) {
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
fn stop_nav() {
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

// ── Library (saved places) ───────────────────────────────────────────────────────────────────────────────────────

/// Open the library sheet: the saved places and tracks kept on the phone show at once, the server's lists replace
/// them when they arrive (`GET /places`, `GET /gpx`).
fn open_library() {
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

fn finish_saved(result: Result<Vec<Place>, kubuno_mobile_account::ApiError>) {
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
fn pick_saved(item: Option<usize>) {
    let place = STATE.with(|s| item.and_then(|i| s.borrow().saved.get(i).cloned()));
    if let Some(place) = place {
        select_place(place, true);
    }
}

/// The trash button of a saved-place row: remove the place from the account (`DELETE /places/{id}`).
fn delete_saved(item: Option<usize>) {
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

/// The friendly French label for a place category (an OSM `category`/`type`); « Lieu » when unknown.
fn category_label(category: Option<&str>) -> String {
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

// ── Account ─────────────────────────────────────────────────────────────────────────────────────────────────────

/// Show the shared sign-in screens; the session comes back to [`signed_in`].
fn begin_sign_in() {
    nav::stop();
    locate::forget();
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.session = None;
        s.nav_active = false;
        // Nothing of the previous account stays in memory.
        s.saved.clear();
        s.traces.clear();
        s.history.clear();
        s.track = None;
    });
    map_view::clear_all();
    set_screen(Screen::SignIn);
    kubuno_mobile_signin::start("Kubuno Maps", signed_in);
}

/// A session is open (just signed in, or restored at launch): show the map and fetch the profile.
fn signed_in(session: Session) {
    log::info!("KUBUNO: Maps session for {} on {}", session.account.label, session.account.server);
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.account_label = session.account.label.clone();
        s.account_server =
            session.account.server.split_once("://").map_or(session.account.server.clone(), |(_, h)| h.into());
        s.session = Some(session);
        s.screen = Screen::Home;
    });
    publish();
    refresh_profile();
}

/// Fetch the user's profile through the session (`GET /api/v1/me`, refreshing the access token when needed): it keeps
/// the account name current and proves the session works. An expired session sends the user back to sign in.
fn refresh_profile() {
    let Some(session) = STATE.with(|s| s.borrow().session.clone()) else { return };
    spawn(async move {
        let result = session.me().await;
        post_ui(move || match result {
            Ok(user) => {
                log::info!("KUBUNO: profile OK ({})", user.label());
                STATE.with(|s| s.borrow_mut().account_label = user.label());
                publish();
            }
            Err(e) if e.is_session_expired() => {
                log::warn!("KUBUNO: the session has expired: sign in again");
                begin_sign_in();
            }
            // Offline or a server hiccup: the session stays, the last known name too.
            Err(e) => log::warn!("KUBUNO: profile not refreshed: {e}"),
        });
    });
}

/// Sign out: close the server session (best effort), forget the account here, back to the sign-in screens.
fn sign_out() {
    let Some(session) = STATE.with(|s| s.borrow_mut().session.take()) else { return begin_sign_in() };
    // What the phone kept for the account goes with the session.
    let account = cache::account_key(&session);
    spawn({
        let account = account.clone();
        async move { cache::clear(&AppDir::cache(), &account) }
    });
    spawn(async move {
        let result = session.sign_out(platform_store()).await;
        post_ui(move || {
            if let Err(e) = result {
                log::warn!("KUBUNO: sign-out: {e}");
            }
            log::info!("KUBUNO: signed out");
            begin_sign_in();
        });
    });
}

/// Register the app's host controls, then reopen the last session (or start the sign-in). The shell calls it once, on
/// its UI thread, after installing the OS secret store and before the first frame (through [`APP`]); a tool rendering
/// the views off-device calls it first too.
/// Register the host controls only (the preview scenes need them without opening a session).
#[cfg(feature = "preview")]
pub(crate) fn register_host_control_for_preview() {
    register_host_control("MapView", preview::map());
    register_host_control("ElevationChart", ElevationChart);
}

pub fn setup() {
    register_host_control("MapView", MapView::default());
    register_host_control("ElevationChart", ElevationChart);
    match Session::restore_last(platform_store()) {
        Ok(Some(session)) => signed_in(session),
        Ok(None) => begin_sign_in(),
        Err(e) => {
            log::error!("KUBUNO: cannot restore the session: {e}");
            begin_sign_in();
        }
    }
}

/// The Maps app, as the shells run it: its screens, the setup, and the navigation wiring (the shell asks
/// [`view_index`] which screen to show and hands events to [`on_event`]).
pub const APP: App =
    App { id: "maps", label: "Kubuno Maps", views: VIEWS, setup, on_event: Some(on_event), view_index: Some(view_index) };

#[cfg(test)]
mod tests {
    use super::*;
    use kubuno_mobile_render::render_view;

    /// Reset the state between tests (they share the one thread-local).
    fn reset() {
        STATE.with(|s| *s.borrow_mut() = State::new());
    }

    #[test]
    fn every_screen_renders() {
        setup();
        for src in VIEWS {
            assert!(render_view(src, 1080, 2340, None, None).is_some());
        }
    }

    #[test]
    fn a_launch_without_an_account_opens_the_sign_in() {
        reset();
        STATE.with(|s| s.borrow_mut().screen = Screen::SignIn);
        assert_eq!(screen(), Screen::SignIn);
        assert_eq!(view_index(), SIGNIN_FIRST, "the server screen of the shared sign-in");
    }

    #[test]
    fn home_draws_the_map_full_bleed() {
        let pm = render_view(HOME, 1080, 2340, None, None).expect("render");
        // Mid-screen sits on the map (the themed basemap snapshot), not on a flat white page.
        let p = pm.pixel(540, 1000).expect("pixel");
        assert!(!(p.red() == 0xff && p.green() == 0xff && p.blue() == 0xff), "the map is painted behind the overlays");
    }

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
    fn no_screen_uses_the_navigation_icon_the_renderer_cannot_draw() {
        // The renderer's `Navigation` outline is malformed and draws nothing: the white arrow in the blue circle of a
        // route alternative (and on the start buttons) vanished. The screens use icons that draw.
        for src in VIEWS {
            assert!(!src.contains("Name=\"Navigation\""), "a view still uses the Navigation icon");
        }
    }

    #[test]
    fn the_layers_panel_offers_the_plan_and_leaves_the_unavailable_basemaps_inert() {
        setup_controls_only();
        let hits = kubuno_mobile_render::view_hits(LAYERS, 1080, 2340, None, None);
        let mut handlers: Vec<String> = hits.iter().flat_map(|h| h.events.iter().map(|(_, f)| f.clone())).collect();
        handlers.sort();
        handlers.dedup();
        assert_eq!(handlers, ["close", "pick_plan"], "the plan and the close button react; satellite and relief do not");
        assert!(LAYERS.contains("Indisponible"));
        reset();
        STATE.with(|s| s.borrow_mut().screen = Screen::Layers);
        on_event(&TapEvent { name: None, handler: "pick_plan".into(), x: 0.0, y: 0.0, text: None, key: None, item: None });
        assert_eq!(screen(), Screen::Home, "choosing the plan closes the panel");
    }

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

    #[test]
    fn category_labels_are_french() {
        assert_eq!(category_label(None), "Lieu");
        assert_eq!(category_label(Some("tourism")), "Tourisme");
        assert_eq!(category_label(Some("restaurant")), "Restaurant");
    }

    // ── Against a mock server: the real API client, the real requests ─────────────────────────────────────────────

    use crate::testing::{self, Mock};

    /// Sign the app in on `mock` and show the home map.
    fn signed_in_on(mock: &Mock) {
        testing::reset();
        let session = testing::test_session(&mock.base);
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            s.session = Some(session);
            s.screen = Screen::Home;
        });
    }

    fn eiffel() -> Place {
        Place {
            id: None,
            name: "Tour Eiffel".into(),
            detail: "Champ de Mars, Paris".into(),
            lat: 48.8584,
            lng: 2.2945,
            category: Some("tourism".into()),
            osm_type: Some("way".into()),
            osm_id: Some(5013364),
        }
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

    fn setup_controls_only() {
        register_host_control("MapView", MapView::default());
        register_host_control("ElevationChart", ElevationChart);
    }
}
