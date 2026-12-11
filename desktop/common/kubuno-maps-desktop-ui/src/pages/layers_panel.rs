//! Code-behind of the user control `LayersPanel` (`layers_panel.kbcontrol`) - the web's `MapsLayersPanel`.
//!
//! It turns its buttons and switches into moves of the shared map view the window gives it
//! ([`LayersPanel::set_model`]): choosing a basemap, toggling an overlay or the labels updates the `MapView`, then
//! `Changed` is raised so the window refreshes its status line and the map surface (which reads the same state)
//! repaints.

use kubuno_desktop::views::prelude::*;

use kubuno_maps_core::basemap::{BaseMap, Overlay};

use crate::controls::model::Shared;

/// The layers panel (see the module doc).
#[derive(UserControl, Default)]
#[user_control(view = "layers_panel.kbcontrol", default_event = "Changed")]
#[category("Maps")]
pub struct LayersPanel {
    base: UserControlCore,
    /// The shared map view state the choices are written into.
    model: Option<Shared>,
    /// The « Cycling » overlay switch.
    #[property(bindable, on_change = "cycle_set")]
    #[category("Data")]
    pub cycle: bool,
    /// The « Hillshade » overlay switch.
    #[property(bindable, on_change = "relief_set")]
    #[category("Data")]
    pub relief: bool,
    /// The « 3D terrain » overlay switch.
    #[property(bindable, on_change = "terrain3d_set")]
    #[category("Data")]
    pub terrain3d: bool,
    /// The « Transit » overlay switch.
    #[property(bindable, on_change = "transit_set")]
    #[category("Data")]
    pub transit: bool,
    /// The « Precipitation » overlay switch.
    #[property(bindable, on_change = "precip_set")]
    #[category("Data")]
    pub precip: bool,
    /// The « Labels » switch.
    #[property(bindable, on_change = "labels_set")]
    #[category("Data")]
    pub labels: bool,
    /// Occurs after a choice was written into the shared map view.
    #[event]
    #[category("Action")]
    pub changed: Event<EmptyEventArgs>,
}

impl LayersPanel {
    /// Shares the window's map view state and reflects its current layer selection in the switches.
    pub fn set_model(&mut self, model: Shared) {
        {
            let v = model.borrow();
            self.cycle = v.has_overlay(Overlay::Cycle);
            self.relief = v.has_overlay(Overlay::Relief);
            self.terrain3d = v.has_overlay(Overlay::Terrain3D);
            self.transit = v.has_overlay(Overlay::Transit);
            self.precip = v.has_overlay(Overlay::Precip);
            self.labels = v.labels;
        }
        self.model = Some(model);
    }

    fn set_basemap(&mut self, basemap: BaseMap) {
        let Some(model) = &self.model else { return };
        model.borrow_mut().set_basemap(basemap);
        self.raise_changed(EmptyEventArgs);
    }

    /// Brings the shared state's overlay in line with its switch.
    fn set_overlay(&mut self, overlay: Overlay, on: bool) {
        let Some(model) = &self.model else { return };
        {
            let mut v = model.borrow_mut();
            if v.has_overlay(overlay) == on {
                return;
            }
            v.toggle_overlay(overlay);
        }
        self.raise_changed(EmptyEventArgs);
    }

    fn cycle_set(&mut self) {
        self.set_overlay(Overlay::Cycle, self.cycle);
    }

    fn relief_set(&mut self) {
        self.set_overlay(Overlay::Relief, self.relief);
    }

    fn terrain3d_set(&mut self) {
        self.set_overlay(Overlay::Terrain3D, self.terrain3d);
    }

    fn transit_set(&mut self) {
        self.set_overlay(Overlay::Transit, self.transit);
    }

    fn precip_set(&mut self) {
        self.set_overlay(Overlay::Precip, self.precip);
    }

    fn labels_set(&mut self) {
        let Some(model) = &self.model else { return };
        model.borrow_mut().labels = self.labels;
        self.raise_changed(EmptyEventArgs);
    }
}

#[kubuno_desktop::views::event_handlers]
impl LayersPanel {
    fn basemap_default_click(&mut self) {
        self.set_basemap(BaseMap::Default);
    }

    fn basemap_light_click(&mut self) {
        self.set_basemap(BaseMap::Light);
    }

    fn basemap_terrain_click(&mut self) {
        self.set_basemap(BaseMap::Terrain);
    }

    fn basemap_satellite_click(&mut self) {
        self.set_basemap(BaseMap::Satellite);
    }

    fn basemap_offline_click(&mut self) {
        self.set_basemap(BaseMap::Offline);
    }
}
