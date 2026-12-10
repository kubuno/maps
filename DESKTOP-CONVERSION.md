# Kubuno Maps - native apps: status

This document tracks the native (non-web) clients of the Maps module: the **Windows desktop app** (`desktop/`) and
the **mobile app** (`mobile/`, Android and iOS). It started as the desktop conversion plan (2026-10-15); the plan
has largely been carried out, so it is now a status document: what exists, what is shared, what remains.

The web app (`web/src/`) remains the source of truth for behaviour. The server (`server/src/`) is unchanged by
this work; the native apps call its `/api/v1/maps/` routes through the signed-in account.

---

## 1. Layout

```
maps/
├── common/core/                             kubuno-maps-core  (sans-IO shared engine)
├── server/                                  the module backend
├── web/                                     the web frontend
├── desktop/
│   ├── Cargo.toml                           the desktop Cargo workspace
│   ├── common/kubuno-maps-desktop-common/   the portable app (OS- and framework-free)
│   ├── common/kubuno-maps-desktop-ui/       the portable window: main window, map surface, resources
│   ├── windows/kubuno-maps-desktop/         the Windows entry point, kubuno-maps.exe
│   ├── linux/kubuno-maps-desktop-linux/     thin entry point (the portable window, or --text)
│   └── macos/kubuno-maps-desktop-macos/     thin entry point (the portable window, or --text)
└── mobile/                                  the Android / iOS app (see mobile/README.md)
```

- The desktop and mobile workspaces are independent of the server workspace. Each project is in
  `Kubuno.Maps.slnx` and builds from Visual Studio (`.rsproj`, built with `Kubuno.Rust.Sdk` 1.1.2).
- The desktop framework comes from `kubuno/core` by git tag (`desktop-v0.1.10-alpha`, see `desktop/Cargo.toml`),
  linked statically. The mobile app depends on core's mobile crates by `mobile-v*` tag.
- The desktop build needs only the repository: `cd desktop; cargo build --release -p kubuno-maps-desktop`.

## 2. Shared engine (`kubuno-maps-core`)

Pure, unit-tested Rust used by the desktop app, the mobile app and (as a library) the web:

- `tiles`: Web Mercator tile maths and the inverse projection.
- `geo`: geodesic geometry (distance, polyline length, polygon area, bearing, circle ring, great-circle arc).
- `basemap`, `theme`, `format`: the basemap and overlay catalogue, the Kubuno map palette, distance / area /
  duration formatters.
- `mvt`: a dependency-free Mapbox Vector Tile decoder.
- `style`: the Kubuno theme applied to the OpenMapTiles layers, drawn on a renderer-agnostic `TileCanvas`.

Not in the core yet (the web keeps them in TypeScript, the mobile app has its own Rust guidance code in
`mobile/common/.../src/guidance.rs`): OSRM route parsing, the navigation projection, the sketch GeoJSON.

## 3. Map rendering decision

The map is **100 % native, with no web view** (decision of 2026-10-15; Tauri, `wry` and `tao` are ruled out).
Both apps draw the same data as the web, the OpenFreeMap vector tiles, decoded by `mvt` and styled by `style`:

- Desktop: rasterised by the GPU through the framework's Direct2D `Graphics`
  (`desktop/windows/.../controls/map_canvas.rs`); download, memory and disk cache in
  `desktop/common/.../tile_store.rs`.
- Mobile: rasterised with tiny-skia into cells at the device's pixel size (`mobile/common/.../src/raster.rs`).

The earlier options (MapLibre Native through FFI, a WebView2 host) are not pursued.

## 4. Status

### Desktop (Windows)

Done:

- Native window with the Kubuno shell chrome, navigation toolbar and search field.
- Live map: vector basemap in the Kubuno theme, drag to pan, wheel zoom about the pointer, place names in the
  interface language without overlap, attribution always shown, background tile download with a per-user cache.
- Basemaps of the layers panel: Clair, Relief (OpenTopoMap), Satellite (Esri), and Hors ligne (cache only, never
  downloads).
- Search through the account's Maps server, search history, saved places list, save / saved state, saved places
  marked on the map. `--sample` runs offline with built-in data.
- Built on kubuno-desktop 0.1.10-alpha: colour emoji, splash screen centred.

Remaining:

- Routing and the route panel (all modes, plane mode), and turn-by-turn navigation.
- Place panel details (reviews, photos), collections, category chips and POI results.
- Sketch and measure tools, GPX import / tracks / elevation, offline "download this area".
- Overlays (cycle, transit, radar), 3D terrain and globe, the cosmos view (planned on `wgpu`, never a web view),
  weather and traffic badges, the settings page.
- Linux and macOS: the real window runs (X11, Wayland, AppKit); the OS services (file dialogs, notifications) are not there yet.
- Packaging and release wiring of the desktop app.

### Mobile (Android, iOS)

Done:

- Live map from OpenFreeMap vector tiles (zoom 2 to 17, over-zoom beyond 14), drag and pinch, in-memory and
  on-disk tile caches, route, pin, GPX track and saved places drawn over it.
- Search with recent searches, explore chips, long-press reverse geocoding, place card (save, share, copy
  coordinates), directions by car, bike and foot with alternatives and turn-by-turn steps.
- Device location: a locate button with blue dot and accuracy circle, directions from "Ma position", and real
  turn-by-turn guidance (next manoeuvre, remaining time and distance, arrival, automatic re-route).
- Library: saved places and GPX tracks (import, statistics, elevation profile), cached for offline.
- Verified on Android against a Kubuno server. iOS has the entry point and the permission documentation but has
  not been built on a device here.

Remaining (also listed in `mobile/README.md`):

- No follow mode outside navigation: the locate button centres once; the map follows the user only while navigating.
- No voice guidance.
- The map does not rotate with the heading.
- A first launch with no network and an empty tile cache shows a blank map (no bundled tiles).
- Satellite and Relief basemaps are shown as unavailable (the server does not provide them to the app).
- Saved routes, collections and the sketches of the web app.
- Foreground location only (no background tracking).

## 5. Where to look

- Web behaviour to port: `web/src/` (`MapsPage.tsx`, `mapsLayers.ts`, `mapsTheme.ts`, `mapOffline.ts`,
  `useNavigation.ts`, `navigation.ts`, `mapSketch.ts`, `routing.ts`, `greatCircle.ts`).
- Server routes: `server/src/router/mod.rs`.
- Mobile details: `mobile/README.md`. Release notes: `CHANGELOG.md`.
