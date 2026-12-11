//! The user's position on the map: the « Ma position » button (permission on first use, a blue dot with its accuracy
//! circle, recentring), the passive watch that keeps the dot current while browsing, and the one-shot lookups the
//! directions' start point and the « autour de moi » searches use.
//!
//! The platform service (`kubuno_mobile_platform::location`) calls back on an unspecified thread: every callback here only
//! posts the result to the UI thread (`post_ui`), where the app state lives. Reading a position never shows the
//! permission prompt: it is requested once, from the button.

use std::time::Duration;

use kubuno_mobile_platform::location::{self, Accuracy, LocationOptions, Permission, Position};
use kubuno_mobile_platform::PlatformError;
use kubuno_mobile_render::post_ui;

use crate::controls::map_view;
use crate::publish::publish;
use crate::state::STATE;

/// The message of a location failure, in French, for the notice line.
pub(crate) fn error_text(e: &PlatformError) -> String {
    match e {
        PlatformError::PermissionDenied(_) => {
            "Localisation refusée. Autorisez Kubuno Maps à utiliser votre position dans les réglages de l'appareil.".into()
        }
        PlatformError::Unavailable(_) => "La localisation est désactivée sur l'appareil. Activez-la dans les réglages.".into(),
        PlatformError::Timeout => "Position introuvable pour le moment. Réessayez à découvert ou près d'une fenêtre.".into(),
        PlatformError::Unsupported(_) => "La localisation n'est pas disponible sur cet appareil.".into(),
        _ => "Position indisponible pour le moment.".into(),
    }
}

/// What a one-shot fix asks for (the first fix of the button, the start of a route, an explore search).
fn one_shot() -> LocationOptions {
    LocationOptions { accuracy: Accuracy::Balanced, timeout: Duration::from_secs(12), max_age: Duration::from_secs(30), ..Default::default() }
}

/// What the passive watch behind the blue dot asks for: no battery-hungry GPS, an update every few seconds and metres.
fn browsing() -> LocationOptions {
    LocationOptions { accuracy: Accuracy::Balanced, min_interval: Duration::from_secs(3), min_distance_m: 5.0, ..Default::default() }
}

/// What navigation asks for: the best the device can do, an update every second.
pub(crate) fn guiding() -> LocationOptions {
    LocationOptions { min_distance_m: 2.0, ..LocationOptions::high() }
}

/// The notice line under the map (empty: none).
pub(crate) fn set_notice(text: impl Into<String>) {
    STATE.with(|s| s.borrow_mut().loc_notice = text.into());
    publish();
}

/// A good fix: the last location problem is over.
fn clear_notice() {
    STATE.with(|s| s.borrow_mut().loc_notice.clear());
}

/// Whether the permission is granted right now.
fn granted() -> bool {
    location::available() && location::permission() == Ok(Permission::Granted)
}

/// The latest known position as `(lng, lat)`.
pub(crate) fn here() -> Option<(f64, f64)> {
    STATE.with(|s| s.borrow().me.map(|p| (p.longitude, p.latitude)))
}

/// Record a fix: the blue dot and the origin of directions follow it.
pub(crate) fn set_me(p: Position) {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.me = Some(p);
    });
    map_view::set_me(Some((p.longitude, p.latitude, p.accuracy_m)));
}

/// Forget the position and stop the watches (signing out, leaving the app's session).
pub(crate) fn forget() {
    stop_browsing();
    let nav = STATE.with(|s| s.borrow_mut().nav_watch.take());
    drop(nav);
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.me = None;
        s.loc_notice.clear();
    });
    map_view::set_me(None);
}

/// Stop the passive watch (navigation runs its own, and a stopped app needs no updates).
pub(crate) fn stop_browsing() {
    let watch = STATE.with(|s| s.borrow_mut().loc_watch.take());
    drop(watch);
}

/// Keep the blue dot current while the map is browsed: one passive watch, started once the user shared a position.
pub(crate) fn start_browsing() {
    if STATE.with(|s| s.borrow().loc_watch.is_some() || s.borrow().nav_watch.is_some()) || !granted() {
        return;
    }
    let handle = location::watch(browsing(), |result| post_ui(move || on_browsing_fix(result)));
    STATE.with(|s| s.borrow_mut().loc_watch = Some(handle));
}

/// Resume the passive watch after a navigation, when the user had shared a position.
pub(crate) fn resume_browsing() {
    if STATE.with(|s| s.borrow().me.is_some()) {
        start_browsing();
    }
}

fn on_browsing_fix(result: Result<Position, PlatformError>) {
    match result {
        Ok(p) => {
            set_me(p);
            clear_notice();
            publish();
        }
        // The dot stays where it was; the line says why it no longer moves.
        Err(e) => {
            log::warn!("KUBUNO: location watch: {e}");
            set_notice(error_text(&e));
        }
    }
}

// ── The « Ma position » button ─────────────────────────────────────────────────────────────────────────────────────

/// The button was tapped: ask for the permission the first time, then find the position and bring the map to it.
pub(crate) fn locate_tap() {
    if !location::available() {
        return set_notice(error_text(&PlatformError::Unsupported("location")));
    }
    match location::permission() {
        Ok(Permission::Granted) => find_and_centre(),
        Ok(Permission::NotDetermined) => location::request_permission(|answer| post_ui(move || after_permission(answer))),
        Ok(Permission::Denied) => set_notice(error_text(&PlatformError::PermissionDenied("location"))),
        Err(e) => set_notice(error_text(&e)),
    }
}

fn after_permission(answer: Result<Permission, PlatformError>) {
    match answer {
        Ok(Permission::Granted) => find_and_centre(),
        Ok(_) => set_notice(error_text(&PlatformError::PermissionDenied("location"))),
        Err(e) => set_notice(error_text(&e)),
    }
}

/// Centre on the position we know at once, then on the fresh fix, and keep the dot moving.
fn find_and_centre() {
    if let Some((lng, lat)) = here() {
        map_view::focus(lng, lat);
        publish();
    } else {
        set_notice("Recherche de votre position…");
    }
    location::current_position_async(one_shot(), |result| post_ui(move || centre_on(result)));
}

fn centre_on(result: Result<Position, PlatformError>) {
    match result {
        Ok(p) => {
            set_me(p);
            clear_notice();
            map_view::focus(p.longitude, p.latitude);
            start_browsing();
            publish();
        }
        Err(e) => {
            log::warn!("KUBUNO: location: {e}");
            set_notice(error_text(&e));
        }
    }
}

// ── One-shot lookups for the other screens ─────────────────────────────────────────────────────────────────────────

/// `then(Some(position))` once the position is known, or `then(None)` when there is none (no permission, no location
/// service, no fix in time): the caller falls back to the map centre. It never shows the permission prompt. `then`
/// runs on the UI thread.
pub(crate) fn with_position(then: impl FnOnce(Option<(f64, f64)>) + Send + 'static) {
    if let Some(here) = here() {
        return then(Some(here));
    }
    if !granted() {
        return then(None);
    }
    location::current_position_async(one_shot(), move |result| {
        post_ui(move || match result {
            Ok(p) => {
                set_me(p);
                clear_notice();
                start_browsing();
                publish();
                then(Some((p.longitude, p.latitude)));
            }
            Err(e) => {
                log::warn!("KUBUNO: location: {e}");
                set_notice(error_text(&e));
                then(None);
            }
        });
    });
}

/// Whether the « Ma position » button is shown (the device can locate itself).
pub(crate) fn has_locator() -> bool {
    location::available()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_failure_has_a_clear_french_message() {
        assert!(error_text(&PlatformError::PermissionDenied("location")).contains("réglages"));
        assert!(error_text(&PlatformError::Unavailable("off")).contains("désactivée"));
        assert!(error_text(&PlatformError::Timeout).contains("introuvable"));
        assert!(error_text(&PlatformError::Unsupported("x")).contains("pas disponible"));
        assert!(error_text(&PlatformError::Failed("jni".into())).contains("indisponible"));
    }
}
