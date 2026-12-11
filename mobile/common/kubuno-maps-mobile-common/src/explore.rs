//! Explore around: the category chips (restaurants, cafés, fuel...) list the places of that category near the map's
//! centre, from the server's POI lookup (`/overpass/nearby`), on the search screen. The server can switch the lookup
//! off for its instance; the screen then says the lookup is unavailable.

use kubuno_mobile_account::spawn;
use kubuno_mobile_render::post_ui;

use crate::controls::map_view;
use crate::net::{self, Place};
use crate::locate;
use crate::publish::publish;
use crate::screens::account::begin_sign_in;
use crate::state::{api, session_expired, set_screen, Screen, STATE};

/// How far from the map's centre the lookup reaches, in metres (the Kotlin app's default).
const RADIUS_M: u32 = 1500;

/// The explore chips: the server's category id and its French label (the Kotlin app's `POI_CATEGORIES`).
pub(crate) const CATEGORIES: &[(&str, &str)] = &[
    ("restaurant", "Restaurants"),
    ("cafe", "Cafés"),
    ("bar", "Bars"),
    ("hotel", "Hôtels"),
    ("supermarket", "Commerces"),
    ("pharmacy", "Pharmacies"),
    ("fuel", "Carburant"),
    ("parking", "Parkings"),
    ("museum", "Musées"),
    ("hospital", "Santé"),
    ("atm", "Distributeurs"),
    ("transit", "Transports"),
];

/// The category a chip handler (`cat_<id>`) names.
pub(crate) fn category_of_handler(handler: &str) -> Option<(&'static str, &'static str)> {
    let id = handler.strip_prefix("cat_")?;
    CATEGORIES.iter().find(|(c, _)| *c == id).copied()
}

/// A chip was tapped: list that category around the user when the position is known (or can be found), else around the
/// map's centre, on the search screen.
pub(crate) fn explore(id: &'static str, label: &'static str) {
    let Some(api) = api() else { return };
    let centre = map_view::center().unwrap_or_else(|| STATE.with(|s| s.borrow().center));
    let gen = STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.search_gen = s.search_gen.wrapping_add(1);
        s.search_status = format!("{label} à proximité…");
        s.results.clear();
        s.explore_center = Some(centre);
        s.screen = Screen::Search;
        s.search_gen
    });
    set_screen(Screen::Search);
    publish();
    locate::with_position(move |here| {
        if STATE.with(|s| s.borrow().search_gen) != gen {
            return; // another search or a back superseded this one
        }
        // Around the user when there is a position; the rows then show their distance from it.
        let around = here.unwrap_or(centre);
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            s.explore_center = Some(around);
            s.search_status =
                if here.is_some() { format!("{label} autour de vous…") } else { format!("{label} à proximité…") };
        });
        publish();
        spawn(async move {
            let result = net::nearby(&api, around, RADIUS_M, id).await;
            post_ui(move || finish(gen, label, here.is_some(), result));
        });
    });
}

fn finish(gen: u64, label: &'static str, from_user: bool, result: Result<Vec<Place>, kubuno_mobile_account::ApiError>) {
    if STATE.with(|s| s.borrow().search_gen) != gen {
        return; // another search or a back superseded this one
    }
    let near = if from_user { "autour de vous" } else { "à proximité" };
    match result {
        Ok(places) => STATE.with(|s| {
            let mut s = s.borrow_mut();
            s.search_status = if places.is_empty() {
                if from_user { "Aucun lieu de cette catégorie autour de vous".to_string() } else { "Aucun lieu de cette catégorie à proximité".to_string() }
            } else {
                format!("{label} {near}")
            };
            s.results = places;
        }),
        Err(e) if session_expired(&e) => return begin_sign_in(),
        Err(e) => {
            log::warn!("KUBUNO: explore failed: {e}");
            STATE.with(|s| s.borrow_mut().search_status = "Points d'intérêt momentanément indisponibles".into());
        }
    }
    publish();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chip_handler_names_its_category() {
        assert_eq!(category_of_handler("cat_fuel"), Some(("fuel", "Carburant")));
        assert_eq!(category_of_handler("cat_unknown"), None);
        assert_eq!(category_of_handler("run_search"), None);
    }

    #[test]
    fn every_chip_has_a_distinct_id() {
        let mut ids: Vec<&str> = CATEGORIES.iter().map(|c| c.0).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), CATEGORIES.len());
    }
}
