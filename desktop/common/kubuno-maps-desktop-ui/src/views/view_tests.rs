//! Tests over the views themselves (`maps_window.kbview` and the user controls of `pages/`) and their resources:
//! the window compiles with its parts, every `{Res}` they name exists in both languages, every handler they name
//! exists in the code-behind, and every `{Binding}` of a user control names one of its properties.

use kubuno_desktop::views::ast::{AstNode, Document, Element};
use kubuno_desktop::views::syntax::parse;

const WINDOW: &str = include_str!("maps_window.kbview");
const WINDOW_RS: &str = include_str!("maps_window.rs");
const TOOLBAR: &str = include_str!("../pages/search_toolbar.kbcontrol");
const TOOLBAR_RS: &str = include_str!("../pages/search_toolbar.rs");
const LAYERS: &str = include_str!("../pages/layers_panel.kbcontrol");
const LAYERS_RS: &str = include_str!("../pages/layers_panel.rs");
const PLACES: &str = include_str!("../pages/places_panel.kbcontrol");
const PLACES_RS: &str = include_str!("../pages/places_panel.rs");
const RES_EN: &str = include_str!("../resources/resources.kbres");
const RES_FR: &str = include_str!("../resources/resources.fr.kbres");

/// Every view with the source of its code-behind.
const VIEWS: [(&str, &str, &str); 4] = [
    ("maps_window.kbview", WINDOW, WINDOW_RS),
    ("search_toolbar.kbcontrol", TOOLBAR, TOOLBAR_RS),
    ("layers_panel.kbcontrol", LAYERS, LAYERS_RS),
    ("places_panel.kbcontrol", PLACES, PLACES_RS),
];

fn elements(text: &str) -> Vec<Element> {
    let parsed = parse(text);
    let root = Document::cast(parsed.syntax()).and_then(|d| d.root_element()).expect("a root element");
    root.syntax().descendants().filter_map(Element::cast).collect()
}

fn attrs(e: &Element) -> Vec<(String, String)> {
    e.attributes().filter_map(|a| Some((a.name()?, a.value()?))).collect()
}

fn attr(e: &Element, name: &str) -> Option<String> {
    e.attribute(name).and_then(|a| a.value())
}

/// The resource keys a `.kbres` file defines.
fn resource_keys(text: &str) -> Vec<String> {
    elements(text).iter().filter_map(|e| attr(e, "Name")).collect()
}

/// `SaveVisible` -> `save_visible`.
fn snake(pascal: &str) -> String {
    let mut out = String::new();
    for (i, c) in pascal.chars().enumerate() {
        if c.is_uppercase() && i > 0 {
            out.push('_');
        }
        out.extend(c.to_lowercase());
    }
    out
}

#[test]
fn the_window_view_compiles_with_its_parts() {
    // The window's own controls register when the library is linked (this test binary).
    let _ = (crate::MapCanvas::default(), crate::ResultList::default(), crate::SearchToolbar::default(), crate::LayersPanel::default(), crate::PlacesPanel::default());
    let mut rt = kubuno_desktop::views::runtime::Runtime::new();
    let ok = rt.reload_from_text(WINDOW);
    assert!(ok, "{:#?}", rt.diagnostics());
}

#[test]
fn the_window_is_composed_of_the_parts_around_the_map() {
    let all = elements(WINDOW);
    let names: Vec<String> = all.iter().filter_map(Element::name).collect();
    for part in ["SearchToolbar", "LayersPanel", "PlacesPanel", "MapCanvas"] {
        assert!(names.iter().any(|n| n == part), "the window does not place a `{part}`");
    }
    // The map fills what the docked parts leave.
    let canvas = all.iter().find(|e| e.name().as_deref() == Some("MapCanvas")).expect("a MapCanvas");
    assert_eq!(attr(canvas, "Dock").as_deref(), Some("Fill"));
}

#[test]
fn every_resource_the_views_name_exists_in_both_languages() {
    let (en, fr) = (resource_keys(RES_EN), resource_keys(RES_FR));
    for (file, text, _) in VIEWS {
        for part in text.split("{Res ").skip(1) {
            let key = part.split('}').next().unwrap_or_default().trim();
            assert!(en.iter().any(|k| k == key), "`{key}` of {file} is missing from resources.kbres");
            assert!(fr.iter().any(|k| k == key), "`{key}` of {file} is missing from resources.fr.kbres");
        }
    }
    let mut seen = std::collections::HashSet::new();
    for k in &en {
        assert!(seen.insert(k), "`{k}` is defined twice");
    }
    for k in &en {
        assert!(fr.contains(k), "`{k}` has no French string");
    }
}

#[test]
fn every_handler_a_view_names_exists_in_its_code_behind() {
    for (file, text, code) in VIEWS {
        for e in elements(text) {
            for (name, value) in attrs(&e) {
                // `OnClick="x_click"`, `OnSearchChanged="search_changed"`: a handler attribute names a method.
                if name.starts_with("On") && !value.starts_with('{') {
                    assert!(code.contains(&format!("fn {value}(")), "{file}: `{name}=\"{value}\"` has no `fn {value}` in its code-behind");
                }
            }
        }
    }
}

#[test]
fn every_binding_of_a_user_control_names_one_of_its_properties() {
    for (file, text, code) in [("search_toolbar.kbcontrol", TOOLBAR, TOOLBAR_RS), ("layers_panel.kbcontrol", LAYERS, LAYERS_RS), ("places_panel.kbcontrol", PLACES, PLACES_RS)] {
        let mut bindings = 0;
        for part in text.split("{Binding ").skip(1) {
            let path = part.split([',', '}']).next().unwrap_or_default().trim();
            assert!(code.contains(&format!("pub {}:", snake(path))), "{file}: `{{Binding {path}}}` names no property of its code-behind");
            bindings += 1;
        }
        assert!(bindings > 0, "{file} binds nothing");
    }
}

#[test]
fn the_window_binds_the_events_of_its_parts() {
    // Each part's events the window handles are declared by the part.
    for (event, code) in [("SearchChanged", TOOLBAR_RS), ("PlacesToggled", TOOLBAR_RS), ("LayersToggled", TOOLBAR_RS), ("Changed", LAYERS_RS), ("ItemPicked", PLACES_RS), ("SaveClicked", PLACES_RS), ("CloseClicked", PLACES_RS)] {
        assert!(WINDOW.contains(&format!("On{event}=")), "the window does not handle `{event}`");
        assert!(code.contains(&format!("pub {}: Event<", snake(event))), "no part declares the event `{event}`");
    }
}
