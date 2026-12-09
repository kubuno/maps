//! Render the main Maps screens, filled with sample data (places, a route, a track), to PNG files - the screenshots of
//! the app without a server, an emulator or a phone.
//!
//! `cargo run -p kubuno-maps-mobile-common --features preview --example render_scenes -- <font.ttf> <out-dir> [prefix]`

use std::path::PathBuf;

use kubuno_maps_mobile_common::{preview, DIRECTIONS, HOME, LAYERS, LIBRARY, NAVIGATION, PLACE, SEARCH, TRACK};
use kubuno_mobile_render::{render_view, FontHandle};

/// The `.kbview` each scene is drawn with.
fn view_of(scene: &str) -> &'static str {
    match scene {
        "search" | "explore" => SEARCH,
        "place" => PLACE,
        "directions" | "directions_here" => DIRECTIONS,
        "navigation" | "navigation_live" => NAVIGATION,
        "library" | "tracks" => LIBRARY,
        "track" => TRACK,
        "layers" => LAYERS,
        _ => HOME,
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let usage = "usage: render_scenes <font.ttf> <out-dir> [prefix]";
    let font_path = args.next().expect(usage);
    let out = PathBuf::from(args.next().expect(usage));
    let prefix = args.next().unwrap_or_else(|| "maps-mobile".into());
    let mut font = FontHandle::from_bytes(std::fs::read(&font_path).expect("read font"));
    let reg = PathBuf::from(&font_path);
    let stem = reg.file_stem().and_then(|s| s.to_str()).unwrap_or("");
    for name in [format!("{stem}bd.ttf"), format!("{stem}-Bold.ttf"), format!("{stem} Bold.ttf")] {
        if let Ok(b) = std::fs::read(reg.with_file_name(name)) {
            font = font.with_bold(b);
            break;
        }
    }
    std::fs::create_dir_all(&out).expect("create out dir");
    for scene in preview::SCENES {
        preview::scene(scene);
        // The map loads its tiles in the background: render until it has them all, then keep that frame.
        let mut last = None;
        preview::settle(|| last = render_view(view_of(scene), 1080, 2340, Some(&font), None));
        let pm = last.expect("render");
        let path = out.join(format!("{prefix}-{scene}.png"));
        pm.save_png(&path).expect("save png");
        println!("{}", path.display());
    }
}
