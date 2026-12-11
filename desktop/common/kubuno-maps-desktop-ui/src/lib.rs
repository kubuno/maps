//! Kubuno Maps' window - the portable user interface of the Maps module's desktop app, written like a Windows Forms
//! application, over the portable app of desktop/common (`kubuno-maps-desktop-common`: the launch options, the map
//! view state, the sample data, the tile store) and the shared engine (`kubuno-maps-core`, common/core: the tile
//! math, the geodesic geometry, the basemap/overlay catalogue, the theme palette and the formatters).
//!
//! It holds no operating-system code: the Windows, Linux and macOS entry points all run [`WindowUi`], and the
//! framework puts the window on screen (Win32 + Direct2D on Windows, the platform layer and the CPU renderer
//! elsewhere). The library holds everything the Visual Studio designer links to render the window:
//!
//! - `views/` - the main window [`MapsWindow`] (`maps_window.kbview` + code-behind), which composes the user
//!   controls below around the map surface, and the tests over the views (`view_tests`);
//! - `pages/` - the user controls (`.kbcontrol` + code-behind) the window is made of: the [`SearchToolbar`] (search
//!   field, status read-out, toggles), the [`LayersPanel`] (base maps, overlays, labels) and the [`PlacesPanel`]
//!   (search results and saved places);
//! - `controls/` - the custom-drawn controls: the map surface [`MapCanvas`] (OpenFreeMap tiles), the places list
//!   [`ResultList`] and the [`MapView`] the window and the canvas share (`controls::model`);
//! - `place_kind` - how a place category is shown (list icon, zoom);
//! - `resources/` - the strings (`resources.kbres`, `resources.fr.kbres`).

pub mod controls;
pub mod pages;
pub mod place_kind;
pub mod views;
mod window_ui;

pub use controls::map_canvas::MapCanvas;
pub use controls::result_list::ResultList;
pub use pages::layers_panel::LayersPanel;
pub use pages::places_panel::PlacesPanel;
pub use pages::search_toolbar::SearchToolbar;
pub use views::maps_window::MapsWindow;
pub use window_ui::WindowUi;

// `Resources::app_title()`... - the strings of `resources/resources.kbres` (neutral English) and
// `resources/resources.fr.kbres`, in the current UI culture; `{Res key}` in the view.
kubuno_desktop::resources!(pub Resources, "resources/resources.kbres");
