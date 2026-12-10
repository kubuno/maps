//! The windowed user interface of desktop/common's app ([`UiHost`]): `Application::run(MapsWindow)`, on every
//! operating system.

use kubuno_maps_desktop_common::app::Options;
use kubuno_maps_desktop_common::platform::UiHost;

use crate::MapsWindow;

/// The map window, on every operating system.
#[derive(Debug, Default, Clone, Copy)]
pub struct WindowUi;

impl UiHost for WindowUi {
    fn run(&self, options: &Options) -> i32 {
        match run_window(options.clone()) {
            Ok(()) => 0,
            Err(e) => {
                kubuno_desktop::tracing::error!("[maps] {e:?}");
                1
            }
        }
    }
}

fn run_window(options: Options) -> kubuno_desktop::Result {
    kubuno_desktop::ui::diagnostics::set_display_name("Kubuno Maps");
    // The first accessor call registers the .kbres set, so the view's `{Res app_title}` (the window title) resolves.
    let _ = crate::Resources::app_title();
    kubuno_desktop::resources::set_culture(&options.culture);
    if options.dark {
        kubuno_desktop::Application::set_theme(kubuno_desktop::ui::Theme::dark());
    }
    let window = MapsWindow::new(options);
    kubuno_desktop::Application::run(window)
}
