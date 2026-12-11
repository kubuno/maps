//! Sample scenes for the screenshot example: the app in a given screen, with made-up data, no server needed. Compiled
//! only with the `preview` feature (never in the app).

use std::time::Duration;

use crate::controls::{elevation, map_view};
use crate::tiles::{FetchFuture, TileKey, TileProvider, TileStore};
use crate::net::{NavStep, Place, RouteOption, Trace, Track, TrackPoint};
use crate::tracks::{self, Opened, Tab};
use std::sync::Arc;
use std::time::SystemTime;

use kubuno_mobile_platform::location::{self, Permission, Position, ScriptedLocator};

use crate::publish::publish;
use crate::state::{Screen, State, STATE};
use crate::{locate, nav};

/// A tile of central Paris at zoom 11, saved once from the OpenFreeMap planet tiles (shared with the engine's tests).
const PARIS_Z11: &[u8] = include_bytes!("../../../../common/core/tests/fixtures/paris-11-1037-704.pbf");

/// The preview's tile source: serves the one fixture tile and nothing else - the screenshots never call a tile server.
/// The map draws the area around it from that tile (the cells over-zoom it), and the other tiles stay missing.
struct Fixture;

impl TileProvider for Fixture {
    fn fetch(&self, key: TileKey) -> FetchFuture {
        Box::pin(async move { (key == TileKey { z: 11, x: 1037, y: 704 }).then(|| PARIS_Z11.to_vec()) })
    }
}

thread_local! {
    static STORE: TileStore = TileStore::new(Fixture, None, "fr");
}

/// A `MapView` over the fixture tiles; the scenes share one store, so the bitmaps are drawn once.
pub(crate) fn map() -> crate::MapView {
    crate::MapView::with_store(STORE.with(Clone::clone))
}

/// Render until the map has everything it can show: tiles arrive on background threads, so a screenshot is taken
/// once the store has been quiet for a moment. `render` draws the screen (and so asks the store for its tiles).
pub fn settle(mut render: impl FnMut()) {
    render();
    let version = || STORE.with(TileStore::version);
    let (mut last, mut quiet) = (version(), 0);
    for _ in 0..800 {
        std::thread::sleep(Duration::from_millis(25));
        render();
        let now = version();
        if now == last {
            quiet += 1;
            if quiet >= 8 {
                break;
            }
        } else {
            (last, quiet) = (now, 0);
        }
    }
}

fn place(name: &str, detail: &str, lat: f64, lng: f64, category: &str) -> Place {
    Place {
        id: None,
        name: name.into(),
        detail: detail.into(),
        lat,
        lng,
        category: Some(category.into()),
        osm_type: None,
        osm_id: None,
    }
}

/// The scenes [`scene`] knows, in the order the example renders them.
pub const SCENES: &[&str] = &[
    "home", "search", "explore", "place", "directions", "navigation", "library", "tracks", "track", "layers", "locate", "locate_denied",
    "directions_here", "navigation_live",
];

/// A made-up hike near the centre of the embedded map, with an elevation profile.
fn sample_track() -> Track {
    let points: Vec<TrackPoint> = (0..60)
        .map(|i| {
            let t = f64::from(i) / 59.0;
            TrackPoint {
                lng: 2.3510 + 0.0095 * t + 0.0030 * (t * 9.0).sin(),
                lat: 48.8570 + 0.0050 * t + 0.0020 * (t * 7.0).cos(),
                ele: Some(120.0 + 90.0 * (t * 6.0).sin().abs() + 60.0 * t),
                dist: t * 12_400.0,
            }
        })
        .collect();
    Track {
        points,
        distance_m: 12_400.0,
        elevation_gain_m: 620.0,
        elevation_loss_m: 580.0,
        min_ele: Some(120.0),
        max_ele: Some(270.0),
        duration_secs: Some(11_400),
    }
}

fn sample_traces() -> Vec<Trace> {
    vec![
        Trace { id: "t1".into(), name: "Boucle du Mont Aigu".into(), distance_m: 12_400.0, elevation_gain_m: 620.0, duration_secs: Some(11_400) },
        Trace { id: "t2".into(), name: "Canal Saint-Martin".into(), distance_m: 5_200.0, elevation_gain_m: 12.0, duration_secs: Some(3_600) },
        Trace { id: "t3".into(), name: "Sortie vélo dominicale".into(), distance_m: 48_000.0, elevation_gain_m: 410.0, duration_secs: Some(7_800) },
    ]
}

fn sample_route() -> RouteOption {
    RouteOption {
        duration_secs: 845.0,
        distance_m: 6_230.0,
        geometry: Vec::new(),
        steps: vec![
            NavStep { instruction: "Départ sur Avenue des Arts".into(), icon: "ArrowUp", distance_m: 300.0, lng: 2.352, lat: 48.857 },
            NavStep { instruction: "Tournez à droite sur Quai de la Rapée".into(), icon: "CornerUpRight", distance_m: 1_100.0, lng: 2.356, lat: 48.859 },
            NavStep { instruction: "Au rond-point sur Place de la Bastille".into(), icon: "RefreshCw", distance_m: 2_400.0, lng: 2.360, lat: 48.861 },
            NavStep { instruction: "Arrivée".into(), icon: "Flag", distance_m: 0.0, lng: 2.364, lat: 48.862 },
        ],
    }
}

/// Put the app in `name` (one of [`SCENES`]) with sample data, ready to render.
pub fn scene(name: &str) {
    crate::register_host_control_for_preview();
    // The device can locate itself (the « Ma position » button shows); the scenes below script what they need.
    scripted(Permission::Granted);
    map_view::set_me(None);
    map_view::clear();
    // The map looks at central Paris, where the fixture tile is.
    map_view::look_at(2.3522, 48.8566, 13.0);
    elevation::clear();
    STATE.with(|s| *s.borrow_mut() = State::new());
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.account_label = "Camille Martin".into();
        s.account_server = "kubuno.example.org".into();
        s.screen = Screen::Home;
    });
    match name {
        "home" => STATE.with(|s| {
            let mut s = s.borrow_mut();
            s.saved = vec![
                Place { id: Some("1".into()), ..place("Maison", "", 48.8620, 2.3600, "home") },
                Place { id: Some("2".into()), ..place("Bureau", "", 48.8540, 2.3450, "office") },
                Place { id: Some("3".into()), ..place("Café", "", 48.8570, 2.3680, "cafe") },
            ];
        }),
        "search" => STATE.with(|s| {
            let mut s = s.borrow_mut();
            s.screen = Screen::Search;
            s.search_status = "Saisissez un lieu ou une adresse, puis validez".into();
            s.history = vec![
                crate::net::HistoryEntry { query: "tour eiffel".into(), place: Some(place("Tour Eiffel", "", 48.8584, 2.2945, "tourism")) },
                crate::net::HistoryEntry { query: "boulangerie rue des lilas".into(), place: None },
            ];
        }),
        "explore" => STATE.with(|s| {
            let mut s = s.borrow_mut();
            s.screen = Screen::Search;
            s.search_status = "Cafés à proximité".into();
            s.explore_center = Some((2.3610, 48.8590));
            s.results = vec![
                place("Café de la Place", "", 48.8596, 2.3615, "cafe"),
                place("Le Petit Zinc", "", 48.8571, 2.3628, "cafe"),
                place("Brûlerie du Marais", "", 48.8612, 2.3571, "cafe"),
                place("Café", "", 48.8560, 2.3680, "cafe"),
            ];
        }),
        "place" => {
            let p = place(
                "Place de la Bastille",
                "Place de la Bastille, 75004 Paris, Île-de-France, France",
                48.8531,
                2.3691,
                "tourism",
            );
            STATE.with(|s| s.borrow_mut().screen = Screen::Home);
            crate::screens::place::select_place(p, false);
            map_view::look_at(2.3691, 48.8531, 13.5);
            STATE.with(|s| s.borrow_mut().place_notice = "Coordonnées copiées".into());
        }
        "directions" | "navigation" | "directions_here" => {
            let route = sample_route();
            let line = vec![(2.352, 48.857), (2.356, 48.859), (2.360, 48.861), (2.364, 48.862)];
            map_view::fit(&line);
            map_view::set_route(line);
            STATE.with(|s| {
                let mut s = s.borrow_mut();
                s.dir_dest = Some(place("Place de la Bastille", "", 48.862, 2.364, "tourism"));
                s.routes = vec![route.clone(), RouteOption { duration_secs: 1_020.0, distance_m: 5_800.0, ..route.clone() }];
                s.route_sel = 0;
                s.screen = if name == "navigation" { Screen::Navigation } else { Screen::Directions };
                if name == "navigation" {
                    s.nav_active = true;
                    s.nav_distance = "300 m".into();
                    s.nav_instruction = "Tournez à gauche sur Rue de Lyon".into();
                    s.nav_icon = "CornerUpLeft";
                    s.nav_eta = "12 min".into();
                    s.nav_remaining = "5.1 km restants".into();
                }
            });
        }
        "library" | "tracks" => STATE.with(|s| {
            let mut s = s.borrow_mut();
            s.screen = Screen::Library;
            s.library_tab = if name == "tracks" { Tab::Tracks } else { Tab::Places };
            s.saved = vec![
                Place { id: Some("1".into()), ..place("Maison", "8 rue des Lilas, 75011 Paris", 48.86, 2.37, "home") },
                Place { id: Some("2".into()), ..place("Bureau", "12 avenue de la République, 75011 Paris", 48.865, 2.38, "office") },
                Place { id: Some("3".into()), ..place("Tour Eiffel", "Champ de Mars, 75007 Paris", 48.8584, 2.2945, "tourism") },
            ];
            s.traces = sample_traces();
        }),
        "track" => {
            tracks::show(Opened { trace: sample_traces().remove(0), track: sample_track() });
            map_view::look_at(2.3558, 48.8595, 14.0);
        }
        "layers" => STATE.with(|s| s.borrow_mut().screen = Screen::Layers),
        _ => {}
    }
    located_scene(name);
    publish();
}

/// A made-up fix at `(lng, lat)` for the scenes.
fn fix(lng: f64, lat: f64, accuracy_m: f64) -> Position {
    Position {
        latitude: lat,
        longitude: lng,
        accuracy_m,
        altitude_m: None,
        heading_deg: None,
        speed_mps: None,
        timestamp: SystemTime::now(),
    }
}

/// A scripted locator, so the « Ma position » button shows and the app finds a position without a device.
fn scripted(permission: Permission) -> Arc<ScriptedLocator> {
    let loc = Arc::new(ScriptedLocator::default());
    if let Ok(mut p) = loc.permission.lock() {
        *p = permission;
    }
    location::install(loc.clone());
    loc
}

/// The road the live navigation scene drives, `(lng, lat)`: about 1.1 km across the centre of the embedded map.
fn road() -> Vec<(f64, f64)> {
    (0..=22)
        .map(|i| {
            let t = f64::from(i) / 22.0;
            (2.3500 + 0.0140 * t, 48.8560 + 0.0060 * t + 0.0008 * (t * 6.0).sin())
        })
        .collect()
}

/// The scenes that need the position (the locator, the blue dot, the guidance). Called by [`scene`] for them.
fn located_scene(name: &str) {
    match name {
        "locate" | "directions_here" => {
            scripted(Permission::Granted);
            let me = fix(2.3560, 48.8590, 180.0);
            locate::set_me(me);
            if name == "locate" {
                map_view::look_at(me.longitude, me.latitude, 14.5);
            }
        }
        "locate_denied" => {
            scripted(Permission::Denied);
            locate::set_notice(locate::error_text(&kubuno_mobile_platform::PlatformError::PermissionDenied("location")));
        }
        "navigation_live" => {
            let loc = scripted(Permission::Granted);
            let line = road();
            let route = RouteOption {
                duration_secs: 780.0,
                distance_m: 1_100.0,
                geometry: line.clone(),
                steps: vec![
                    NavStep { instruction: "Départ sur Avenue des Arts".into(), icon: "ArrowUp", distance_m: 250.0, lng: line[0].0, lat: line[0].1 },
                    NavStep { instruction: "Tournez à droite sur Quai de la Rapée".into(), icon: "CornerUpRight", distance_m: 500.0, lng: line[5].0, lat: line[5].1 },
                    NavStep { instruction: "Tournez à gauche sur Rue de Lyon".into(), icon: "CornerUpLeft", distance_m: 350.0, lng: line[16].0, lat: line[16].1 },
                    NavStep { instruction: "Arrivée".into(), icon: "Flag", distance_m: 0.0, lng: line[22].0, lat: line[22].1 },
                ],
            };
            map_view::set_route(line.clone());
            STATE.with(|s| {
                let mut s = s.borrow_mut();
                s.dir_dest = Some(place("Place de la Bastille", "", line[22].1, line[22].0, "tourism"));
                s.routes = vec![route];
                s.route_sel = 0;
                s.screen = Screen::Directions;
            });
            nav::start();
            // The user, 40 % of the way along and a little to the side of the line: what the guidance would show.
            let at = line[9];
            loc.emit(Ok(fix(at.0 + 0.00004, at.1 + 0.00003, 8.0)));
            kubuno_mobile_render::run_ui_tasks();
        }
        _ => {}
    }
}
