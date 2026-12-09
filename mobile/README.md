# Kubuno Maps - mobile app

The Android and iOS app of Kubuno Maps, written in Rust and laid out like the desktop app (`../desktop`): one Cargo
workspace (`Cargo.toml`), one folder per role.

```
mobile/
├── Cargo.toml                                   the mobile Cargo workspace
├── common/kubuno-maps-mobile-common/            the complete app, portable
│   ├── src/views/*.kbview                       the screens (home, directions, layers, library, navigation,
│   │                                            place, search, track), edited in Visual Studio
│   ├── src/controls/                            the host controls of the renderer: map_view.rs (the live,
│   │                                            interactive map) and elevation.rs (a track's elevation profile)
│   ├── src/tiles.rs, raster.rs                  the live basemap: tile maths, the tile store (fetch, disk and memory
│   │                                            caches, background rasterising) and the tiny-skia style canvas
│   ├── src/net.rs, explore.rs, tracks.rs,       the server calls and the app logic: places, directions, explore
│   │   share.rs, cache.rs                       chips, GPX tracks, sharing, the offline cache
│   ├── src/locate.rs, nav.rs, guidance.rs       the device position: the locate button and blue dot, the navigation
│   │                                            watch and the route-following maths (pure, unit-tested)
│   └── examples/                                render the screens / the map gestures to PNG, no device needed
├── android/build-apk.sh                         builds the APK with the Java glue (file picker)
├── android/kubuno-maps-mobile-android/          the APK's entry point (package com.kubuno.maps, launcher icon)
└── ios/kubuno-maps-mobile-ios/                  the iOS app's entry point
```

The screens are rendered by the **shared Kubuno mobile renderer** and run by the **shared Android / iOS shells** -
both in the core repository (`core/mobile`), common to every module's mobile app. This repository holds the Maps
app only: its screens, its `MapView` control and its data. The map maths (Web Mercator projection) come from the
module's shared engine, `../common/core` (`kubuno-maps-core`), like the desktop app and the web.

In Visual Studio the projects are in `Kubuno.Maps.slnx`, under `Mobile/Common`, `Mobile/Android` and `Mobile/iOS`.

## Build

The shared mobile crates come from `kubuno/core` by git tag (`mobile-v*`), so this repository builds on its own.

```bash
# Portable app: tests, and the screens rendered to PNG files (any OS).
cargo test -p kubuno-maps-mobile-common
cargo run  -p kubuno-maps-mobile-common --example render_views -- <font.ttf> <out-dir>
cargo run  -p kubuno-maps-mobile-common --example map_zoom_demo -- <font.ttf> <out-dir>

# Android APK (needs the Android SDK + NDK and cargo-apk).
cd android/kubuno-maps-mobile-android && cargo apk build --target x86_64-linux-android

# iOS (on a Mac with the iOS SDK).
cargo build -p kubuno-maps-mobile-ios --target aarch64-apple-ios-sim
```

The previous Kotlin/Jetpack Compose app (MapLibre Native) that lived here is retired; it remains in the git history.

## What the app does

Everything goes through the signed-in account of your Kubuno server (the Maps module's `/api/v1/maps/` routes).

- A live map: the OpenFreeMap vector tiles (the basemap of the web and desktop apps), styled with the shared engine and
  drawn on the phone; drag to pan, pinch to zoom, place names without overlaps, the route, the selected place, the saved
  places and the GPX track drawn over it. See "The live map" below (the tiles come straight from OpenFreeMap, not through your server).
- Search a place or an address, with the account's recent searches (kept for offline) and the explore chips
  (restaurants, cafes, fuel, pharmacies... listed nearest first around the map centre).
- Hold a finger on the map to ask what is there (reverse geocoding) and open its card.
- The place card: directions, save to / remove from the account, share (system share sheet: name, address and an
  OpenStreetMap link), copy the coordinates.
- Directions by car, bike or foot with alternatives, the road-following line on the map, the turn-by-turn steps and a swap
  button; the trip starts at "Ma position" when the device position is known, else at the map centre. Real turn-by-turn
  navigation follows the device position (see "Device location" below).
- A "Ma position" button on the map: the system permission is requested on the first tap, then the map shows a blue dot
  with its accuracy circle and centres on it.
- The library: saved places (tap to open, trash to remove) and GPX tracks (import a `.gpx` file with the system picker,
  open one to see its line, statistics and elevation profile, delete). Both lists are cached in the app's private cache
  directory and shown when the server cannot be reached.

## The live map

- **Tiles.** Vector tiles (OpenMapTiles schema) come from OpenFreeMap, free and without a key. They are decoded by
  `kubuno_maps_core::mvt` and drawn by `kubuno_maps_core::style::paint_tile` (the Kubuno theme) onto a tiny-skia canvas
  (`src/raster.rs`); the same engine as the desktop map. The data credit (OpenFreeMap, OpenMapTiles, OpenStreetMap) is
  drawn over the map at all times.
- **Cells.** The map is a grid of Web Mercator cells, 256 to 512 design pixels wide. Each cell is rasterised once, at
  the device's pixel size, into a bitmap; panning and pinching only move and scale bitmaps, so gestures stay smooth.
  Downloading, decoding and rasterising run on background threads and wake the UI when something is ready.
- **Caches.** Rasterised cells (96 MB) and decoded tiles (160) in memory; the raw tiles in the app's cache directory
  (`storage::AppDir::cache()`, under `maps/tiles/`, 160 MB, the oldest are pruned at start-up, a tile older than a week
  is fetched again and the old copy is used when the network is down). A tile that cannot be fetched is replaced by the
  nearest coarser one (up to three zoom levels), and while a cell is loading the map shows coarser or finer cells.
- **Zoom.** 2 to 17. The vector tiles stop at zoom 14: deeper views enlarge a part of a zoom-14 tile.
- **Tests and screenshots** never call a tile server: the store takes a provider (`tiles::TileProvider`), and the tests
  and the `preview` feature plug in a fixture tile of Paris.

## Device location

Built on `kubuno_mobile_platform::location` (core tag `mobile-v0.1.4-alpha`).

- **Permission.** Never asked at launch: the first tap on the locate button shows the system prompt (fine and coarse
  together; approximate only is accepted). A refusal, a location service switched off and a missing fix each show a
  clear French line under the map instead of failing silently. The button is hidden on a device that cannot locate itself.
- **Blue dot.** The latest fix is drawn on every map screen with its accuracy circle. After the first fix a passive,
  balanced-accuracy watch keeps it current while the app browses; it is replaced by the high-accuracy guidance watch
  during a navigation and resumes afterwards. There is no follow mode while browsing: the button centres once, and the
  map follows the user only during a navigation.
- **Directions.** The start point is "Ma position" when the position is known or can be found (an already granted
  permission is enough; the prompt is only ever shown by the locate button and by starting a navigation). Otherwise it
  is the map centre ("Centre de la carte"), with the reason on screen. The swap button ends the trip at the user.
- **Explore chips.** "Autour de vous" around the position when it is available, else around the map centre.
- **Navigation.** A high-accuracy watch feeds `src/guidance.rs`, which matches each fix to the route polyline, shows the
  next manoeuvre and its distance, the time and distance left, detects the arrival (within 25 m of the end) and the
  departure from the route (more than 30 m plus the fix accuracy, on two consecutive fixes). An off-route user gets a new
  route from their position to the same destination through the same `POST /routes` call as the directions (at most one
  every 10 s). The watch is dropped when the navigation ends, on arrival and when signing out. Without a position
  source (no location service, permission refused) the old simulated walk through the steps runs, with a line saying so.
- **Limits.** Foreground only (no background tracking, no screen-on handling); no voice guidance; the map does not
  rotate with the heading; guidance matches the polyline and does not re-order steps, so a route that doubles back on
  itself within 600 m can mismatch for a moment.
- **Platform setup.** Android declares `ACCESS_FINE_LOCATION` and `ACCESS_COARSE_LOCATION` in the Android crate's
  cargo-apk metadata and needs the Java glue (`KubunoLocation`, built by `mobile/android/build-apk.sh`). iOS needs
  `NSLocationWhenInUseUsageDescription` in the `Info.plist` of the app bundle that is assembled on a Mac, for example
  "Kubuno Maps uses your position to show where you are, to start directions from it and to guide you."

## Not here yet


- **Satellite and Relief base maps.** They are raster sources of third parties, not provided by the Maps server; the layers
  panel shows them as unavailable.
- Saved routes, collections of places and the sketches of the web app.

## Screenshots without a device

```bash
cargo run -p kubuno-maps-mobile-common --features preview --example render_scenes -- <font.ttf> <out-dir>
```

draws the main screens filled with sample data, including the blue dot, a refused permission, directions from "Ma position" and a live navigation driven by a scripted position (the `preview` feature is never part of the app).

## Android APK with the Java glue

The GPX import (system file picker) and the device position need the shared Java glue; build the APK with the wrapper (JDK 17+,
Android SDK and NDK, `cargo-apk`):

```bash
bash mobile/android/build-apk.sh --target aarch64-linux-android   # [--release]
```
