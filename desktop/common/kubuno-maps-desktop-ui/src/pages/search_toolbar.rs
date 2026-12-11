//! Code-behind of the user control `SearchToolbar` (`search_toolbar.kbcontrol`): the window's top bar. It keeps no
//! map logic: it shows the status line the window gives it and reports what the user does (typing in the search
//! field, pressing a toggle).

use kubuno_desktop::views::prelude::*;

/// The navigation toolbar (see the module doc).
#[derive(UserControl, Default)]
#[user_control(view = "search_toolbar.kbcontrol", default_event = "SearchChanged")]
#[category("Maps")]
pub struct SearchToolbar {
    base: UserControlCore,
    /// The search field's text.
    #[property(bindable)]
    #[category("Data")]
    pub query: String,
    /// The status read-out: the basemap and zoom, or a message (an error, a confirmation).
    #[property(bindable)]
    #[category("Appearance")]
    pub status: String,
    /// Occurs when the search text changes (the new text is `new`).
    #[event]
    #[category("Action")]
    pub search_changed: Event<TextChangedEventArgs>,
    /// Occurs when the « My places » toggle is pressed.
    #[event]
    #[category("Action")]
    pub places_toggled: Event<EmptyEventArgs>,
    /// Occurs when the « Layers » toggle is pressed.
    #[event]
    #[category("Action")]
    pub layers_toggled: Event<EmptyEventArgs>,
}

#[kubuno_desktop::views::event_handlers]
impl SearchToolbar {
    fn search_text_changed(&mut self, e: &TextChangedEventArgs) {
        self.raise_search_changed(e.clone());
    }

    fn places_toggle_click(&mut self) {
        self.raise_places_toggled(EmptyEventArgs);
    }

    fn layers_toggle_click(&mut self) {
        self.raise_layers_toggled(EmptyEventArgs);
    }
}
