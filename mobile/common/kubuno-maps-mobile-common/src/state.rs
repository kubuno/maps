//! The app state: the screen the app is on, everything the screens show, and the few helpers every screen shares.
//! The state lives on the UI thread; the screens (`screens/`) change it and call [`crate::publish::publish`] to show it.

use std::cell::RefCell;

use kubuno_mobile_account::{ApiClient, ApiError, ErrorClass, Session};
use kubuno_mobile_platform::location::{Position, WatchHandle};

use crate::net::{HistoryEntry, Place, RouteOption, Trace};
use crate::tracks::{self, Tab};
use crate::nav;

/// A travel mode, matching OSRM's profile names the Maps server accepts.
pub(crate) const MODE_DRIVING: &str = "driving";
pub(crate) const MODE_CYCLING: &str = "cycling";
pub(crate) const MODE_FOOT: &str = "foot";

/// Paris, the fallback centre (there is no GPS here): the default origin for directions and the first map centre.
/// `(lng, lat)`, the order the map and the shared engine project with.
pub(crate) const DEFAULT_CENTER: (f64, f64) = (2.3522, 48.8566);

/// Which full-screen view is shown; the whole-screen navigation is the app's state machine (data bindings fill each
/// screen's dynamic text and lists).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Screen {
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
pub(crate) struct State {
    pub(crate) screen: Screen,
    pub(crate) session: Option<Session>,
    pub(crate) account_label: String,
    pub(crate) account_server: String,
    /// The fallback origin for directions, `(lng, lat)`: the map centre (Paris at first), used while the user's position
    /// is not known.
    pub(crate) center: (f64, f64),

    // Search.
    pub(crate) search_status: String,
    pub(crate) results: Vec<Place>,
    pub(crate) search_gen: u64,
    /// The map centre an explore chip searched around: the result rows then show their distance from it.
    pub(crate) explore_center: Option<(f64, f64)>,
    /// Recent searches of the account (shown while the field is empty).
    pub(crate) history: Vec<HistoryEntry>,

    // The selected place (a saved one carries its server id) and what the card last said about sharing it.
    pub(crate) selected: Option<Place>,
    pub(crate) place_saved: bool,
    pub(crate) place_notice: String,
    /// Bumped by each long press on the map, so a late reverse lookup does not overwrite a newer pin.
    pub(crate) reverse_gen: u64,

    // Directions.
    pub(crate) dir_dest: Option<Place>,
    /// Whether the trip runs from the place to the map centre instead (the swap button).
    pub(crate) dir_reversed: bool,
    pub(crate) dir_mode: &'static str,
    pub(crate) routes: Vec<RouteOption>,
    pub(crate) route_sel: usize,
    pub(crate) dir_status: String,
    pub(crate) dir_gen: u64,

    // The user's position: the last fix (the blue dot, the start of directions), the line saying what went wrong with
    // the location, the passive watch behind the dot and the guidance watch of the navigation.
    pub(crate) me: Option<Position>,
    pub(crate) loc_notice: String,
    pub(crate) loc_watch: Option<WatchHandle>,
    pub(crate) nav_watch: Option<WatchHandle>,

    // Navigation (real guidance from the position; simulated when there is no position source).
    pub(crate) nav_live: nav::Live,
    pub(crate) nav_active: bool,
    pub(crate) nav_gen: u64,
    pub(crate) nav_distance: String,
    pub(crate) nav_instruction: String,
    /// Icon of the upcoming manoeuvre in the navigation banner (the view shows the one icon matching it: the renderer
    /// does not bind an `Icon`'s `Name`).
    pub(crate) nav_icon: &'static str,
    pub(crate) nav_eta: String,
    pub(crate) nav_remaining: String,

    // Library (saved places).
    pub(crate) saved: Vec<Place>,
    pub(crate) library_status: String,
    pub(crate) library_tab: Tab,
    pub(crate) traces: Vec<Trace>,
    pub(crate) traces_status: String,
    /// The track opened on the map, and a counter so a late answer for another track is dropped.
    pub(crate) track: Option<tracks::Opened>,
    pub(crate) track_gen: u64,
}

impl State {
    pub(crate) const fn new() -> Self {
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
    pub(crate) static STATE: RefCell<State> = const { RefCell::new(State::new()) };
}

pub(crate) fn screen() -> Screen {
    STATE.with(|s| s.borrow().screen)
}

pub(crate) fn set_screen(screen: Screen) {
    STATE.with(|s| s.borrow_mut().screen = screen);
}

/// The authenticated API client of the current session, if signed in (cheap to clone, `Send`, moved into a worker).
pub(crate) fn api() -> Option<ApiClient> {
    STATE.with(|s| s.borrow().session.as_ref().map(|x| x.api.clone()))
}

/// Whether a transport error means the session is over (the refresh token was rejected): the user must sign in again.
/// Any other failure (offline, a server hiccup) leaves the session intact.
pub(crate) fn session_expired(e: &ApiError) -> bool {
    e.class() == ErrorClass::SessionExpired
}

/// `"1"` when `on`, else empty: what a `Visible="{Bind …}"` flag reads.
pub(crate) fn flag(on: bool) -> &'static str {
    if on {
        "1"
    } else {
        ""
    }
}

/// Where a trip starts (or ends, once swapped): the user's position when it is known, else the map centre.
pub(crate) fn here_or_centre(s: &State) -> (f64, f64) {
    s.me.map_or(s.center, |p| (p.longitude, p.latitude))
}
