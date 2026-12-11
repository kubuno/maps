//! The account: signing in through the shared sign-in screens, the profile and signing out.

use kubuno_mobile_account::{platform_store, spawn, Session};
use kubuno_mobile_platform::storage::AppDir;
use kubuno_mobile_render::post_ui;

use crate::cache;
use crate::controls::map_view;
use crate::publish::publish;
use crate::state::{set_screen, Screen, STATE};
use crate::{locate, nav};

/// The cache key of the signed-in account.
pub(crate) fn account_key() -> Option<String> {
    STATE.with(|s| s.borrow().session.as_ref().map(cache::account_key))
}

// ── Account ─────────────────────────────────────────────────────────────────────────────────────────────────────

/// Show the shared sign-in screens; the session comes back to [`signed_in`].
pub(crate) fn begin_sign_in() {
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
pub(crate) fn signed_in(session: Session) {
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
pub(crate) fn refresh_profile() {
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
pub(crate) fn sign_out() {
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
