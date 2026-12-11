//! Turn-by-turn navigation. With a position source the guidance is real: a high-accuracy location watch feeds
//! [`crate::guidance`], which says which manoeuvre is next and how far it is, when the destination is reached and
//! when the user left the route (the route is then computed again from where they are, through the same Maps API call
//! as the directions). Without one (no location service, permission refused) the screen falls back to the simulated
//! walk through the steps, with a line saying so.
//!
//! The watch lives exactly as long as the navigation: leaving the screen, signing out or arriving drops it.

use std::time::{Duration, Instant};

use kubuno_mobile_account::spawn;
use kubuno_mobile_platform::location::{self, Permission, Position};
use kubuno_mobile_platform::PlatformError;
use kubuno_mobile_render::post_ui;

use crate::controls::map_view;
use crate::guidance::{Frame, Guide, Progress};
use crate::net::{self, RouteOption};
use crate::locate;
use crate::publish::publish;
use crate::screens::account::begin_sign_in;
use crate::screens::navigation::{build_nav_ticks, nav_tick};
use crate::state::{session_expired, Screen, STATE};

/// The shortest time between two route recomputations (a user driving off the route would otherwise trigger one per fix).
const REROUTE_COOLDOWN: Duration = Duration::from_secs(10);

/// What the guidance is doing besides following the route.
pub(crate) struct Live {
    pub guide: Option<Guide>,
    /// A fix was received (a watch that fails before any fix means there is no position source).
    pub got_fix: bool,
    /// When the route was last recomputed, and whether a computation is under way.
    pub last_reroute: Option<Instant>,
    pub rerouting: bool,
    /// The destination was reached.
    pub arrived: bool,
    /// A notice about the route (recomputed, could not be) stays on screen until then, whatever the next fixes say.
    pub notice_until: Option<Instant>,
}

impl Live {
    pub(crate) const fn new() -> Self {
        Live { guide: None, got_fix: false, last_reroute: None, rerouting: false, arrived: false, notice_until: None }
    }
}

/// How long a route notice stays on screen.
const NOTICE_TIME: Duration = Duration::from_secs(6);

/// Start the navigation on the selected route: real guidance when the device can locate itself, else the simulation.
pub(crate) fn start() {
    let route = STATE.with(|s| {
        let s = s.borrow();
        s.routes.get(s.route_sel).cloned()
    });
    let Some(route) = route else { return };
    if route.steps.is_empty() {
        return;
    }
    locate::stop_browsing();
    let gen = STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.nav_active = true;
        s.nav_gen = s.nav_gen.wrapping_add(1);
        s.screen = Screen::Navigation;
        s.nav_live = Live::new();
        s.nav_distance.clear();
        s.nav_eta.clear();
        s.nav_remaining.clear();
        s.nav_instruction = "Recherche de votre position…".into();
        s.loc_notice.clear();
        s.nav_gen
    });
    publish();
    if !location::available() {
        return simulate(gen, route, &locate::error_text(&PlatformError::Unsupported("location")));
    }
    match location::permission() {
        Ok(Permission::Granted) => begin(gen, route),
        Ok(Permission::NotDetermined) => {
            location::request_permission(move |answer| post_ui(move || after_permission(gen, route, answer)));
        }
        Ok(Permission::Denied) => simulate(gen, route, &locate::error_text(&PlatformError::PermissionDenied("location"))),
        Err(e) => simulate(gen, route, &locate::error_text(&e)),
    }
}

fn is_live(gen: u64) -> bool {
    STATE.with(|s| {
        let s = s.borrow();
        s.nav_active && s.nav_gen == gen
    })
}

fn after_permission(gen: u64, route: RouteOption, answer: Result<Permission, PlatformError>) {
    if !is_live(gen) {
        return;
    }
    match answer {
        Ok(Permission::Granted) => begin(gen, route),
        Ok(_) => simulate(gen, route, &locate::error_text(&PlatformError::PermissionDenied("location"))),
        Err(e) => simulate(gen, route, &locate::error_text(&e)),
    }
}

/// Follow the route with the device's position.
fn begin(gen: u64, route: RouteOption) {
    let Some(guide) = Guide::new(&route) else {
        return simulate(gen, route, "Cet itinéraire n'a pas de tracé à suivre.");
    };
    STATE.with(|s| s.borrow_mut().nav_live.guide = Some(guide));
    let handle = location::watch(locate::guiding(), move |result| post_ui(move || on_fix(gen, result)));
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        // A watch that could not start already reported its error (queued); the handle is then inert.
        s.nav_watch = Some(handle);
    });
}

/// Stop following (leaving the navigation, signing out, arriving): drop the watch and the guidance.
pub(crate) fn stop() {
    let watch = STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.nav_live = Live::new();
        s.nav_watch.take()
    });
    drop(watch);
}

/// Fall back to the simulated walk through the steps, saying why.
fn simulate(gen: u64, route: RouteOption, why: &str) {
    if !is_live(gen) {
        return;
    }
    stop();
    STATE.with(|s| s.borrow_mut().loc_notice = format!("{why} Navigation simulée."));
    let ticks = build_nav_ticks(&route);
    if let Some(first) = ticks.first().cloned() {
        nav_tick(gen, first);
    }
    let rest: Vec<_> = ticks.into_iter().skip(1).collect();
    std::thread::spawn(move || {
        for t in rest {
            std::thread::sleep(Duration::from_millis(1500));
            post_ui(move || nav_tick(gen, t));
        }
    });
}

/// A fix (or a failure) of the guidance watch.
fn on_fix(gen: u64, result: Result<Position, PlatformError>) {
    if !is_live(gen) {
        return;
    }
    match result {
        Ok(p) => {
            STATE.with(|s| s.borrow_mut().nav_live.got_fix = true);
            locate::set_me(p);
            guide_fix(gen, p);
        }
        Err(e) => {
            log::warn!("KUBUNO: navigation location: {e}");
            let (first, dead) = STATE.with(|s| {
                let s = s.borrow();
                (!s.nav_live.got_fix, matches!(e, PlatformError::PermissionDenied(_) | PlatformError::Unsupported(_)))
            });
            if first && dead {
                // No position source at all: the simulation takes over.
                let route = STATE.with(|s| s.borrow().routes.get(s.borrow().route_sel).cloned());
                if let Some(route) = route {
                    return simulate(gen, route, &locate::error_text(&e));
                }
            }
            // The watch goes on (the user may switch the location service back on); the line says what is wrong.
            STATE.with(|s| s.borrow_mut().loc_notice = locate::error_text(&e));
            publish();
        }
    }
}

fn guide_fix(gen: u64, p: Position) {
    let progress = STATE.with(|s| {
        let mut s = s.borrow_mut();
        if s.nav_live.arrived {
            return None;
        }
        s.nav_live.guide.as_mut().map(|g| g.update((p.longitude, p.latitude), p.accuracy_m))
    });
    match progress {
        Some(Progress::OnRoute(frame)) => show(&frame, p),
        Some(Progress::Arrived(frame)) => {
            show(&frame, p);
            // Arrived: no more fixes needed. The screen stays until the user leaves it.
            let watch = STATE.with(|s| {
                let mut s = s.borrow_mut();
                s.nav_live.arrived = true;
                s.nav_watch.take()
            });
            drop(watch);
        }
        Some(Progress::OffRoute { distance_m }) => reroute(gen, p, distance_m),
        Some(Progress::Wandering) | None => {
            map_view::follow(p.longitude, p.latitude);
            publish();
        }
    }
}

/// Put a frame on the screen and keep the map on the user.
fn show(frame: &Frame, p: Position) {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.nav_distance.clone_from(&frame.distance);
        s.nav_instruction.clone_from(&frame.instruction);
        s.nav_icon = frame.icon;
        s.nav_eta.clone_from(&frame.eta);
        s.nav_remaining.clone_from(&frame.remaining);
        if s.nav_live.notice_until.is_none_or(|t| Instant::now() >= t) {
            s.loc_notice.clear();
        }
    });
    map_view::follow(p.longitude, p.latitude);
    publish();
}

/// The user left the route: compute a new one from their position to the same destination.
fn reroute(gen: u64, p: Position, distance_m: f64) {
    let plan = STATE.with(|s| {
        let mut s = s.borrow_mut();
        let busy = s.nav_live.rerouting || s.nav_live.last_reroute.is_some_and(|t| t.elapsed() < REROUTE_COOLDOWN);
        let end = s.nav_live.guide.as_ref().map(Guide::destination);
        let api = s.session.as_ref().map(|x| x.api.clone());
        match (busy, end, api) {
            (false, Some(end), Some(api)) => {
                s.nav_live.rerouting = true;
                s.nav_live.last_reroute = Some(Instant::now());
                s.nav_instruction = "Recalcul de l'itinéraire…".into();
                s.nav_distance.clear();
                Some((api, end, s.dir_mode))
            }
            _ => None,
        }
    });
    map_view::follow(p.longitude, p.latitude);
    publish();
    let Some((api, end, mode)) = plan else { return };
    log::info!("KUBUNO: {distance_m:.0} m off the route: computing a new one");
    let from = (p.longitude, p.latitude);
    spawn(async move {
        let result = net::compute_route(&api, from, end, mode).await;
        post_ui(move || finish_reroute(gen, result));
    });
}

fn finish_reroute(gen: u64, result: Result<Vec<RouteOption>, kubuno_mobile_account::ApiError>) {
    if !is_live(gen) {
        return;
    }
    STATE.with(|s| s.borrow_mut().nav_live.rerouting = false);
    match result {
        Ok(routes) if !routes.is_empty() => {
            let Some(guide) = Guide::new(&routes[0]) else {
                return STATE.with(|s| s.borrow_mut().loc_notice = "Recalcul impossible : itinéraire sans tracé.".into());
            };
            map_view::set_route(guide.geometry().to_vec());
            STATE.with(|s| {
                let mut s = s.borrow_mut();
                s.routes = routes;
                s.route_sel = 0;
                s.nav_live.guide = Some(guide);
                s.loc_notice = "Itinéraire recalculé.".into();
                s.nav_live.notice_until = Some(Instant::now() + NOTICE_TIME);
            });
            // The next fix shows the new banner; until then say what happened.
            STATE.with(|s| s.borrow_mut().nav_instruction = "Suivez l'itinéraire".into());
            publish();
        }
        Ok(_) => notice_after_failure("Aucun nouvel itinéraire trouvé depuis votre position."),
        Err(e) if session_expired(&e) => begin_sign_in(),
        Err(e) => {
            log::warn!("KUBUNO: reroute failed: {e}");
            notice_after_failure("Recalcul impossible pour le moment. Rejoignez l'itinéraire affiché.");
        }
    }
}

fn notice_after_failure(text: &str) {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.loc_notice = text.into();
        s.nav_live.notice_until = Some(Instant::now() + NOTICE_TIME);
        s.nav_instruction = "Hors itinéraire".into();
    });
    publish();
}
