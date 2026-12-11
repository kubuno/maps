//! Sharing a place: the system share sheet (a text with the place's name, address and an OpenStreetMap link) and the
//! clipboard (the coordinates). Both go through the platform services of the shell; where one is missing the card says
//! so instead of failing silently.

use kubuno_mobile_platform::{clipboard, export, PlatformError};

use crate::net::Place;
use crate::publish::publish;
use crate::state::STATE;

/// The OpenStreetMap link that opens at the place, with its pin.
pub(crate) fn osm_link(place: &Place) -> String {
    format!(
        "https://www.openstreetmap.org/?mlat={:.6}&mlon={:.6}#map=17/{:.6}/{:.6}",
        place.lat, place.lng, place.lat, place.lng
    )
}

/// The coordinates as people write them, latitude first.
pub(crate) fn coordinates_text(place: &Place) -> String {
    format!("{:.5}, {:.5}", place.lat, place.lng)
}

/// The text the share sheet carries: name, address (when it adds something), link.
pub(crate) fn share_text_of(place: &Place) -> String {
    let mut lines = vec![place.name.clone()];
    if !place.detail.trim().is_empty() && place.detail != place.name {
        lines.push(place.detail.clone());
    }
    lines.push(osm_link(place));
    lines.join("\n")
}

fn selected() -> Option<Place> {
    STATE.with(|s| s.borrow().selected.clone())
}

fn notice(text: &str) {
    STATE.with(|s| s.borrow_mut().place_notice = text.to_string());
    publish();
}

/// What the card says when a platform call did not go through.
fn failure_text(e: &PlatformError, what: &str) -> String {
    match e {
        PlatformError::Cancelled => String::new(),
        PlatformError::Unsupported(_) => format!("{what} indisponible sur cet appareil."),
        _ => format!("{what} impossible."),
    }
}

/// « Partager »: open the system share sheet with the selected place.
pub(crate) fn share_place() {
    let Some(place) = selected() else { return };
    match export::share_text(&share_text_of(&place)) {
        Ok(()) => notice(""),
        Err(e) => {
            log::warn!("KUBUNO: share failed: {e}");
            notice(&failure_text(&e, "Le partage"));
        }
    }
}

/// « Copier les coordonnées »: put `lat, lng` on the clipboard.
pub(crate) fn copy_coordinates() {
    let Some(place) = selected() else { return };
    match clipboard::set_clipboard_text(&coordinates_text(&place)) {
        Ok(()) => notice("Coordonnées copiées"),
        Err(e) => {
            log::warn!("KUBUNO: copy failed: {e}");
            notice(&failure_text(&e, "La copie"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn eiffel() -> Place {
        Place {
            id: None,
            name: "Tour Eiffel".into(),
            detail: "Champ de Mars, Paris".into(),
            lat: 48.8584,
            lng: 2.2945,
            category: None,
            osm_type: None,
            osm_id: None,
        }
    }

    #[test]
    fn the_share_text_has_name_address_and_a_map_link() {
        let text = share_text_of(&eiffel());
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], "Tour Eiffel");
        assert_eq!(lines[1], "Champ de Mars, Paris");
        assert!(lines[2].starts_with("https://www.openstreetmap.org/?mlat=48.858400&mlon=2.294500#map=17/"));
    }

    #[test]
    fn a_place_without_an_address_shares_two_lines() {
        let mut p = eiffel();
        p.detail.clear();
        assert_eq!(share_text_of(&p).lines().count(), 2);
    }

    #[test]
    fn coordinates_read_latitude_first() {
        assert_eq!(coordinates_text(&eiffel()), "48.85840, 2.29450");
    }

    #[test]
    fn copying_goes_through_the_clipboard_service() {
        let mem = std::sync::Arc::new(clipboard::MemoryClipboard::default());
        clipboard::install(mem.clone());
        STATE.with(|s| s.borrow_mut().selected = Some(eiffel()));
        copy_coordinates();
        assert_eq!(clipboard::clipboard_text().ok().flatten().as_deref(), Some("48.85840, 2.29450"));
        assert_eq!(STATE.with(|s| s.borrow().place_notice.clone()), "Coordonnées copiées");
    }
}
