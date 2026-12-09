# Kubuno Maps - mobile app

The Android and iOS app of Kubuno Maps, written in Rust and laid out like the desktop app (`../desktop`): one Cargo
workspace (`Cargo.toml`), one folder per role.

```
mobile/
├── Cargo.toml                                   the mobile Cargo workspace
├── common/kubuno-maps-mobile-common/            the complete app, portable
│   ├── src/views/*.kbview                       the screens (home, directions, layers, library, navigation,
│   │                                            place, search, track), edited in Visual Studio
│   ├── src/controls/                            the host controls of the renderer: map_view.rs (the interactive
│   │                                            themed map) and elevation.rs (a track's elevation profile)
│   ├── src/net.rs, explore.rs, tracks.rs,       the server calls and the app logic: places, directions, explore
│   │   share.rs, cache.rs                       chips, GPX tracks, sharing, the offline cache
│   ├── src/assets/maps/                         the themed basemap snapshots + the demo route (see its README)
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

- Search a place or an address, with the account's recent searches (kept for offline) and the explore chips
  (restaurants, cafes, fuel, pharmacies... listed nearest first around the map centre).
- Hold a finger on the map to ask what is there (reverse geocoding) and open its card.
- The place card: directions, save to / remove from the account, share (system share sheet: name, address and an
  OpenStreetMap link), copy the coordinates.
- Directions by car, bike or foot with alternatives, the road-following line on the map, the turn-by-turn steps, a swap
  button and a simulated navigation (no GPS source yet, see below).
- The library: saved places (tap to open, trash to remove) and GPX tracks (import a `.gpx` file with the system picker,
  open one to see its line, statistics and elevation profile, delete). Both lists are cached in the app's private cache
  directory and shown when the server cannot be reached.

## Not here yet

- **Live map tiles.** The map is still the themed snapshot of Paris, panned and zoomed within its captured region. The
  shared engine already decodes and styles the vector tiles (`kubuno-maps-core`: `mvt`, `style`); what is missing is the
  tile fetch and a tiny-skia canvas for it. The Satellite and Relief base maps of the layers panel depend on it too.
- **Device location.** The shared mobile platform has no location service, so there is no "my position": directions
  start from where the map was looking, and the navigation advances on a timer. It needs a platform service in the
  core (`kubuno-mobile-platform`), then a locate button and real guidance.
- Saved routes, collections of places and the sketches of the web app.

## Screenshots without a device

```bash
cargo run -p kubuno-maps-mobile-common --features preview --example render_scenes -- <font.ttf> <out-dir>
```

draws the main screens filled with sample data (the `preview` feature is never part of the app).

## Android APK with the file picker

The GPX import uses the system file picker, which needs the shared Java glue; build the APK with the wrapper (JDK 17+,
Android SDK and NDK, `cargo-apk`):

```bash
bash mobile/android/build-apk.sh --target aarch64-linux-android   # [--release]
```
