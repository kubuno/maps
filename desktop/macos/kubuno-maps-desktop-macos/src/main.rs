//! Kubuno Maps for macOS: the app of desktop/common with the portable platform. macOS overrides nothing yet; a
//! native window and the macOS services join here as implementations of the extension points of
//! `kubuno_maps_desktop_common::platform` (see DESKTOP-CONVERSION.md, "Platform extension points").

use kubuno_maps_desktop_common::{app, platform::Platform};

fn main() {
    let platform = Platform {
        name: "macos",
        ..Platform::default()
    };
    std::process::exit(app::run(platform, &app::TextUi));
}
