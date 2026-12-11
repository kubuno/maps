//! Kubuno Maps for mobile - the complete app, portable (no OS, no window system).
//!
//! The app is a set of `.kbview` screens (`views/`, edited in Visual Studio like every Kubuno view) rendered by the
//! shared Kubuno mobile renderer (`kubuno-mobile-render`, core repository), plus the one control the renderer does
//! not draw itself: the interactive themed map, [`MapView`] (`controls/`), registered as a host control. The account
//! comes from the core: the shared sign-in screens (`kubuno-mobile-signin`) and the session (`kubuno-mobile-account`).
//! The Android and iOS entry points (`../android`, `../ios`) hand [`APP`] to the shared shell of their OS.
//!
//! The crate is the view-model, split like the views: [`state`] holds the app state on the UI thread, `screens/` has one
//! module per screen with its handlers (the real Maps server calls run off the UI thread, see `net`), [`publish`] sends
//! the state to the data-bound views and [`events`] routes each event to its screen. The flow mirrors the retired Kotlin `MapsViewModel`:
//! search (`/geocode/search`), a selected place, directions (`/routes`, OSRM), a simulated turn-by-turn navigation,
//! and the account's saved places (`/places`). The map is live: vector tiles drawn with the shared style (`tiles`, `raster`).
// Clippy on the Android target wrongly reports the (already `const`) thread-local initializers as non-const.
#![allow(clippy::missing_const_for_thread_local)]

mod cache;
mod controls;
mod events;
mod explore;
#[cfg(test)]
mod geo_tests;
mod guidance;
mod locate;
mod nav;
mod net;
mod publish;
pub mod raster;
#[cfg(feature = "preview")]
pub mod preview;
mod screens;
mod share;
mod state;
#[cfg(test)]
#[allow(dead_code)]
mod testing;
pub mod tiles;
mod tracks;

pub use controls::elevation::ElevationChart;
pub use controls::map_view::MapView;

use kubuno_mobile_account::{platform_store, Session};
use kubuno_mobile_render::{register_host_control, App};

use events::{on_event, view_index};
use screens::account::{begin_sign_in, signed_in};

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
pub(crate) const SIGNIN_FIRST: usize = 8;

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


/// Register the host controls only (the preview scenes need them without opening a session).
#[cfg(feature = "preview")]
pub(crate) fn register_host_control_for_preview() {
    register_host_control("MapView", preview::map());
    register_host_control("ElevationChart", ElevationChart);
}

/// Register the app's host controls, then reopen the last session (or start the sign-in). The shell calls it once, on
/// its UI thread, after installing the OS secret store and before the first frame (through [`APP`]); a tool rendering
/// the views off-device calls it first too.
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

    #[test]
    fn every_screen_renders() {
        setup();
        for src in VIEWS {
            assert!(render_view(src, 1080, 2340, None, None).is_some());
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
}
