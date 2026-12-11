//! Where the tiles come from and go: the per-user disk cache folder, the TileJSON template of the vector tiles, and
//! the downloads (a vector tile is decoded with the module's shared engine, a raster one is kept as an image file).
//! The worker threads of the parent module call these; nothing here touches the in-memory state beyond the remembered
//! template.

use std::path::{Path, PathBuf};
use std::time::Duration;

use kubuno_maps_core::basemap::TileSource;
use kubuno_maps_core::mvt::{self, Tile};

use super::{Inner, TileKey, TILEJSON_URL};

/// The per-user cache folder for downloaded tiles.
pub fn default_cache_dir() -> Option<PathBuf> {
    let base = if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Kubuno").join("Maps"))
    } else if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Caches/Kubuno/Maps"))
    } else {
        std::env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
            .map(|d| d.join("kubuno").join("maps"))
    };
    base.map(|b| b.join("tiles"))
}

/// The vector tile URL template: from memory, else a recently remembered one, else the TileJSON (remembered on disk
/// for offline starts; an offline store uses whatever it remembers).
pub(super) fn vector_template(inner: &Inner, http: Option<&reqwest::blocking::Client>) -> Option<String> {
    if let Some(t) = inner.lock().template.clone() {
        return Some(t);
    }
    let remembered = inner.cache_dir.as_ref().map(|d| d.join("tilejson-template.txt"));
    let read = |p: &PathBuf| std::fs::read_to_string(p).ok().map(|t| t.trim().to_string()).filter(|t| !t.is_empty());
    // A template remembered less than a day ago is used as is (the planet data is rebuilt about weekly).
    let fresh = remembered.as_ref().filter(|p| {
        inner.offline
            || std::fs::metadata(p).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|age| age < Duration::from_secs(86_400))
    });
    let t = if let Some(t) = fresh.and_then(read) {
        t
    } else {
        let fetched = http.and_then(|c| {
            let json: serde_json::Value = c.get(TILEJSON_URL).send().ok()?.error_for_status().ok()?.json().ok()?;
            json["tiles"][0].as_str().map(str::to_string)
        });
        match fetched {
            Some(t) => {
                if let Some(p) = &remembered {
                    write_atomic(p, t.as_bytes());
                }
                t
            }
            None => read(remembered.as_ref()?)?,
        }
    };
    inner.lock().template = Some(t.clone());
    Some(t)
}

fn fill_template(template: &str, (z, x, y): TileKey) -> String {
    template.replace("{z}", &z.to_string()).replace("{x}", &x.to_string()).replace("{y}", &y.to_string())
}

fn download(http: Option<&reqwest::blocking::Client>, url: &str, what: &str) -> Option<Vec<u8>> {
    match http?.get(url).send().and_then(|r| r.error_for_status()).and_then(|r| r.bytes()) {
        Ok(b) => Some(b.to_vec()),
        Err(e) => {
            tracing::warn!("[maps] tile {what}: {e}");
            None
        }
    }
}

/// One vector tile from the disk cache, else the network (then cached). `None` on failure.
pub(super) fn load_vector(inner: &Inner, http: Option<&reqwest::blocking::Client>, template: &str, key: TileKey) -> Option<Tile> {
    let (z, x, y) = key;
    // The data version (the path segment before `{z}`) keys the disk cache, so a new planet build is not mixed in.
    let version = template.split("/{z}").next().and_then(|p| p.rsplit('/').next()).unwrap_or("planet");
    let file = inner.cache_dir.as_ref().map(|d| d.join(version).join(z.to_string()).join(x.to_string()).join(format!("{y}.pbf")));
    if let Some(bytes) = file.as_ref().and_then(|f| std::fs::read(f).ok()) {
        if let Ok(tile) = mvt::decode(&bytes) {
            return Some(tile);
        }
    }
    let bytes = download(http, &fill_template(template, key), &format!("{z}/{x}/{y}"))?;
    let tile = match mvt::decode(&bytes) {
        Ok(t) => t,
        Err(e) => {
            tracing::warn!("[maps] tile {z}/{x}/{y}: {e}");
            return None;
        }
    };
    if let Some(f) = &file {
        write_atomic(f, &bytes);
    }
    Some(tile)
}

/// The image type of `bytes` from its signature, as a file extension.
pub(super) fn image_extension(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        Some("png")
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("jpg")
    } else {
        None
    }
}

/// One raster tile as a cached image file, downloading it first when needed. `None` on failure.
pub(super) fn load_raster(inner: &Inner, http: Option<&reqwest::blocking::Client>, src: TileSource, key: TileKey) -> Option<PathBuf> {
    let (z, x, y) = key;
    let dir = inner.cache_dir.as_ref()?.join(src.id).join(z.to_string()).join(x.to_string());
    for ext in ["png", "jpg"] {
        let f = dir.join(format!("{y}.{ext}"));
        if f.is_file() {
            return Some(f);
        }
    }
    // Spread over the source's mirrors (round-robin by tile, like the web).
    let template = *src.tiles.get((x as usize + y as usize) % src.tiles.len().max(1))?;
    let bytes = download(http, &fill_template(template, key), &format!("{}/{z}/{x}/{y}", src.id))?;
    let Some(ext) = image_extension(&bytes) else {
        tracing::warn!("[maps] tile {}/{z}/{x}/{y}: not an image", src.id);
        return None;
    };
    let f = dir.join(format!("{y}.{ext}"));
    write_atomic(&f, &bytes);
    f.is_file().then_some(f)
}

/// Write through a temporary file and rename, so a crash never leaves a truncated tile in the cache.
pub(super) fn write_atomic(path: &Path, bytes: &[u8]) {
    let Some(dir) = path.parent() else { return };
    if std::fs::create_dir_all(dir).is_err() {
        return;
    }
    let tmp = path.with_extension(format!("tmp{}", std::process::id()));
    if std::fs::write(&tmp, bytes).is_ok() && std::fs::rename(&tmp, path).is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
}
