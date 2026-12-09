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
//! and the account's saved places (`/places`). Live vector tiles are not here - the map stays the themed snapshot.
// Clippy on the Android target wrongly reports the (already `const`) thread-local initializers as non-const.
#![allow(clippy::missing_const_for_thread_local)]

mod controls;
mod net;

pub use controls::map_view::MapView;

use std::cell::RefCell;
use std::time::Duration;

use kubuno_mobile_account::{platform_store, spawn, ApiClient, ApiError, ErrorClass, Session};
use kubuno_mobile_render::{input_focus, post_ui, register_host_control, set_data, App, Scope, TapEvent};

use controls::map_view;
use net::{Place, RouteOption};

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
}

/// The app state, on the UI thread (the shell runs `setup`, the events and the rendering on one thread). Every change
/// is published to the renderer's data context with [`publish`]; background calls post their results back here.
struct State {
    screen: Screen,
    session: Option<Session>,
    account_label: String,
    account_server: String,
    /// The current origin for directions, `(lng, lat)` (the map centre; Paris until there is a location source).
    center: (f64, f64),

    // Search.
    search_status: String,
    results: Vec<Place>,
    search_gen: u64,

    // The selected place and whether it is saved.
    selected: Option<Place>,
    place_saved: bool,

    // Directions.
    dir_dest: Option<Place>,
    dir_mode: &'static str,
    routes: Vec<RouteOption>,
    route_sel: usize,
    dir_status: String,
    dir_gen: u64,

    // Navigation (simulated, no GPS).
    nav_active: bool,
    nav_gen: u64,
    nav_distance: String,
    nav_instruction: String,
    nav_eta: String,
    nav_remaining: String,

    // Library (saved places).
    saved: Vec<Place>,
    library_status: String,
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
            selected: None,
            place_saved: false,
            dir_dest: None,
            dir_mode: MODE_DRIVING,
            routes: Vec::new(),
            route_sel: 0,
            dir_status: String::new(),
            dir_gen: 0,
            nav_active: false,
            nav_gen: 0,
            nav_distance: String::new(),
            nav_instruction: String::new(),
            nav_eta: String::new(),
            nav_remaining: String::new(),
            saved: Vec::new(),
            library_status: String::new(),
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

/// Publish the app state to the views (`{Bind …}` / `Repeater`). While signing in, the shared sign-in publishes its
/// own data instead.
fn publish() {
    if screen() == Screen::SignIn {
        return;
    }
    let scope = STATE.with(|s| {
        let s = s.borrow();
        let sel = s.selected.as_ref();
        let steps = s.routes.get(s.route_sel).map(|r| r.steps.as_slice()).unwrap_or(&[]);
        Scope::new()
            .set("account_label", s.account_label.clone())
            .set("account_server", s.account_server.clone())
            // Search.
            .set("status", s.search_status.clone())
            .list(
                "results",
                s.results.iter().map(|p| Scope::new().set("name", p.name.clone()).set("detail", p.detail.clone())).collect(),
            )
            // Selected place.
            .set("place_name", sel.map(|p| p.name.clone()).unwrap_or_default())
            .set("place_category", category_label(sel.and_then(|p| p.category.as_deref())))
            .set("place_address", sel.map(|p| p.detail.clone()).unwrap_or_default())
            .set("save_label", if s.place_saved { "Enregistré" } else { "Enregistrer" })
            // Directions.
            .set("dir_origin", "Ma position")
            .set("dir_dest", s.dir_dest.as_ref().map(|p| p.name.clone()).unwrap_or_default())
            .set("dir_status", s.dir_status.clone())
            .list(
                "routes",
                s.routes
                    .iter()
                    .map(|r| Scope::new().set("route_duration", r.duration_text()).set("route_distance", r.distance_text()))
                    .collect(),
            )
            .list(
                "steps",
                steps
                    .iter()
                    .map(|st| {
                        Scope::new()
                            .set("step_instruction", st.instruction.clone())
                            .set("step_distance", kubuno_maps_core::format::fmt_distance(st.distance_m))
                    })
                    .collect(),
            )
            // Navigation.
            .set("nav_distance", s.nav_distance.clone())
            .set("nav_instruction", s.nav_instruction.clone())
            .set("nav_eta", s.nav_eta.clone())
            .set("nav_remaining", s.nav_remaining.clone())
            // Library.
            .set("library_status", s.library_status.clone())
            .list(
                "saved",
                s.saved.iter().map(|p| Scope::new().set("name", p.name.clone()).set("detail", p.detail.clone())).collect(),
            )
    });
    set_data(scope);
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
    match ev.handler.as_str() {
        "open_search" => open_search(),
        "run_search" => start_search(ev.text.as_deref().unwrap_or_default()),
        "pick_result" => pick_result(ev.item),
        "open_library" => open_library(),
        "open_layers" => set_screen(Screen::Layers),
        "close" => go_home(),
        "start_directions" => start_directions(),
        "mode_driving" => set_mode(MODE_DRIVING),
        "mode_cycling" => set_mode(MODE_CYCLING),
        "mode_foot" => set_mode(MODE_FOOT),
        "select_route" => select_route(ev.item),
        "start_nav" => start_nav(),
        "stop_nav" => stop_nav(),
        "save_place" => do_save_place(),
        "pick_saved" => pick_saved(ev.item),
        "sign_out" => sign_out(),
        _ => {}
    }
}

/// Back to the home map: drop the selected place, the route and the navigation, and clear the map overlay.
fn go_home() {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.screen = Screen::Home;
        s.selected = None;
        s.dir_dest = None;
        s.routes.clear();
        s.route_sel = 0;
        s.dir_status.clear();
        s.nav_active = false;
        s.nav_gen = s.nav_gen.wrapping_add(1);
    });
    map_view::clear();
    publish();
}

// ── Search ────────────────────────────────────────────────────────────────────────────────────────────────────────

/// Open the full-screen search, focus the field (brings up the keyboard) and show the prompt.
fn open_search() {
    set_screen(Screen::Search);
    input_focus("query");
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.search_status = "Saisissez un lieu ou une adresse, puis validez".into();
        s.results.clear();
    });
    publish();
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
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.selected = Some(place);
        s.place_saved = saved;
        s.screen = Screen::Place;
    });
    map_view::clear_route();
    map_view::set_marker(lng, lat);
    map_view::focus(lng, lat);
    publish();
}

/// Save the selected place to the account (`POST /places`); the button then reads « Enregistré ».
fn do_save_place() {
    let (place, saved) = STATE.with(|s| {
        let s = s.borrow();
        (s.selected.clone(), s.place_saved)
    });
    let (Some(place), Some(api)) = (place, api()) else { return };
    if saved {
        return;
    }
    spawn(async move {
        let result = net::save_place(&api, &place).await;
        post_ui(move || {
            match result {
                Ok(()) => {
                    STATE.with(|s| s.borrow_mut().place_saved = true);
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
        s.dir_mode = MODE_DRIVING;
        s.routes.clear();
        s.route_sel = 0;
        s.screen = Screen::Directions;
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
    let (dest, mode, origin) = STATE.with(|s| {
        let s = s.borrow();
        (s.dir_dest.clone(), s.dir_mode, s.center)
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
    map_view::set_route(vec![origin, dest.lnglat()]);
    publish();
    let dest = dest.lnglat();
    spawn(async move {
        let result = net::compute_route(&api, origin, dest, mode).await;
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

/// Draw the selected route's geometry on the map and centre the map on its middle point.
fn draw_selected_route() {
    let geometry = STATE.with(|s| {
        let s = s.borrow();
        s.routes.get(s.route_sel).map(|r| r.geometry.clone())
    });
    if let Some(geometry) = geometry {
        if let Some(&mid) = geometry.get(geometry.len() / 2) {
            map_view::focus(mid.0, mid.1);
        }
        map_view::set_route(geometry);
    }
}

// ── Navigation (simulated, no GPS) ───────────────────────────────────────────────────────────────────────────────

/// One navigation frame: the instruction banner and the remaining line, and where to centre the map.
#[derive(Clone, Debug, PartialEq)]
struct NavTick {
    distance: String,
    instruction: String,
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
            eta: kubuno_maps_core::format::fmt_duration_short(remaining_dur),
            remaining: format!("{} restants", kubuno_maps_core::format::fmt_distance(remaining_dist)),
            focus: (step.lng != 0.0 || step.lat != 0.0).then_some((step.lng, step.lat)),
        });
    }
    ticks
}

/// Start the (simulated) turn-by-turn navigation on the selected route: show the first instruction now and advance
/// one step at a time on a timer, posting each frame back to the UI thread.
fn start_nav() {
    let route = STATE.with(|s| {
        let s = s.borrow();
        s.routes.get(s.route_sel).cloned()
    });
    let Some(route) = route else { return };
    if route.steps.is_empty() {
        return;
    }
    let gen = STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.nav_active = true;
        s.nav_gen = s.nav_gen.wrapping_add(1);
        s.screen = Screen::Navigation;
        s.nav_gen
    });
    let ticks = build_nav_ticks(&route);
    if let Some(first) = ticks.first().cloned() {
        nav_tick(gen, first);
    }
    let rest: Vec<NavTick> = ticks.into_iter().skip(1).collect();
    std::thread::spawn(move || {
        for t in rest {
            std::thread::sleep(Duration::from_millis(1500));
            post_ui(move || nav_tick(gen, t));
        }
    });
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
        s.nav_eta = tick.eta;
        s.nav_remaining = tick.remaining;
    });
    if let Some((lng, lat)) = tick.focus {
        map_view::focus(lng, lat);
    }
    publish();
}

/// Quit navigation: cancel the timer (by bumping the generation) and return to the directions screen.
fn stop_nav() {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.nav_active = false;
        s.nav_gen = s.nav_gen.wrapping_add(1);
        s.screen = Screen::Directions;
    });
    draw_selected_route();
    publish();
}

// ── Library (saved places) ───────────────────────────────────────────────────────────────────────────────────────

/// Open the library sheet and load the account's saved places (`GET /places`).
fn open_library() {
    set_screen(Screen::Library);
    let Some(api) = api() else {
        return publish();
    };
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.library_status = "Chargement…".into();
        s.saved.clear();
    });
    publish();
    spawn(async move {
        let result = net::saved_places(&api).await;
        post_ui(move || finish_saved(result));
    });
}

fn finish_saved(result: Result<Vec<Place>, kubuno_mobile_account::ApiError>) {
    match result {
        Ok(places) => STATE.with(|s| {
            let mut s = s.borrow_mut();
            s.library_status = if places.is_empty() { "Aucun lieu enregistré.".into() } else { String::new() };
            s.saved = places;
        }),
        Err(e) if session_expired(&e) => return begin_sign_in(),
        Err(e) => {
            log::warn!("KUBUNO: saved places failed: {e}");
            STATE.with(|s| s.borrow_mut().library_status = "Lieux enregistrés indisponibles.".into());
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
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.session = None;
        s.nav_active = false;
    });
    map_view::clear();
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
pub fn setup() {
    register_host_control("MapView", MapView::default());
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

    #[test]
    fn picking_a_result_opens_its_place_card() {
        reset();
        let place = Place {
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
                net::NavStep { instruction: "Départ sur A".into(), distance_m: 600.0, lng: 2.35, lat: 48.85 },
                net::NavStep { instruction: "Tournez à droite sur B".into(), distance_m: 400.0, lng: 2.355, lat: 48.855 },
                net::NavStep { instruction: "Arrivée".into(), distance_m: 0.0, lng: 2.36, lat: 48.86 },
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
}
