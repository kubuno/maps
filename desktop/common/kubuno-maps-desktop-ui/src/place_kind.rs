//! How a place's category (OSM class / type) is shown: its list icon and the zoom the map flies to.

/// The zoom a picked saved place is shown at (a town, a street).
pub const PLACE_ZOOM: f64 = 16.0;
/// The zoom a picked city or administrative area is shown at.
pub const CITY_ZOOM: f64 = 12.0;
/// The zoom a picked village or suburb is shown at.
const VILLAGE_ZOOM: f64 = 14.0;

/// The list icon of a place category (OSM class / type).
pub fn icon_for(category: Option<&str>) -> &'static str {
    match category.unwrap_or("") {
        "city" | "town" | "village" | "hamlet" | "suburb" | "administrative" | "place" | "boundary" => "Building2",
        "museum" | "theatre" | "monument" | "memorial" | "attraction" | "tourism" | "historic" => "Landmark",
        "tower" => "Castle",
        "church" | "cathedral" | "place_of_worship" => "Church",
        "station" | "railway" | "halt" => "TrainFront",
        "park" | "garden" | "forest" | "wood" | "leisure" => "Trees",
        "peak" | "mountain" | "natural" => "Mountain",
        _ => "MapPin",
    }
}

/// The zoom a picked result is shown at: a town whole, anything else up close.
pub fn zoom_for(category: Option<&str>) -> f64 {
    match category.unwrap_or("") {
        "city" | "town" | "administrative" | "boundary" => CITY_ZOOM,
        "village" | "suburb" => VILLAGE_ZOOM,
        _ => PLACE_ZOOM,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn categories_map_to_icons_and_zooms() {
        assert_eq!(icon_for(Some("museum")), "Landmark");
        assert_eq!(icon_for(None), "MapPin");
        assert_eq!(zoom_for(Some("city")), CITY_ZOOM);
        assert_eq!(zoom_for(Some("village")), 14.0);
        assert_eq!(zoom_for(Some("cafe")), PLACE_ZOOM);
        assert_eq!(zoom_for(None), PLACE_ZOOM);
    }
}
