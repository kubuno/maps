//! Kubuno Maps' window - the portable user interface of the Maps module's desktop app, written like a Windows Forms
//! application, over the portable app of desktop/common (`kubuno-maps-desktop-common`: the launch options, the map
//! view state, the sample data, the tile store) and the shared engine (`kubuno-maps-core`, common/core: the tile
//! math, the geodesic geometry, the basemap/overlay catalogue, the theme palette and the formatters).
//!
//! It holds no operating-system code: the Windows, Linux and macOS entry points all run [`WindowUi`], and the
//! framework puts the window on screen (Win32 + Direct2D on Windows, the platform layer and the CPU renderer
//! elsewhere). The library holds everything the Visual Studio designer links to render the window:
//!
//! - `views/` - the main window [`MapsWindow`] with its navigation toolbar, its search bar and its layers panel;
//! - `controls/` - the custom-drawn map surface [`MapCanvas`] (OpenFreeMap tiles) and the [`MapView`] it shares with
//!   the window (`controls::model`).

pub mod controls;
pub mod views;
mod window_ui;

pub use controls::map_canvas::MapCanvas;
pub use views::maps_window::MapsWindow;
pub use window_ui::WindowUi;

// `Resources::app_title()`... - the strings of `resources/resources.kbres` (neutral English) and
// `resources/resources.fr.kbres`, in the current UI culture; `{Res key}` in the view.
kubuno_desktop::resources!(pub Resources, "resources/resources.kbres");
