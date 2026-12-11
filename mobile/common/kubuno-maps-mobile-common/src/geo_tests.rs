//! The user's position in the app, against the scripted locator (permission flow, blue dot, start point of directions,
//! real guidance, off-route recomputation, explore around the user) and the fake Maps server of the other tests.

use std::sync::Arc;

use kubuno_mobile_platform::location::{self, Accuracy, Permission, Position, ScriptedLocator};
use kubuno_mobile_platform::PlatformError;
use kubuno_mobile_render::run_ui_tasks;

use crate::controls::map_view;
use crate::net::{NavStep, Place, RouteOption};
use crate::testing::{self, Mock};
use crate::state::{Screen, STATE};
use crate::{explore, locate, nav, register_host_control, ElevationChart, MapView, HOME};

/// A locator with the given permission, installed process-wide (the tests holding the UI lock run one at a time).
fn scripted(permission: Permission) -> Arc<ScriptedLocator> {
    let loc = Arc::new(ScriptedLocator::default());
    *loc.permission.lock().expect("lock") = permission;
    location::install(loc.clone());
    loc
}

fn fix(lat: f64, lng: f64, accuracy: f64) -> Position {
    Position::from_raw(lat, lng, accuracy, f64::NAN, f64::NAN, f64::NAN, 1_700_000_000_000).expect("valid")
}

fn signed_in_on(mock: &Mock) {
    testing::reset();
    map_view::clear_all();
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
        detail: String::new(),
        lat: 48.8584,
        lng: 2.2945,
        category: None,
        osm_type: None,
        osm_id: None,
    }
}

fn notice() -> String {
    STATE.with(|s| s.borrow().loc_notice.clone())
}

fn watches_of(loc: &ScriptedLocator) -> usize {
    loc.active_watches()
}

// ── Permission, blue dot, recentring ──────────────────────────────────────────────────────────────────────────────

#[test]
fn the_first_tap_asks_the_permission_then_shows_the_blue_dot_and_centres() {
    let _ui = testing::ui_lock();
    let mock = testing::serve(|_| (404, "{}".into()));
    signed_in_on(&mock);
    let loc = scripted(Permission::NotDetermined);
    *loc.answer.lock().expect("lock") = Some(Ok(fix(48.8600, 2.3400, 35.0)));
    locate::locate_tap();
    testing::wait_until(|| map_view::me().is_some());
    assert_eq!(*loc.permission.lock().expect("lock"), Permission::Granted, "the prompt was answered");
    assert_eq!(map_view::me(), Some((2.3400, 48.8600, 35.0)), "the dot and its accuracy radius");
    assert_eq!(watches_of(&loc), 1, "a passive watch keeps the dot current");
    assert!(notice().is_empty());
    // A fix from the watch moves the dot.
    loc.emit(Ok(fix(48.8610, 2.3410, 20.0)));
    run_ui_tasks();
    assert_eq!(map_view::me(), Some((2.3410, 48.8610, 20.0)));
    // A second tap recentres at once on what is known, without asking anything again.
    locate::locate_tap();
    assert_eq!(STATE.with(|s| s.borrow().me.map(|p| p.latitude)), Some(48.8610));
    let asked = loc.requests.lock().expect("lock").len();
    assert!(asked >= 2, "one-shot + watch: {asked}");
    locate::forget();
    assert_eq!(watches_of(&loc), 0);
    assert_eq!(map_view::me(), None);
}

#[test]
fn a_refused_unavailable_or_late_position_says_so_in_french() {
    let _ui = testing::ui_lock();
    let mock = testing::serve(|_| (404, "{}".into()));
    signed_in_on(&mock);
    // The user refuses the prompt.
    let loc = scripted(Permission::NotDetermined);
    *loc.on_request.lock().expect("lock") = Permission::Denied;
    locate::locate_tap();
    testing::wait_until(|| !notice().is_empty());
    assert!(notice().contains("refusée") && notice().contains("réglages"), "{}", notice());
    assert!(map_view::me().is_none() && watches_of(&loc) == 0);
    // Already refused: no prompt, same message.
    STATE.with(|s| s.borrow_mut().loc_notice.clear());
    locate::locate_tap();
    assert!(notice().contains("refusée"));
    // The location service is off.
    let loc = scripted(Permission::Granted);
    *loc.answer.lock().expect("lock") = Some(Err(PlatformError::Unavailable("off")));
    locate::locate_tap();
    testing::wait_until(|| notice().contains("désactivée"));
    // No fix in time.
    *loc.answer.lock().expect("lock") = Some(Err(PlatformError::Timeout));
    locate::locate_tap();
    testing::wait_until(|| notice().contains("introuvable"));
    assert!(map_view::me().is_none());
    // No location hardware: the button is hidden and a stray tap explains.
    location::install(Arc::new(location::UnsupportedLocator("none")));
    assert!(!locate::has_locator());
    locate::locate_tap();
    assert!(notice().contains("pas disponible"));
}

#[test]
fn the_blue_dot_and_its_accuracy_circle_are_painted_on_the_map() {
    let _ui = testing::ui_lock();
    let mock = testing::serve(|_| (404, "{}".into()));
    signed_in_on(&mock);
    scripted(Permission::Granted);
    register_host_control("MapView", MapView::default());
    register_host_control("ElevationChart", ElevationChart);
    map_view::look_at(2.3400, 48.8600, 15.0);
    let render = || kubuno_mobile_render::render_view(HOME, 540, 1170, None, None).expect("render");
    let before = render();
    let at = |pm: &kubuno_mobile_render::tiny_skia::Pixmap, x: u32, y: u32| {
        let p = pm.pixel(x, y).expect("pixel");
        [p.red(), p.green(), p.blue()]
    };
    assert_ne!(at(&before, 270, 585), [0x42, 0x85, 0xf4]);
    locate::set_me(fix(48.8600, 2.3400, 100.0));
    let after = render();
    assert_eq!(at(&after, 270, 585), [0x42, 0x85, 0xf4], "the blue dot sits at the centre of the map");
    // 100 m is wide at this zoom: inside the circle the map is tinted, outside it is not.
    assert_ne!(at(&after, 270 + 40, 585), at(&before, 270 + 40, 585), "the accuracy circle tints the map around the dot");
    assert_eq!(at(&after, 5, 585), at(&before, 5, 585), "far from the circle the map is unchanged");
    map_view::clear_all();
}

// ── Directions ────────────────────────────────────────────────────────────────────────────────────────────────────

fn route_mock() -> Mock {
    testing::serve(|req| match req.path() {
        "/api/v1/maps/routes" => (200, r#"{ "mode": "driving", "routes": [] }"#.into()),
        _ => (404, "{}".into()),
    })
}

fn posts(mock: &Mock) -> Vec<testing::Seen> {
    mock.seen().into_iter().filter(|r| r.method == "POST").collect()
}

#[test]
fn directions_start_from_my_position_and_swapping_ends_there() {
    let _ui = testing::ui_lock();
    let mock = route_mock();
    signed_in_on(&mock);
    let loc = scripted(Permission::Granted);
    *loc.answer.lock().expect("lock") = Some(Ok(fix(48.80, 2.30, 20.0)));
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.center = (2.50, 48.90);
        s.selected = Some(eiffel());
        s.screen = Screen::Place;
    });
    crate::screens::directions::start_directions();
    testing::wait_until(|| !posts(&mock).is_empty());
    let first = &posts(&mock)[0];
    assert_eq!(first.json()["waypoints"][0]["lat"], 48.80, "the trip starts at the user");
    assert_eq!(first.json()["waypoints"][0]["lng"], 2.30);
    assert_eq!(first.json()["waypoints"][1]["lat"], 48.8584);
    let labels = || STATE.with(|s| crate::publish::endpoint_labels(&s.borrow()));
    assert_eq!(labels(), ("Ma position".to_string(), "Tour Eiffel".to_string()));
    crate::screens::directions::swap_endpoints();
    testing::wait_until(|| posts(&mock).len() >= 2);
    assert_eq!(posts(&mock)[1].json()["waypoints"][1]["lat"], 48.80, "swapped: the trip ends at the user");
    assert_eq!(labels(), ("Tour Eiffel".to_string(), "Ma position".to_string()));
    locate::forget();
}

#[test]
fn directions_fall_back_to_the_map_centre_without_a_position() {
    let _ui = testing::ui_lock();
    let mock = route_mock();
    signed_in_on(&mock);
    scripted(Permission::Denied);
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.center = (2.50, 48.90);
        s.selected = Some(eiffel());
        s.screen = Screen::Place;
    });
    crate::screens::directions::start_directions();
    testing::wait_until(|| !posts(&mock).is_empty());
    assert_eq!(posts(&mock)[0].json()["waypoints"][0]["lat"], 48.90);
    assert_eq!(STATE.with(|s| crate::publish::endpoint_labels(&s.borrow())).0, "Centre de la carte");
    // A location that fails in time does the same, and says why.
    let mock = route_mock();
    signed_in_on(&mock);
    let loc = scripted(Permission::Granted);
    *loc.answer.lock().expect("lock") = Some(Err(PlatformError::Timeout));
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.center = (2.50, 48.90);
        s.selected = Some(eiffel());
        s.screen = Screen::Place;
    });
    crate::screens::directions::start_directions();
    testing::wait_until(|| !posts(&mock).is_empty());
    assert_eq!(posts(&mock)[0].json()["waypoints"][0]["lat"], 48.90);
    assert!(notice().contains("introuvable"), "{}", notice());
}

// ── Navigation ────────────────────────────────────────────────────────────────────────────────────────────────────

/// Metres east of the route's start, on the latitude of Paris.
fn east(m: f64) -> f64 {
    2.3000 + m / (111_195.0 * 48.8566_f64.to_radians().cos())
}

/// A straight 1.5 km route east, in three steps, drawn from points 100 m apart.
fn east_route() -> RouteOption {
    RouteOption {
        duration_secs: 900.0,
        distance_m: 1500.0,
        geometry: (0..=15).map(|i| (east(f64::from(i) * 100.0), 48.8566)).collect(),
        steps: vec![
            NavStep { instruction: "Départ sur Rue A".into(), icon: "ArrowUp", distance_m: 500.0, lng: east(0.0), lat: 48.8566 },
            NavStep { instruction: "Tournez à droite sur Rue B".into(), icon: "CornerUpRight", distance_m: 1000.0, lng: east(500.0), lat: 48.8566 },
            NavStep { instruction: "Arrivée".into(), icon: "Flag", distance_m: 0.0, lng: east(1500.0), lat: 48.8566 },
        ],
    }
}

fn on_route(m: f64, north_m: f64) -> Position {
    fix(48.8566 + north_m / 111_195.0, east(m), 5.0)
}

fn ready_to_navigate(mock: &Mock) {
    signed_in_on(mock);
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.dir_dest = Some(eiffel());
        s.routes = vec![east_route()];
        s.screen = Screen::Directions;
    });
}

fn nav_texts() -> (String, String, String) {
    STATE.with(|s| {
        let s = s.borrow();
        (s.nav_distance.clone(), s.nav_instruction.clone(), s.nav_remaining.clone())
    })
}

#[test]
fn navigation_follows_the_position_step_by_step_and_detects_the_arrival() {
    let _ui = testing::ui_lock();
    let mock = testing::serve(|_| (404, "{}".into()));
    ready_to_navigate(&mock);
    let loc = scripted(Permission::Granted);
    nav::start();
    assert_eq!(crate::state::screen(), Screen::Navigation);
    assert_eq!(watches_of(&loc), 1, "one guidance watch");
    assert_eq!(loc.requests.lock().expect("lock").last().map(|o| o.accuracy), Some(Accuracy::High));
    assert_eq!(nav_texts().1, "Recherche de votre position…");

    loc.emit(Ok(on_route(2.0, 1.0)));
    run_ui_tasks();
    assert_eq!(nav_texts(), ("498 m".into(), "Tournez à droite sur Rue B".into(), "1.5 km restants".into()));
    assert!(map_view::me().is_some(), "the blue dot follows");

    loc.emit(Ok(on_route(450.0, 0.0)));
    run_ui_tasks();
    assert_eq!(nav_texts().0, "50 m", "closing in on the turn");

    loc.emit(Ok(on_route(600.0, 0.0)));
    run_ui_tasks();
    assert_eq!(nav_texts(), ("900 m".into(), "Arrivée".into(), "900 m restants".into()), "past the turn, the arrival is next");

    loc.emit(Ok(on_route(1490.0, 0.0)));
    run_ui_tasks();
    assert_eq!(nav_texts().0, "Arrivée");
    assert_eq!(nav_texts().1, "Vous êtes arrivé à destination");
    assert_eq!(watches_of(&loc), 0, "arrived: the watch is stopped");
    crate::screens::navigation::stop_nav();
}

#[test]
fn leaving_the_navigation_stops_the_guidance_watch() {
    let _ui = testing::ui_lock();
    let mock = testing::serve(|_| (404, "{}".into()));
    ready_to_navigate(&mock);
    let loc = scripted(Permission::Granted);
    nav::start();
    assert_eq!(watches_of(&loc), 1);
    crate::screens::navigation::stop_nav();
    assert!(STATE.with(|s| s.borrow().nav_watch.is_none()));
    assert_eq!(watches_of(&loc), 0, "no watch left (no position was shared, so no passive one either)");
    // Same with the home button.
    nav::start();
    assert_eq!(watches_of(&loc), 1);
    crate::screens::home::go_home();
    assert_eq!(watches_of(&loc), 0);
    // A fix that arrives after leaving changes nothing.
    loc.emit(Ok(on_route(10.0, 0.0)));
    run_ui_tasks();
    assert_eq!(crate::state::screen(), Screen::Home);
    // With a shared position, the passive watch comes back when the navigation ends.
    ready_to_navigate(&mock);
    locate::set_me(on_route(0.0, 0.0));
    locate::start_browsing();
    assert_eq!(watches_of(&loc), 1, "the passive watch runs");
    nav::start();
    assert_eq!(watches_of(&loc), 1, "the passive watch is replaced by the guidance watch");
    crate::screens::navigation::stop_nav();
    assert_eq!(watches_of(&loc), 1, "the passive watch is back");
    assert!(STATE.with(|s| s.borrow().loc_watch.is_some() && s.borrow().nav_watch.is_none()));
    locate::forget();
    assert_eq!(watches_of(&loc), 0);
}

#[test]
fn leaving_the_route_computes_a_new_one_from_the_position() {
    let _ui = testing::ui_lock();
    let mock = testing::serve(|req| match req.path() {
        "/api/v1/maps/routes" => (
            200,
            r#"{ "mode": "driving", "routes": [
                { "duration": 300.0, "distance": 900.0,
                  "geometry": { "type": "LineString", "coordinates": [[2.3040,48.8600],[2.3100,48.8600],[2.3150,48.8566]] },
                  "legs": [ { "steps": [
                      { "maneuver": { "type": "depart", "location": [2.3040,48.8600] }, "name": "Rue C", "distance": 500.0 },
                      { "maneuver": { "type": "arrive", "location": [2.3150,48.8566] }, "name": "", "distance": 0.0 } ] } ] } ] }"#
                .into(),
        ),
        _ => (404, "{}".into()),
    });
    ready_to_navigate(&mock);
    let loc = scripted(Permission::Granted);
    nav::start();
    loc.emit(Ok(on_route(200.0, 0.0)));
    run_ui_tasks();
    // Two fixes 400 m off the road: the first is only noted, the second triggers the recomputation.
    loc.emit(Ok(on_route(250.0, 400.0)));
    run_ui_tasks();
    assert!(posts(&mock).is_empty(), "one stray fix is not enough");
    let stray = on_route(255.0, 400.0);
    loc.emit(Ok(stray));
    run_ui_tasks();
    assert_eq!(nav_texts().1, "Recalcul de l'itinéraire…");
    testing::wait_until(|| !posts(&mock).is_empty());
    let body = posts(&mock)[0].json();
    assert_eq!(body["waypoints"][0]["lat"], stray.latitude, "from where the user is");
    assert_eq!(body["waypoints"][1]["lng"], east(1500.0), "to the same destination");
    assert_eq!(body["mode"], "driving");
    testing::wait_until(|| notice() == "Itinéraire recalculé.");
    assert_eq!(STATE.with(|s| s.borrow().routes[0].geometry.len()), 3, "the new route replaced the old one");
    // The guidance follows the new route: a fix on it shows its next manoeuvre.
    loc.emit(Ok(fix(48.8600, 2.3041, 5.0)));
    run_ui_tasks();
    assert_eq!(nav_texts().1, "Arrivée");
    crate::screens::navigation::stop_nav();
    assert_eq!(posts(&mock).len(), 1);
}

#[test]
fn without_a_position_source_the_navigation_is_simulated_and_says_so() {
    let _ui = testing::ui_lock();
    let mock = testing::serve(|_| (404, "{}".into()));
    ready_to_navigate(&mock);
    // One step only: the simulation has nothing to schedule after its first frame.
    STATE.with(|s| s.borrow_mut().routes[0].steps.truncate(1));
    let loc = scripted(Permission::Denied);
    nav::start();
    assert_eq!(watches_of(&loc), 0);
    assert_eq!(nav_texts().1, "Départ sur Rue A", "the simulated first step");
    assert!(notice().contains("refusée") && notice().contains("Navigation simulée"), "{}", notice());
    crate::screens::navigation::stop_nav();

    // No location service at all.
    ready_to_navigate(&mock);
    STATE.with(|s| s.borrow_mut().routes[0].steps.truncate(1));
    location::install(Arc::new(location::UnsupportedLocator("none")));
    nav::start();
    assert!(notice().contains("pas disponible") && notice().contains("Navigation simulée"));
    crate::screens::navigation::stop_nav();
}

#[test]
fn the_navigation_asks_the_permission_when_it_was_never_asked() {
    let _ui = testing::ui_lock();
    let mock = testing::serve(|_| (404, "{}".into()));
    ready_to_navigate(&mock);
    let loc = scripted(Permission::NotDetermined);
    nav::start();
    testing::wait_until(|| watches_of(&loc) == 1);
    loc.emit(Ok(on_route(2.0, 0.0)));
    run_ui_tasks();
    assert_eq!(nav_texts().1, "Tournez à droite sur Rue B");
    crate::screens::navigation::stop_nav();
    // The user says no: simulated.
    ready_to_navigate(&mock);
    STATE.with(|s| s.borrow_mut().routes[0].steps.truncate(1));
    let loc = scripted(Permission::NotDetermined);
    *loc.on_request.lock().expect("lock") = Permission::Denied;
    nav::start();
    testing::wait_until(|| notice().contains("Navigation simulée"));
    crate::screens::navigation::stop_nav();
}

#[test]
fn a_watch_that_dies_before_any_fix_falls_back_and_a_late_error_only_warns() {
    let _ui = testing::ui_lock();
    let mock = testing::serve(|_| (404, "{}".into()));
    ready_to_navigate(&mock);
    STATE.with(|s| s.borrow_mut().routes[0].steps.truncate(1));
    let loc = scripted(Permission::Granted);
    nav::start();
    loc.emit(Err(PlatformError::PermissionDenied("location")));
    run_ui_tasks();
    assert!(notice().contains("Navigation simulée"), "{}", notice());
    crate::screens::navigation::stop_nav();

    ready_to_navigate(&mock);
    let loc = scripted(Permission::Granted);
    nav::start();
    loc.emit(Ok(on_route(2.0, 0.0)));
    loc.emit(Err(PlatformError::Unavailable("off")));
    run_ui_tasks();
    assert!(notice().contains("désactivée"), "{}", notice());
    assert_eq!(watches_of(&loc), 1, "the guidance goes on: the user may switch the service back on");
    loc.emit(Ok(on_route(30.0, 0.0)));
    run_ui_tasks();
    assert!(notice().is_empty(), "the next good fix clears the line");
    crate::screens::navigation::stop_nav();
}

// ── Explore around me ─────────────────────────────────────────────────────────────────────────────────────────────

#[test]
fn an_explore_chip_searches_around_the_user_when_the_position_is_known() {
    let _ui = testing::ui_lock();
    let mock = testing::serve(|req| match req.path() {
        "/api/v1/maps/overpass/nearby" => (200, r#"{ "count": 0, "results": [] }"#.into()),
        _ => (404, "{}".into()),
    });
    signed_in_on(&mock);
    let loc = scripted(Permission::Granted);
    *loc.answer.lock().expect("lock") = Some(Ok(fix(48.9000, 2.4000, 30.0)));
    explore::explore("cafe", "Cafés");
    testing::wait_until(|| mock.seen().iter().any(|r| r.path() == "/api/v1/maps/overpass/nearby"));
    let q = mock.seen().into_iter().find(|r| r.path() == "/api/v1/maps/overpass/nearby").expect("asked").query().to_string();
    assert!(q.contains("lat=48.9") && q.contains("lng=2.4"), "around the user: {q}");
    testing::wait_until(|| STATE.with(|s| s.borrow().search_status.contains("autour de vous")));
    assert_eq!(STATE.with(|s| s.borrow().explore_center), Some((2.4, 48.9)));
    locate::forget();
    // Without a position the map's centre is used, as before.
    let mock = testing::serve(|_| (200, r#"{ "count": 0, "results": [] }"#.into()));
    signed_in_on(&mock);
    scripted(Permission::Denied);
    explore::explore("cafe", "Cafés");
    testing::wait_until(|| STATE.with(|s| s.borrow().search_status.contains("Aucun lieu")));
    assert!(STATE.with(|s| s.borrow().search_status.contains("à proximité")));
}
