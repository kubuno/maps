//! The offline cache: the account's saved places, tracks and recent searches, kept on the phone so the library and the
//! search suggestions open on something when the server cannot be reached.
//!
//! It lives in the app's private cache directory (`kubuno_mobile_platform::storage::AppDir::cache()`), which the OS may
//! empty when space runs short - fine for a cache, the app just fetches again. Layout, one folder per account
//! (`maps/<server>.<user>/<what>.json`). An entry carries a format version; one that cannot be read is ignored.
//! Signing out clears the account's folder. Reads are small and happen on the UI thread when a screen opens; writes run
//! on the background runtime.

use kubuno_mobile_account::{spawn, Session};
use kubuno_mobile_platform::storage::AppDir;
use serde::{Deserialize, Serialize};

use crate::net::{HistoryEntry, Place, Trace};

/// The version of the stored format.
const VERSION: u32 = 1;

#[derive(Serialize, Deserialize)]
struct Entry<T> {
    v: u32,
    data: T,
}

/// `text` reduced to characters that are safe in a file name (anything else becomes `_`).
fn safe(text: &str) -> String {
    text.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect()
}

/// The account part of the file names: its server and user.
pub(crate) fn account_key(session: &Session) -> String {
    format!("{}.{}", session.account.server.trim_end_matches('/'), session.account.user_id)
}

fn rel(account: &str, what: &str) -> String {
    format!("maps/{}/{}.json", safe(account), what)
}

fn put<T: Serialize>(dir: &AppDir, account: &str, what: &str, data: &T) {
    match serde_json::to_vec(&Entry { v: VERSION, data }) {
        Ok(json) => {
            if let Err(e) = dir.write(&rel(account, what), &json) {
                log::warn!("KUBUNO: cache write failed: {e}");
            }
        }
        Err(e) => log::warn!("KUBUNO: cache encode failed: {e}"),
    }
}

fn get<T: for<'de> Deserialize<'de>>(dir: &AppDir, account: &str, what: &str) -> Option<T> {
    let bytes = dir.read(&rel(account, what)).ok().flatten()?;
    let entry: Entry<T> = serde_json::from_slice(&bytes).ok()?;
    (entry.v == VERSION).then_some(entry.data)
}

pub(crate) fn save_places(dir: &AppDir, account: &str, rows: &[Place]) {
    put(dir, account, "places", &rows);
}

pub(crate) fn load_places(dir: &AppDir, account: &str) -> Option<Vec<Place>> {
    get(dir, account, "places")
}

pub(crate) fn save_traces(dir: &AppDir, account: &str, rows: &[Trace]) {
    put(dir, account, "traces", &rows);
}

pub(crate) fn load_traces(dir: &AppDir, account: &str) -> Option<Vec<Trace>> {
    get(dir, account, "traces")
}

pub(crate) fn save_history(dir: &AppDir, account: &str, rows: &[HistoryEntry]) {
    put(dir, account, "history", &rows);
}

pub(crate) fn load_history(dir: &AppDir, account: &str) -> Option<Vec<HistoryEntry>> {
    get(dir, account, "history")
}

/// Forget everything kept for the account (sign-out).
pub(crate) fn clear(dir: &AppDir, account: &str) {
    let folder = format!("maps/{}", safe(account));
    for name in dir.list(&folder).unwrap_or_default() {
        let _ = dir.remove(&format!("{folder}/{name}"));
    }
}

// ── The app's use of the cache (the live directory, the signed-in account) ───────────────────────────────────────

/// Keep the saved places in the background.
pub(crate) fn remember_places(account: Option<String>, rows: Vec<Place>) {
    if let Some(account) = account {
        spawn(async move { save_places(&AppDir::cache(), &account, &rows) });
    }
}

/// Keep the tracks in the background.
pub(crate) fn remember_traces(account: Option<String>, rows: Vec<Trace>) {
    if let Some(account) = account {
        spawn(async move { save_traces(&AppDir::cache(), &account, &rows) });
    }
}

/// Keep the recent searches in the background.
pub(crate) fn remember_history(account: Option<String>, rows: Vec<HistoryEntry>) {
    if let Some(account) = account {
        spawn(async move { save_history(&AppDir::cache(), &account, &rows) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> AppDir {
        let root = std::env::temp_dir().join(format!("kubuno-maps-cache-test-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        AppDir::at(root)
    }

    fn place(name: &str) -> Place {
        Place {
            id: Some("p1".into()),
            name: name.into(),
            detail: "addr".into(),
            lat: 48.0,
            lng: 2.0,
            category: None,
            osm_type: None,
            osm_id: None,
        }
    }

    #[test]
    fn places_round_trip_per_account() {
        let dir = scratch("places");
        save_places(&dir, "https://a.example.u1", &[place("Maison")]);
        assert_eq!(load_places(&dir, "https://a.example.u1"), Some(vec![place("Maison")]));
        assert_eq!(load_places(&dir, "https://a.example.u2"), None, "another account sees nothing");
    }

    #[test]
    fn clearing_forgets_the_account() {
        let dir = scratch("clear");
        save_places(&dir, "acc", &[place("Maison")]);
        save_history(&dir, "acc", &[HistoryEntry { query: "q".into(), place: None }]);
        clear(&dir, "acc");
        assert_eq!(load_places(&dir, "acc"), None);
        assert_eq!(load_history(&dir, "acc"), None);
    }

    #[test]
    fn an_unreadable_entry_is_ignored() {
        let dir = scratch("bad");
        assert!(dir.write(&rel("acc", "places"), b"not json").is_ok());
        assert_eq!(load_places(&dir, "acc"), None);
    }
}
