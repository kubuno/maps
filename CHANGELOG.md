# Changelog

All notable changes to **kubuno-maps** are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and this
project adheres to [Semantic Versioning](https://semver.org/). Entries are added under
`[Unreleased]` **as the change is made**; `_tools/release.sh` stamps them under the version
number at release time, and CI publishes that section as the GitHub Release notes.

## [Unreleased]

### Changed

- **The 3D solar system view looks more realistic.** Every planet and moon is now lit from the Sun with a soft day/night boundary; the Earth shows city lights only on its night side, a sun glint on the oceans and a thin atmosphere that turns reddish at twilight; Saturn casts its shadow on its rings and the rings on the planet; stars keep a steady size. Atmospheres now scatter sunlight: a blue limb on the Earth that reddens at twilight, a glowing crescent when a planet is seen against the Sun, and Venus wrapped in its cloud deck. The gas giants have no hard edge any more: their limb fades into a thin haze, their bands drift slowly at different speeds, Uranus is a pale, almost featureless disc and Neptune a deep blue one. The Earth, Mars, Venus and Titan atmospheres now use a physically based sky model with multiple scattering: a clear day side under a light haze, a caramel dusty limb on Mars, and Venus seen as a bright, softly shaded cloud-covered disc instead of its bare surface. Bodies passing in front of the Sun now look right: the Sun glare, rays and lens flare are hidden by the planet in front of it instead of being drawn over it and fade with the visible part of the Sun, planets with an atmosphere show a thin bright ring of backlit air, Saturn's rings glow when lit from behind, night sides stay dark, and a moon passing in front of a planet is no longer darkened by that planet's atmosphere.

- **The mobile app's internals are reorganised per screen, with no visible change.** The Android and iOS app code is split into one module per screen (home, search, place card, directions, navigation, library, account), plus the app state, the data publishing and the event routing, and its tests moved with their screens. The app looks and behaves exactly as before.

- **The desktop app's internals are reorganised into separate views, with no visible change.** The Maps window is now composed of reusable parts (the search toolbar, the layers panel and the places panel), each with its own layout and code, around the map; the map drawing and the tile cache code are split into smaller files, and the views are covered by new automated tests. The window looks and behaves exactly as before.

### Fixed

- **Maps now works in a browser with WebGL disabled.** When the browser has WebGL turned off (a privacy setting, a policy, or no graphics acceleration), Maps used to fail to draw its map. It now falls back to a simplified 2D map built on OpenStreetMap raster tiles (the offline tile cache is honoured), with panning, wheel and pinch zoom, double-click zoom, markers, popups, search, routes, sketches, GPX traces and imported layers. Satellite, topographic and the other raster base maps and overlays keep working; 3D terrain, the globe view, hillshade and the solar-system view need WebGL and are unavailable, which a small notice at the bottom of the map explains. Embedded maps (mini map, location picker, map view control, shared sketches) use the same fallback.

## [0.1.12] - 2026-12-11

### Fixed

- **The web frontend builds from a clean checkout again.** `package-lock.json` now lists the view packages (`@kubuno/views`, `@kubuno/views-compiler`, `@kubuno/host-runtime`), so `npm ci` no longer refuses to run, and the module requires `@kubuno/views-compiler` 0.1.7, the first release that lets a view with `x:Props` be used as an element in another view (the place and route panels rely on it).

## [0.1.11] - 2026-12-10

### Added

- **Demo mode** (`KUBUNO_DEMO_MODE=1`, set by the core on a public demo). Maps only talks to the public tile, geocoding, routing and POI providers configured by the administrator, never to an address typed by a user, so nothing is disabled; each user gets, on first access, a "Paris sample" collection with a few saved places. `GET /config` reports `demo`.

### Changed

- Desktop entry points on Linux and macOS: documentation updated, the framework's system services (dialogs, notifications, clipboard) are available from `kubuno-desktop` 0.1.13-alpha.

### Fixed
- `build_kbpkg.sh` no longer fails on Windows (Git Bash) with "Système non pris en charge : Windows_NT": the `OS` environment variable that Windows sets is now recognised (as are MINGW/MSYS/Cygwin `uname` values) and maps to the `windows` target.

## [0.1.10] - 2026-12-10

### Added
- Desktop: **Kubuno Maps opens its real window on Linux and macOS.** The main window, the map surface (OpenFreeMap tiles) and the resources of the Windows app now live in a portable crate (`desktop/common/kubuno-maps-desktop-ui`, listed in `Kubuno.Maps.slnx`) shared by the three entry points, and run on the Kubuno desktop framework's own window host (X11, Wayland, AppKit with the native traffic lights and menu bar named "Kubuno Maps"). `--text` keeps the text interface, which is also shown when no display server is reachable. Linux and macOS read the local time zone. Not available there yet: the system file dialogs and notifications, which arrive with the framework's platform services.

### Changed
- Desktop: build on kubuno-desktop 0.1.11-alpha (on macOS the traffic lights are centred in the title band and the application menu is named after the app). The Windows app's library crate was replaced by `kubuno-maps-desktop-ui`; the Windows executable keeps only its clock and manifest. Behaviour on Windows is unchanged.
- The desktop apps build on the Kubuno desktop framework 0.1.12-alpha: colour emoji on macOS and Linux, and an emoji no longer makes its line taller.
- `DESKTOP-CONVERSION.md` is now a status document for the native apps (Windows desktop and mobile): what is done and what remains.
- Visual Studio web projects (`.esproj`) now reference `Kubuno.Web.Sdk` 1.0.2, the version shipped with the Kubuno Visual Studio extension, which removes the MSB4240 conflicting-version warning when building a solution.
- Rust projects now build with `Kubuno.Rust.Sdk` 1.1.2, which fixes the workspace build arguments being passed to cargo as a single argument.
- Mobile app built on the Kubuno mobile crates 0.1.5-alpha. Navigation and Inbox icons are drawn again.

### Fixed
- Mobile app: the manoeuvre icon of the navigation banner now follows the upcoming manoeuvre (left, right, straight, U-turn, roundabout, arrival) instead of always showing a right-turn arrow, even when the instruction said to turn left.
- Mobile app: the white arrow in the blue circle of a route alternative (and on the « Démarrer » and « Itinéraire » buttons) now shows; it used the renderer's `Navigation` outline, which draws nothing, so the screens use the `Route` and `CornerUpRight` icons instead.
- Mobile app: the underline bar under the active « Lieux » / « Traces » tab of the library now shows; the tab centred its children, which gave the bar no width.
- Desktop: Building a desktop `.rsproj` with MSBuild / Visual Studio on Windows no longer fails with an output filename collision: a `desktop/Directory.Build.props` passes `--exclude` to the workspace-wide cargo build so the Linux and macOS entry points, which share the Windows binary name, are not compiled there.
- Mobile app: the Android build now passes `cargo clippy -D warnings` (a false-positive thread-local lint on the Android target is silenced), and the lock file follows the shared mobile crates.

### Added
- **Mobile app: your position and real navigation.** A "Ma position" button on the map asks for the location permission on the first tap, then shows a blue dot with its accuracy circle and centres the map on it. Directions start from "Ma position" when it is known (otherwise from the map centre, as before) and the swap button ends the trip there. The explore chips search around you. « Démarrer » now follows your real position: it shows the next manoeuvre and its distance, the time and distance left, announces the arrival and, when you leave the route, computes a new one from where you are. A refused permission, a location service switched off or a missing fix show a clear message; without a position source the navigation falls back to the previous simulation, and says so. Android declares the fine and coarse location permissions; iOS needs `NSLocationWhenInUseUsageDescription` (documented in `mobile/README.md`).
- **Mobile app: a live map.** The map is no longer a static snapshot of Paris: it draws the OpenFreeMap vector tiles, styled with the shared engine (`kubuno-maps-core`, the Kubuno theme) and rasterised with tiny-skia at the device's pixel size, with place names placed without overlaps and the data credit always visible. Drag to pan, pinch to zoom (zoom 2 to 17; tiles over-zoom beyond 14). Tiles are fetched in the background, kept in memory (rasterised cells and decoded tiles, both bounded) and in the app's cache directory (bounded, oldest pruned), so visited areas open offline; while a tile is missing the map shows the coarser or finer cells it has. The route, the selected place's pin, the GPX track (now violet, with start and end markers) and the account's saved places are drawn over it; a place, a route or a track brings the camera to it (zoomed in, or framed). The layers panel's « Plan » is the live map; « Satellite » and « Relief » are shown as unavailable, as the Maps server does not provide them to the app.
- **Mobile app: the rest of the Android app's features.** Explore chips (restaurants, cafes, fuel, pharmacies and more) list the
  places of a category nearest first around the map centre; the search screen shows your recent searches (with a button to
  clear them) and they are kept for offline. Holding a finger on the map asks what is there and opens its card. The place
  card can share the place (system share sheet with its name, address and an OpenStreetMap link), copy its coordinates, and
  remove it again once saved. Directions get a working swap button and the chosen travel mode and route are highlighted.
  The library gets its « Traces » tab: import a GPX file with the system picker, open a track to see it on the map with its
  distance, climb, duration and elevation profile, delete it. Saved places can be removed from the library. The saved
  places, tracks and recent searches are cached in the app's private cache directory and shown when the server cannot be
  reached. The home screen no longer shows sample data.
- Mobile app: the Android build wraps the shared Java glue (`mobile/android/build-apk.sh`), needed by the file picker.
- Mobile app: a `preview` feature and a `render_scenes` example draw the main screens with sample data, without a device.
- **Mobile app: real places, directions and saved places, from your Kubuno server.** The Rust mobile app's screens
  are now driven by the live Maps module, replacing the placeholder data. Searching a place returns real geocoding
  results; opening one shows its card with the real name, category and address and drops its pin on the map, centred
  on the place. « Itinéraire » computes the real route through the Maps server (OSRM): the road-following line is
  drawn on the map, with the alternatives, the total time and distance, and the turn-by-turn steps in French, and
  switching between car, bike and foot recomputes it. « Démarrer » runs a turn-by-turn navigation that advances
  through the steps with the remaining time and distance. « Enregistrer » saves a place to your account and the
  library sheet lists your saved places (and says so when there are none). The map still uses the themed basemap
  snapshots; live vector tiles are not here yet. Verified live on Android against a Kubuno server.

### Changed
- Mobile app built on the Kubuno mobile crates 0.1.3-alpha (no behaviour change yet: this app does not use the picker, the camera or notifications).
- Desktop app built on kubuno-desktop 0.1.10-alpha: the ribbon's inline galleries now shrink before groups fold, and colour glyphs are drawn by the shared renderer. The splash screen is centred on the screen.
- Mobile client now depends on core's mobile crates through the published `mobile-v0.1.1-alpha` tag, so the repository builds on its own.
- **Desktop framework updated to `desktop-v0.1.7-alpha`, the portable framework.** No behaviour change for the Maps desktop app. The Linux and macOS stub launchers now build their platform descriptor in one expression (clippy clean).
- **Sketch panel is now a Visual Studio-designable view.** The sketch tools panel (drawing tools, colour palette,
  drawn items, save/share and saved sketches) is now a `.kbcontrol` with a TypeScript code-behind, editable in the
  Visual Studio designer like the other converted Maps screens. Behaviour and translations are unchanged; the
  heavy surfaces (map, 3D cosmos, elevation chart, logo and icons) intentionally stay React.
- **Cosmos view: the celestial bodies are now real asset files.** The 3D models of the Sun, the planets and the
  moons, and their surface maps, were extracted from the code and the runtime CDN into a shared asset catalogue
  (`common/assets/cosmos`): one Wavefront `.obj` model per body (plus a flat ring for Jupiter, Saturn and Uranus),
  its `.mtl` material, and its texture maps (colour, relief, clouds, Saturn's ring) as separate files, with a
  manifest (`cosmos.json`) and a generator for the geometry. The web app now loads the bundled textures instead of a
  third-party CDN at runtime (no external dependency, no CORS), and the solar-system view now builds every body (the
  Sun, the planets and the moons) from the shared sphere model file instead of a geometry rebuilt in code - so the
  same model files are the single source of truth on the web and the native desktop renderer.
- **Desktop: emoji in colour.** Desktop app built on kubuno-desktop 0.1.8-alpha: emoji are drawn in colour.

### Added
- **Desktop app: the live map, drawn natively.** The Windows app now shows the real Kubuno basemap - the same
  OpenFreeMap vector tiles as the web, in the Kubuno map theme - rendered by the app itself through the GPU (Direct2D),
  with no web view: drag to move the map, use the wheel to zoom about the pointer, place names in the interface
  language (never overlapping, never cut at the edge) and the OpenStreetMap / OpenMapTiles / OpenFreeMap attribution
  always visible. Tiles download in the background and are kept in a per-user cache, so a place already visited opens
  instantly, also offline; while a tile loads, a coarser one already cached stands in. The shared engine
  `kubuno-maps-core` gains the vector-tile decoder and the native basemap style used for this (and reusable by the
  mobile app), plus the inverse Web Mercator projection.
- **Desktop app: every basemap of the layers panel.** « Clair » (a pale palette over the same vector tiles), « Relief »
  (OpenTopoMap) and « Satellite » (Esri imagery, with Esri's place names when labels are on) are drawn natively too,
  each with its own attribution. « Hors ligne » shows the vector map from the local cache only - the places already
  visited - and never downloads anything (OpenStreetMap's tile servers are never used).
- **Desktop app: search and saved places.** Typing in the search field searches places (after a short pause, without
  freezing the window) through the Maps server of your account - the same geocoding service and search history as the
  web - preferring the area on screen and naming places in the interface language. A « Mes lieux » panel lists the
  results, each with an icon for its kind; clicking one flies the map there and drops a pin, and « Enregistrer » adds
  it to your saved places (the button reads « Enregistré » for a place already saved). With an empty field the panel
  lists your saved places, which the map marks with dots under the place names. The panel follows the light and dark
  themes; `--sample` searches a small built-in list of real places without any server.
- **Desktop app (started)**: the native Windows / Visual Studio (Rust) desktop client of Maps is bootstrapped, following the method used for Documents and Calendar. A new sans-IO shared engine `kubuno-maps-core` (`common/core`) ports the pure map algorithms from the web - Web Mercator slippy-map tile math, geodesic geometry (distance, polyline length, polygon area, bearing, circle ring, great-circle arc, flight time), the basemap/overlay catalogue, the Kubuno map theme palette and the distance/area/duration formatters - with unit tests. A new `desktop/` Cargo workspace holds the portable app (`kubuno-maps-desktop-common`: launch options, map view state, offline sample data, platform extension points) and the Windows entry point (`kubuno-maps.exe`). The conversion study and milestones, including the map-rendering decision (host MapLibre in a web surface first, converge on MapLibre Native later), are documented in `DESKTOP-CONVERSION.md`. The Windows front end now opens a real framework window (M1 - window shell): the Kubuno shell chrome, a navigation toolbar with the module name and a search field, and a layers panel (base-map choices, overlay switches and a labels switch) wired to the shared `kubuno-maps-core` basemap/overlay catalogue and the map view state - switching a base map or toggling a layer updates the state and repaints the map area, which shows a themed placeholder from the core map palette until the live map surface lands. No user-facing desktop app ships yet.
- **Mobile app: sign in to your Kubuno server.** The first launch shows the shared Kubuno sign-in (server address,
  identifier and password, two-step code when the account has one); the session is then kept in the phone's secret
  store, so the next launch opens the map directly. The library sheet shows the signed-in account (name and server)
  with a Sign out button. The app now has the Internet permission it needs for this.
- **Mobile app: the screens are interactive, and search runs off the UI thread.** The Rust mobile app no longer only
  advances on a tap: tapping the search pill opens the search screen and starts a search, the menu and the map buttons
  open the library and the layers screens, and a back or close returns to the map. The search screen shows « Recherche
  en cours… » at once, then - when the (for now simulated) Maps server call returns on a worker thread - fills with the
  result rows without any further touch, each row a tappable place that returns to the map. Opening the search focuses
  the field and brings up the keyboard: what you type shows in the field (with a caret), and pressing Enter runs the
  search for exactly that text - the loading line and the results echo the query (« Résultats pour « Louvre » »). This
  is the first slice of the app's real behaviour, on the core's new mobile interaction engine (hit-testing, screen
  navigation, data-bound text and lists, typed text fields, and the background-work → UI-thread queue). The full
  `MapsViewModel` logic (account, live geocoding, routing, navigation, library) builds on this.
- **Mobile app**: the Kubuno Maps Android app now lives in this repository under `mobile/` (moved from the `kubuno/mobile` repository with its history). It builds on its own against the shared Kubuno mobile libraries published from the core (`com.kubuno.mobile:*`), and a `mobile-v<version>` tag releases its APK (workflow `mobile.yml`).

### Changed

- **The mobile app moves to Kubuno views (Rust), laid out like the desktop app.** `mobile/` is now a Cargo workspace:
  `common/kubuno-maps-mobile-common` (the app's `.kbview` screens, edited in Visual Studio, and its interactive themed
  map - the `MapView` control with the themed basemap snapshots and the demo route), `android/kubuno-maps-mobile-android`
  (the APK - package `com.kubuno.maps`, launcher icon = the Maps web logo) and `ios/kubuno-maps-mobile-ios`, shown in
  the Visual Studio solution under `Mobile/Common`, `Mobile/Android` and `Mobile/iOS`. The screens and the map used to
  live inside the core's mobile renderer; they are now the module's own, rendered and run by the shared Kubuno mobile
  renderer and Android / iOS shells of the core. The map projects with the module's shared engine, `kubuno-maps-core`,
  which gains the normalised Web Mercator projection (`mercator_x` / `mercator_y`). The previous Kotlin/Jetpack Compose
  app (MapLibre Native) is retired from `mobile/` - it stays in the git history as the functional reference for
  migrating the app's behaviour (search, places, routing, navigation), which is still to come. The `mobile` workflow
  builds the new APK with cargo-apk.
- **The repository is organised by platform.** The server (its sources, migrations, tests and configuration
  example) moves to `server/` and the web frontend to `web/`, with their history. The `.kbpkg` is unchanged
  (same files, same contents); the build script, the CI workflows, the Makefile and the Visual Studio solution
  follow.
- **The whole module is organised like every other Kubuno module** (Drive, Office, Core, per
  `vskubuno/docs/SOLUTION-ALIGNMENT.md`), so one layout is learned once:
  - The Visual Studio solution's folders map 1:1 to the disk folders: the shared engine is the project
    `Kubuno.Maps.Core` under `/Common/`, the desktop projects are split into `/Desktop/Common/`
    (`Kubuno.Maps.Desktop.Common`), `/Desktop/Windows/` (`Kubuno.Maps.Desktop`), `/Desktop/Linux/`
    (`Kubuno.Maps.Desktop.Linux`) and `/Desktop/macOS/` (`Kubuno.Maps.Desktop.Macos`), with `/Server/`, `/Web/`
    and `/Mobile/` as before.
  - The desktop app gains thin **Linux and macOS** entry points (the portable app with the portable platform, no
    OS-specific override yet), joining the Windows front end in the `desktop/` workspace.
  - The Windows app crate is renamed `kubuno-maps` → `kubuno-maps-desktop` so its project name derives from its
    folder (as Drive's `kubuno-drive-desktop`); the binary (`kubuno-maps.exe`), the crate APIs and the npm names
    are unchanged.
  - The web frontend's sources are sorted from a flat `src/` into the standard role folders
    (`views/`, `dialogs/`, `controls/`, `pages/`, `model/`, `services/`, `maps-app/`), identical to Drive's.

## [0.1.9] - 2026-10-05

### Changed

- **Visual Studio solution versioned with the repository** (`Kubuno.Maps.slnx`, generated by vskubuno, the naming of
  every Kubuno repository): the server is the project `Kubuno.Maps.Server`, the frontend `Kubuno.Maps.Web`, in
  the solution folders Server, Libraries and Frontend, with the shared launch profile "Maps (Kubuno Core + browser)".
  The crate and npm names do not change.

### Added

- **Choice of database engine.** Maps now runs on PostgreSQL, MySQL/MariaDB or
  SQLite, selected by the administrator at run time (`[database] engine`) from a
  single build - there is no separate binary per engine, and all three drivers
  ship in the one `.kbpkg`. SQLite makes a self-contained, server-less install
  possible.

### Changed

- **Saved-place and review tags are stored as a portable JSON array.** They were
  held in a PostgreSQL-only array column; the same tags, tag filtering and
  behaviour now work identically on the three engines. Existing PostgreSQL
  instances are converted automatically on upgrade - the column is migrated in
  place and its index rebuilt - so no action is required and no data is lost.

### Security

- **The signed-in user is now taken from the core's signed identity token only.** The module used to trust the
  plain `X-Kubuno-User-Id` / `-Role` / `-Email` headers, so any process able to reach its local port could
  act as any user, administrators included. It now accepts a request only with a valid `X-Kubuno-Auth` token
  signed by the core with this module's own secret, for this module, and not expired (`kubuno-modauth`); the
  plain headers are ignored. With no internal secret configured, every user request is refused. The `/ipc/*` guard now compares `X-Internal-Secret` in constant time and refuses every request when no secret is configured (an empty header used to match an empty secret).

- **The 3D sky view (textures, star catalogue, constellations) no longer relies on the access-token cookie
  the web client used to keep readable by page scripts**: textures load with signed tickets, data files
  with your session. Requires a Kubuno core that issues signed tickets (`POST /api/v1/auth/tickets`) and `@kubuno/sdk` with the signed-URL helpers.
- **Security fixes from the shared database layer (kubuno-db 0.9.0).** The
  database password can no longer appear in a log through the debug output of
  the database settings.

- **GPX import can no longer be stalled or starved by a crafted file.** The XML
  parser used to read uploaded `.gpx` tracks could be pushed into minutes or
  hours of pure CPU work by a single tag carrying a very large number of
  attributes, and into unbounded memory growth by a tag repeating namespace
  declarations. Either one, sent by anyone able to submit a track, could pin a
  worker thread or drive the module into an out-of-memory kill; no request
  timeout could interrupt it. The parser now bounds both.
- **GeoIP database reader updated past an unsound memory-mapping API.** The
  previous library exposed memory-mapped database access as safe even though a
  `.mmdb` modified on disk while in use could corrupt memory. Maps reads the
  database into memory rather than mapping it, so no instance was exposed, but
  the vulnerable code no longer ships at all.
- **Input validation library updated.** The version in use carried
  RUSTSEC-2024-0421 through its domain-name parser, which accepted Punycode
  labels that decode to plain ASCII - a mismatch an attacker can use to make two
  different names look like one.
- **Database driver updated past an unfixable advisory.** The previous line
  pulled in an RSA implementation vulnerable to a timing side-channel
  (RUSTSEC-2023-0071) for which no fix will ever exist. The new line does not
  depend on it at all, and it refuses any SQL string built at run time unless it
  has been audited - every such query here was checked and is now assembled
  at compile time, so none is built at run time at all.

### Fixed

- **Files kept on the server's local storage are found again on Windows and under symlinked storage
  roots** (shared storage layer updated to kubuno-storage 0.1.2).
- **Database migrations keep the same checksum on every OS.** The repository now
  pins line endings to LF (`.gitattributes`), so a checkout on Windows no longer
  turns SQL migrations, scripts, manifests or sources into CRLF. A database
  migrated by a Linux build is therefore no longer refused by a Windows or macOS
  build of the same version because its migration checksums differ.

## [0.1.8] - 2026-09-18

### Security

- **HTTP/2 layer updated to a patched release.** `h2` moves from 0.4.15 to
  0.4.19, closing a denial of service through unbounded empty DATA frames
  (RUSTSEC-2026-0258).
- **Error library updated to a patched release.** `anyhow` moves from 1.0.102
  to 1.0.104, closing an unsoundness in `Error::downcast_mut()`
  (RUSTSEC-2026-0190).
- **TLS library updated to a patched release.** The pinned `rustls` carried
  RUSTSEC-2026-0285 (medium). Every outbound HTTPS connection goes through it.

## [0.1.7] - 2026-09-18

### Fixed

- **A map embedded in a page no longer steals the scroll wheel.** Scrolling
  towards the fields below a map sent the reader into orbit instead: the map
  caught every wheel turn passing over it. The wheel now zooms only once the map
  has been selected - its search field counts as much as the map itself, since
  naming a place and then zooming in on it is one gesture - and otherwise the
  page scrolls as if the map were a picture. The zoom buttons work either way.
  Applies to the location picker and to the small map this module lends to other
  parts of the product.
- **A place is now listed once.** Searching for an address could return the same
  line several times - "Paris, Île-de-France, France métropolitaine, France"
  twice over - because the geocoder answers with map objects, and one place is
  usually several of them: a boundary and a point, each with its own identity
  and the very same name. The list is now keyed on the name that is actually
  read. This applies everywhere the module searches: the route panel, the search
  bar and the location picker.

### Added

- **Pick a position on a map, in forms that belong to other parts of Kubuno.**
  Wherever the instance asks for a latitude and a longitude - the address of a
  building in the admin console, today - this module now offers a map instead of
  two number fields: search for the address, click to drop the pin, drag it to
  adjust. The coordinates stay editable by hand for anyone who already has them,
  and the plain fields come back if this module is removed.

### Changed

- **This module now installs as a Kubuno package (`.kbpkg`) only.** Its system
  packages (Debian/RPM and the Windows and macOS installers) are no longer
  built: the module is distributed as one `.kbpkg` per platform (Linux, Windows,
  macOS) that the Kubuno server installs itself - from the admin console, or
  offline with `kubuno modules:install <file>.kbpkg`.
- **A new look for the default map.** The default basemap now uses the Kubuno
  theme: near-white land, a soft grey urban mask with white streets, warm beige
  industrial and commercial areas, light green vegetation and teal-blue water.
  Motorways are drawn grey-blue, regional roads light grey-blue, and road
  numbers appear in colour-coded shields (red for motorways and national roads,
  yellow for departmental roads, green for European routes). Buildings are flat
  light-grey shapes at every zoom, and place labels are tinted by category
  (green for parks, orange for food, blue for shops and transit, red for
  health). The theme is applied on top of the streamed OpenFreeMap style, so
  the data source, the other basemaps (light, terrain, satellite, offline) and
  the overlays are unchanged.
- **The search bar is now a rounded pill with a directions shortcut.** The
  field sits in a white pill with a soft shadow; a search button and a
  directions button (diamond icon) live inside it. When a place is open, the
  pill shows its name with a clear button instead. Suggestions open attached
  under the pill in the same card, with keyboard navigation (arrow keys,
  Enter, Escape); the part of each name that matches what you typed is shown
  in bold, and places near the current view are listed first.
- **Category chips are now white pills with line icons.** The most useful
  categories come first (restaurants, hotels, things to do, museums, public
  transport, parking, pharmacies, ATMs); chips that do not fit in the row
  fold into a "More" menu. "Things to do" also finds theme parks, zoos and
  aquariums, and "Public transport" also finds subway entrances and stations.
- **The layers control is now a map thumbnail.** The bottom-left button shows
  a preview of the alternative basemap (satellite imagery while the map is
  shown, and vice versa) labelled "Layers", follows the map as you pan, and
  moves out of the way of the place panel.
- **The place panel fills the left side of the map.** It opens as a
  full-height white panel: hero photo under the search pill, larger title, a
  rating line computed from the reviews left on Kubuno, tabs (Overview,
  Reviews, About, and Tickets when the place has a booking link), five round
  actions, an expandable description card and icon-led information rows.


- **The README now opens with the module's logo.** The public README on
  GitHub now shows the module's designer logo (the same PNG shown as the
  browser tab icon and in the applications menu) at the top of the page - the
  repository landing now matches the icon a signed-in user sees inside the
  platform. The image ships in-repo, under `.github/logo.png`, so it renders
  even when the repo is browsed offline.

- **New Maps logo** - a hexagon with a red map pin over a green landscape,
  used as the browser-tab icon and in the applications menu. It is now raster
  (PNG) designer artwork.




### Added

- **Home and Work shortcuts** in the search dropdown, editable inline and
  saved with your account preferences; **recent searches** are listed under
  them, with a link to the full history, and they also match while you type.
- **An "around here" card** under the search dropdown shows the town at the
  centre of the map and the current temperature (from Open-Meteo, cached for
  ten minutes). A traffic line is ready in the card but stays hidden until a
  traffic data source is configured - no invented data.
- **"Send to your phone"** on a place shows a QR code of the place link,
  generated locally without any third-party service.
- **A share menu** on a place offers "Copy link" (with a confirmation
  message) and "Copy place card" for pasting into other modules.
- **A handle on the place panel's edge** collapses the whole left panel off
  the map and brings it back; the save button shows "Saved" when the place is
  already in your saved places.
- **The directions panel was rebuilt.** A travel-mode row (Recommended, Car,
  Public transport, Walking, Bike, Plane), stacked origin and destination
  fields with a connector column and a swap button, suggestions under the
  fields (your location, Home and Work, recent searches) and result cards
  with the mode icon, duration, distance and expected arrival time.
  "Recommended" compares car, bike and walking routes side by side, fastest
  first; each route can be picked from the panel or by clicking its line on
  the map (the chosen one is blue, the others grey). "Plane" draws the
  great-circle line with the straight-line distance and an indicative flight
  time. Public transport is shown but not available yet: Kubuno has no
  timetable source.
- **Up to nine points per route**: add destinations, drag stops to reorder
  them, remove them, or pick any point on the map.
- **Route options**: avoid motorways, tolls or ferries, and distance units
  (kilometres or miles, shared with the settings page). When the routing
  server does not support the requested exclusions, the panel says so and
  recomputes without them instead of pretending.
- **"Leave now", "Leave at…" and "Arrive by…"** show the expected arrival or
  departure time on each result. There is no traffic model, so the route
  itself does not change with the time.
- **Route actions**: send to a phone (QR code), copy link, print. A route link
  reopens the same route when the page loads.

### Fixed

- **The map no longer flickers to black while the window is resized.** During a
  resize the map's drawing surface was reallocated on every observer tick and,
  for one frame, the dark space background behind the globe showed through.
  Resizes are now coalesced to one per frame and the map is redrawn
  synchronously, so no empty frame is ever shown.

- **Selecting a search suggestion is now recorded in the search history.**
  The history was never populated because the map queried the geocoder
  directly; a selection is now recorded server-side as well.
- **Recent searches keep their coordinates.** The history endpoint reported
  them as empty (a numeric column was read with the wrong type), so a recent
  entry could not be reopened in one click. Entries without coordinates are
  now geocoded again on selection.
- **Search suggestions favour places near the current map view** instead of
  listing homonyms from the other side of the world first.
- **Sketch points and labels are drawn again.** The two map layers that show
  sketch points and text labels were declared with a filter the map engine
  rejects, so they were silently dropped (with an error in the browser console)
  every time the basemap loaded. They now render as intended.
- **A withdrawn dependency is no longer used.** A crate deep in the tree
  (`spin` 0.9.8, pulled in through the HTTP stack) was yanked by its authors.
  No vulnerability was announced, but a withdrawn crate has no business in a
  release; the lockfile now takes the version that replaced it.
- **The package could not be built where `zip` is absent.** The Windows job of
  the continuous integration has no `zip`, so the Windows package was simply lost
  the first time it was attempted - a script failure, not a build failure. The
  builder now falls back to 7-Zip, then to PowerShell.
### Added
- **Maps opens straight on the way to a place.** A link of the form `/maps?dest=<address>` opens the route panel with that address already set as the destination, so another part of Kubuno - the "Directions" button of a meeting invitation, for one - can hand over a destination without the reader retyping it.
- **`directionsUrl` service.** Maps now offers other modules a way to build that link. A module that wants to point at a place asks for the service and shows nothing when Maps is not installed, instead of hard-coding a route into it.

- **This module now ships a `.kbpkg`** - the single package format a Kubuno
  server installs by itself, the same file on Linux, Windows and macOS. It
  carries the same binary, interface and manifest as the system packages,
  arranged the way the server expects to find a module on disk, plus a
  `SHA256SUMS` so a copy carried offline can be checked without the catalogue.
  Nothing changes for existing installations: the `.deb`, `.rpm`, `.exe` and
  `.pkg` are still published, and a catalogue that sees both simply prefers the
  new one. It is also the only format the server can unpack without an external
  tool, which is what makes one-click installation possible away from
  Debian-like systems.
### Fixed

- **A built package could be thrown away instead of published.** The job that
  attaches a package to the release waited ten minutes for another workflow to
  create that release, then gave up with "release never appeared - build.yml
  likely failed". The diagnosis was wrong: on a repository whose `.deb` takes
  longer than ten minutes to build, the release simply did not exist yet, and a
  package that had built perfectly was discarded. Four modules reached v0.1.6
  with packages missing for some systems because of it. The job now creates the
  release itself when it is missing, so it no longer depends on another workflow
  finishing first.
### Added

- **Security policy and CI quality gate.** A `SECURITY.md` documents how to
  report vulnerabilities, and a CI workflow enforces `clippy -D warnings`, a
  dependency-vulnerability audit (`cargo audit`) and the frontend typecheck/tests.

## [0.1.6] - 2026-08-19

### Changed

- **Pill-shaped buttons are gone from the interface.** Filter chips, view
  segments, tab selectors and action buttons that were drawn as pills now use the
  same 4 px corner radius as every other button - the shape set them apart for no
  reason other than habit. Round buttons that hold a lone icon, avatars, status
  dots and non-clickable badges keep their shape: a circle around a single glyph
  is not a pill.

- Theme tokens: two colours for navigation labels (`--color-text-nav`,
  `--color-text-nav-active`). Every module carries the same token sheet, so the
  values must match across them - whichever bundle loads last would otherwise
  win. No visible change inside this module.

### Added

- A **mini-panel for the shell's right rail**: your saved places, one click from
  wherever you are.

### Changed

- Default application background token aligned with the core (`--body-bg` `#f8fafd`). Only
  visible when the module runs standalone: inside the shell the active theme sets it.

[Unreleased]: https://github.com/kubuno/maps/compare/v0.1.12...HEAD
[0.1.12]: https://github.com/kubuno/maps/releases/tag/v0.1.12
[0.1.11]: https://github.com/kubuno/maps/releases/tag/v0.1.11
[0.1.10]: https://github.com/kubuno/maps/releases/tag/v0.1.10
[0.1.9]: https://github.com/kubuno/maps/releases/tag/v0.1.9
[0.1.8]: https://github.com/kubuno/maps/releases/tag/v0.1.8
[0.1.7]: https://github.com/kubuno/maps/releases/tag/v0.1.7
[0.1.6]: https://github.com/kubuno/maps/releases/tag/v0.1.6
