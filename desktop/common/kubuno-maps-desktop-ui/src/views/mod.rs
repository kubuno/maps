//! The top-level view of Kubuno Maps: the main window (`maps_window`), which composes the user controls of
//! `pages/` (the search toolbar, the layers panel, the places panel) around the map surface; and the tests over the
//! views and their resources. The server-coupled surfaces (route and sketch panels) are later increments
//! (DESKTOP-CONVERSION.md M3+).

pub mod maps_window;

#[cfg(test)]
mod view_tests;
