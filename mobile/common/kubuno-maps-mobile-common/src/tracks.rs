//! GPX tracks: the library's « Traces » tab (the account's tracks, cached for offline), opening one (its line on the
//! map, its statistics and elevation profile), importing a `.gpx` file through the system file picker, and deleting.

use kubuno_maps_core::format::{fmt_distance, fmt_duration_short};
use kubuno_mobile_account::spawn;
use kubuno_mobile_platform::picker::{self, PickKind, PickRequest, PickedFile};
use kubuno_mobile_platform::storage::AppDir;
use kubuno_mobile_platform::PlatformError;
use kubuno_mobile_render::post_ui;

use crate::controls::{elevation, map_view};
use crate::net::{self, Trace, Track};
use crate::{begin_sign_in, cache, publish, session_expired, Screen, STATE};

/// The largest GPX file imported (the server enforces its own ceiling too).
const GPX_MAX: u64 = 25 * 1024 * 1024;

/// The tab of the library sheet.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Tab {
    Places,
    Tracks,
}

/// The track opened on the map: its list row and its points.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Opened {
    pub trace: Trace,
    pub track: Track,
}

/// `"Boucle.gpx"` becomes `"Boucle"`.
pub(crate) fn display_name(file: &str) -> String {
    let stem = file.rsplit_once('.').filter(|(_, ext)| ext.eq_ignore_ascii_case("gpx")).map_or(file, |(s, _)| s);
    stem.trim().to_string()
}

/// The second line of a track row: length, climb, duration.
pub(crate) fn summary(t: &Trace) -> String {
    let mut parts = vec![fmt_distance(t.distance_m)];
    if t.elevation_gain_m >= 1.0 {
        parts.push(format!("{} m D+", t.elevation_gain_m.round() as i64));
    }
    if let Some(secs) = t.duration_secs.filter(|s| *s > 0) {
        parts.push(fmt_duration_short(secs as f64));
    }
    parts.join(" · ")
}

fn account() -> Option<String> {
    STATE.with(|s| s.borrow().session.as_ref().map(cache::account_key))
}

pub(crate) fn show_tab(tab: Tab) {
    STATE.with(|s| s.borrow_mut().library_tab = tab);
    if tab == Tab::Tracks {
        load_traces();
    }
    publish();
}

/// Fill the tracks list: the cached one at once, then the server's.
pub(crate) fn load_traces() {
    let Some(api) = crate::api() else { return };
    let cached = account().and_then(|a| cache::load_traces(&AppDir::cache(), &a));
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        if s.traces.is_empty() {
            if let Some(rows) = cached {
                s.traces = rows;
            }
        }
        s.traces_status = if s.traces.is_empty() { "Chargement…".into() } else { String::new() };
    });
    publish();
    spawn(async move {
        let result = net::traces(&api).await;
        post_ui(move || finish_traces(result));
    });
}

fn finish_traces(result: Result<Vec<Trace>, kubuno_mobile_account::ApiError>) {
    match result {
        Ok(rows) => {
            cache::remember_traces(account(), rows.clone());
            STATE.with(|s| {
                let mut s = s.borrow_mut();
                s.traces_status = if rows.is_empty() { "Aucune trace. Importez un fichier GPX.".into() } else { String::new() };
                s.traces = rows;
            });
        }
        Err(e) if session_expired(&e) => return begin_sign_in(),
        Err(e) => {
            log::warn!("KUBUNO: tracks failed: {e}");
            STATE.with(|s| {
                let mut s = s.borrow_mut();
                s.traces_status = if s.traces.is_empty() {
                    "Traces indisponibles.".into()
                } else {
                    "Hors ligne : dernière liste connue.".into()
                };
            });
        }
    }
    publish();
}

/// A track row was tapped: fetch its points, then show it on the map with its card.
pub(crate) fn open(item: Option<usize>) {
    let trace = STATE.with(|s| item.and_then(|i| s.borrow().traces.get(i).cloned()));
    let (Some(trace), Some(api)) = (trace, crate::api()) else { return };
    let gen = STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.track_gen = s.track_gen.wrapping_add(1);
        s.traces_status = format!("Ouverture de « {} »…", trace.name);
        s.track_gen
    });
    publish();
    spawn(async move {
        let result = net::track(&api, &trace.id).await;
        post_ui(move || finish_open(gen, trace, result));
    });
}

fn finish_open(gen: u64, trace: Trace, result: Result<Track, kubuno_mobile_account::ApiError>) {
    if STATE.with(|s| s.borrow().track_gen) != gen {
        return;
    }
    match result {
        Ok(track) if track.points.len() >= 2 => show(Opened { trace, track }),
        Ok(_) => {
            STATE.with(|s| s.borrow_mut().traces_status = "Cette trace est vide.".into());
            publish();
        }
        Err(e) if session_expired(&e) => begin_sign_in(),
        Err(e) => {
            log::warn!("KUBUNO: track failed: {e}");
            STATE.with(|s| s.borrow_mut().traces_status = "Impossible de charger la trace.".into());
            publish();
        }
    }
}

/// Draw `opened` on the map, centre the map on it, and show the track card.
pub(crate) fn show(opened: Opened) {
    let geometry = opened.track.geometry();
    if let Some(&(lng, lat)) = geometry.get(geometry.len() / 2) {
        map_view::focus(lng, lat);
    }
    map_view::clear_marker();
    map_view::set_route(geometry);
    elevation::set_profile(opened.track.profile());
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.track = Some(opened);
        s.screen = Screen::Track;
    });
    publish();
}

/// Delete the track of a row (the trash button), then refresh the list.
pub(crate) fn delete(item: Option<usize>) {
    let trace = STATE.with(|s| item.and_then(|i| s.borrow().traces.get(i).cloned()));
    let (Some(trace), Some(api)) = (trace, crate::api()) else { return };
    STATE.with(|s| s.borrow_mut().traces.retain(|t| t.id != trace.id));
    publish();
    spawn(async move {
        let result = net::delete_trace(&api, &trace.id).await;
        post_ui(move || match result {
            Ok(()) => load_traces(),
            Err(e) if session_expired(&e) => begin_sign_in(),
            Err(e) => {
                log::warn!("KUBUNO: delete track failed: {e}");
                STATE.with(|s| s.borrow_mut().traces_status = "Suppression impossible.".into());
                load_traces();
            }
        });
    });
}

/// « Importer un GPX »: ask the system picker for a file, then upload it.
pub(crate) fn import() {
    picker::pick_files(PickRequest { multiple: false, kind: PickKind::Any }, |result| match result {
        Ok(files) => {
            if let Some(file) = files.into_iter().next() {
                read_in_background(file);
            }
        }
        Err(e) => post_ui(move || import_failed(e)),
    });
}

/// The file's bytes are read off the UI thread (a track can be a few MB).
fn read_in_background(file: PickedFile) {
    std::thread::spawn(move || {
        let loaded = load(&file);
        post_ui(move || match loaded {
            Ok((name, bytes)) => upload(name, bytes),
            Err(e) => import_failed(e),
        });
    });
}

/// The display name and the bytes of a picked GPX file; the error is what the tab says.
fn load(file: &PickedFile) -> Result<(String, Vec<u8>), PlatformError> {
    if !file.name.to_ascii_lowercase().ends_with(".gpx") {
        return Err(PlatformError::Invalid("Choisissez un fichier .gpx.".into()));
    }
    if file.size > GPX_MAX {
        return Err(PlatformError::Invalid(format!("« {} » dépasse {} Mo.", file.name, GPX_MAX / (1024 * 1024))));
    }
    Ok((display_name(&file.name), file.read_all(GPX_MAX)?))
}

fn import_failed(e: PlatformError) {
    let text = match e {
        PlatformError::Cancelled => return,
        PlatformError::Invalid(text) => text,
        PlatformError::Unsupported(_) => "Sélection de fichier indisponible sur cet appareil.".into(),
        other => {
            log::warn!("KUBUNO: GPX pick failed: {other}");
            "Impossible de lire le fichier.".into()
        }
    };
    STATE.with(|s| s.borrow_mut().traces_status = text);
    publish();
}

pub(crate) fn upload(name: String, bytes: Vec<u8>) {
    let Some(api) = crate::api() else { return };
    STATE.with(|s| s.borrow_mut().traces_status = format!("Import de « {name} »…"));
    publish();
    spawn(async move {
        let result = net::upload_trace(&api, &name, bytes).await;
        post_ui(move || match result {
            Ok(()) => load_traces(),
            Err(e) if session_expired(&e) => begin_sign_in(),
            Err(e) => {
                log::warn!("KUBUNO: GPX upload failed: {e}");
                STATE.with(|s| s.borrow_mut().traces_status = "Échec de l'import GPX.".into());
                publish();
            }
        });
    });
}

/// The statistics the track card binds: distance, climb, duration (a dash when the file has none).
pub(crate) fn stats(t: &Track) -> (String, String, String) {
    (
        fmt_distance(t.distance_m),
        format!("{} m", t.elevation_gain_m.round() as i64),
        t.duration_secs.filter(|s| *s > 0).map_or("-".into(), |s| fmt_duration_short(s as f64)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_display_name_drops_the_gpx_extension_only() {
        assert_eq!(display_name("Boucle du Mont Aigu.gpx"), "Boucle du Mont Aigu");
        assert_eq!(display_name("sortie.GPX"), "sortie");
        assert_eq!(display_name("notes.txt"), "notes.txt");
    }

    #[test]
    fn a_track_row_summarises_length_climb_and_time() {
        let t = Trace { id: "1".into(), name: "x".into(), distance_m: 12_400.0, elevation_gain_m: 620.4, duration_secs: Some(11_400) };
        assert_eq!(summary(&t), "12 km · 620 m D+ · 3 h 10");
        let flat = Trace { id: "2".into(), name: "y".into(), distance_m: 800.0, elevation_gain_m: 0.0, duration_secs: None };
        assert_eq!(summary(&flat), "800 m");
    }

    #[test]
    fn only_gpx_files_are_imported() {
        let ok = PickedFile::from_bytes("Tour.gpx", "application/gpx+xml", b"<gpx/>".to_vec());
        assert_eq!(load(&ok).map(|(n, b)| (n, b.len())).ok(), Some(("Tour".to_string(), 6)));
        let bad = PickedFile::from_bytes("photo.jpg", "image/jpeg", vec![1, 2, 3]);
        assert!(matches!(load(&bad), Err(PlatformError::Invalid(_))));
    }
}
