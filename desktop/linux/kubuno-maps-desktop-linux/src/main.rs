//! Kubuno Maps for Linux: the app of desktop/common with the portable platform. Linux overrides nothing yet; a
//! native window and the Linux services join here as implementations of the extension points of
//! `kubuno_maps_desktop_common::platform` (see DESKTOP-CONVERSION.md, "Platform extension points").

use kubuno_maps_desktop_common::{app, platform::Platform};

fn main() {
    let platform = Platform {
        name: "linux",
        ..Platform::default()
    };
    std::process::exit(app::run(platform, &app::TextUi));
}
