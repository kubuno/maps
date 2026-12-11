//! Routing the view on screen to its screen module: which `.kbview` is shown, and where each handler goes.

use kubuno_mobile_render::TapEvent;

use crate::screens::{account, directions, home, library, navigation, place, search};
use crate::state::{screen, set_screen, Screen, MODE_CYCLING, MODE_DRIVING, MODE_FOOT};
use crate::tracks::{self, Tab};
use crate::{explore, locate, nav, share, SIGNIN_FIRST};

/// The index into [`VIEWS`] the current screen maps to (the shell renders this).
pub(crate) fn view_index() -> usize {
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
pub(crate) fn on_event(ev: &TapEvent) {
    if screen() == Screen::SignIn {
        kubuno_mobile_signin::handle(ev);
        return;
    }
    if let Some((id, label)) = explore::category_of_handler(&ev.handler) {
        return explore::explore(id, label);
    }
    match ev.handler.as_str() {
        "open_search" => search::open_search(),
        "run_search" => search::start_search(ev.text.as_deref().unwrap_or_default()),
        "pick_result" => search::pick_result(ev.item),
        "pick_history" => search::pick_history(ev.item),
        "clear_history" => search::clear_history(),
        "open_library" => library::open_library(),
        "open_layers" => set_screen(Screen::Layers),
        // « Plan » is the one basemap on offer (the live vector map): choosing it just closes the panel.
        "pick_plan" => home::go_home(),
        "close" => home::go_home(),
        "hold_map" => home::hold_map(ev.x, ev.y),
        "start_directions" => directions::start_directions(),
        "swap" => directions::swap_endpoints(),
        "mode_driving" => directions::set_mode(MODE_DRIVING),
        "mode_cycling" => directions::set_mode(MODE_CYCLING),
        "mode_foot" => directions::set_mode(MODE_FOOT),
        "select_route" => directions::select_route(ev.item),
        "locate" => locate::locate_tap(),
        "start_nav" => nav::start(),
        "stop_nav" => navigation::stop_nav(),
        "save_place" => place::do_save_place(),
        "share_place" => share::share_place(),
        "copy_place" => share::copy_coordinates(),
        "pick_saved" => library::pick_saved(ev.item),
        "delete_saved" => library::delete_saved(ev.item),
        "tab_places" => tracks::show_tab(Tab::Places),
        "tab_tracks" => tracks::show_tab(Tab::Tracks),
        "open_tracks" => library::open_tracks(),
        "pick_trace" => tracks::open(ev.item),
        "delete_trace" => tracks::delete(ev.item),
        "import_gpx" => tracks::import(),
        "close_track" => home::close_track(),
        "sign_out" => account::sign_out(),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{Screen, STATE};
    use crate::testing::{reset, setup_controls_only};
    use crate::LAYERS;

    #[test]
    fn a_launch_without_an_account_opens_the_sign_in() {
        reset();
        STATE.with(|s| s.borrow_mut().screen = Screen::SignIn);
        assert_eq!(screen(), Screen::SignIn);
        assert_eq!(view_index(), SIGNIN_FIRST, "the server screen of the shared sign-in");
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
}
