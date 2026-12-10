//! Kubuno Maps for macOS: the app of desktop/common with the local clock and the real map window
//! (`kubuno-maps-desktop-ui`, run by the framework's portable host: its own title bar, the CPU renderer, the AppKit backend with the native traffic lights and menu bar).
//! `--text` keeps the text user interface (the opening view), which is also what the app shows when no display
//! server is reachable.
//!
//! `kubuno-maps-desktop [--dark] [--culture fr|en] [--sample] [--text]`
//!
//! Not available here yet (they arrive with the platform services, PORTABLE-DESKTOP.md M5): the system file
//! dialogs and the notification balloons.

#[cfg(unix)]
use kubuno_maps_desktop_common::{app, platform::Platform};
#[cfg(unix)]
use kubuno_maps_desktop_ui::WindowUi;

#[cfg(unix)]
fn main() {
    let platform = Platform::unix("macos");
    std::process::exit(app::run(platform, &app::WindowOrText(WindowUi)));
}

/// The workspace is also compiled on Windows (one cargo build of every project); this entry point is not for it.
#[cfg(not(unix))]
fn main() {
    eprintln!("kubuno-maps-desktop is the macos entry point: on Windows run kubuno-maps");
    std::process::exit(2);
}
