//! Code-behind of the user control `PlacesPanel` (`places_panel.kbcontrol`): the list of the places (search results
//! or saved places) with its « Save » and close buttons. It keeps no place data: the window computes the rows and
//! the button's state, and the panel reports what the user does.

use kubuno_desktop::prelude::Shared;
use kubuno_desktop::views::prelude::*;

use crate::controls::result_list::{ItemPickedArgs, ResultListData, ResultRow};

/// The places panel (see the module doc).
#[derive(UserControl, Default)]
#[user_control(view = "places_panel.kbcontrol", default_event = "ItemPicked")]
#[category("Maps")]
pub struct PlacesPanel {
    base: UserControlCore,
    /// The panel's title (« Results », « My places »).
    #[property(bindable)]
    #[category("Appearance")]
    pub title: String,
    /// The « Save » button's text (« Save » / « Saved »).
    #[property(bindable)]
    #[category("Appearance")]
    pub save_text: String,
    /// Whether the « Save » button is shown (only for search results).
    #[property(bindable)]
    #[category("Appearance")]
    pub save_visible: bool,
    /// Whether the « Save » button can be pressed.
    #[property(bindable)]
    #[category("Behavior")]
    pub save_enabled: bool,
    /// The list shown: a header, the rows and the empty-state text.
    #[property(bindable)]
    #[category("Data")]
    pub content: Shared<ResultListData>,
    /// Occurs when a row is clicked: its position among the rows.
    #[event]
    #[category("Action")]
    pub item_picked: Event<ItemPickedArgs>,
    /// Occurs when the « Save » button is pressed.
    #[event]
    #[category("Action")]
    pub save_clicked: Event<EmptyEventArgs>,
    /// Occurs when the close button is pressed.
    #[event]
    #[category("Action")]
    pub close_clicked: Event<EmptyEventArgs>,
}

impl PlacesPanel {
    /// Lists `rows` under `header` (`empty` is shown when there are none), titled `title`.
    pub fn show_rows(&mut self, title: &str, header: String, empty: &str, rows: Vec<ResultRow>) {
        self.title = title.to_string();
        self.content = Shared::from(std::sync::Arc::new(ResultListData::new(header, empty, rows)));
    }

    /// Sets the « Save » button: whether it is shown and pressable, and its text.
    pub fn show_save(&mut self, visible: bool, enabled: bool, text: &str) {
        self.save_visible = visible;
        self.save_enabled = enabled;
        self.save_text = text.to_string();
    }
}

#[kubuno_desktop::views::event_handlers]
impl PlacesPanel {
    fn results_item_picked(&mut self, e: &ItemPickedArgs) {
        self.raise_item_picked(e.clone());
    }

    fn save_click(&mut self) {
        self.raise_save_clicked(EmptyEventArgs);
    }

    fn close_click(&mut self) {
        self.raise_close_clicked(EmptyEventArgs);
    }
}
