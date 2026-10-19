//! The Maps server calls and the view-model records they produce.
//!
//! Every call goes through the signed-in session's [`ApiClient`] (a fresh access token and one retry on 401 are the
//! client's job), to the Maps module the core proxies under `/api/v1/maps/`. The functions are `async` and pure of UI:
//! an event handler runs one on the background runtime ([`kubuno_mobile_account::spawn`]) and posts the result back to
//! the UI thread with the renderer's `post_ui`. Responses are parsed into the small records the screens bind to
//! ([`Place`], [`RouteOption`], [`NavStep`]); the parsing and the French formatters are unit-tested off-device.
//!
//! Geometry is `(lng, lat)` in degrees, the order OSRM GeoJSON and `kubuno_maps_core` use, so coordinates read one to
//! one against the shared engine and the web.

use kubuno_maps_core::format::{fmt_distance, fmt_duration_short};
use kubuno_mobile_account::{ApiClient, ApiError, ApiRequest};
use serde::Deserialize;
use serde_json::json;

/// The Maps endpoints, under the server base URL (the core proxies the module at `/api/v1/maps/`).
const GEOCODE_SEARCH: &str = "/api/v1/maps/geocode/search";
const ROUTES: &str = "/api/v1/maps/routes";
const PLACES: &str = "/api/v1/maps/places";

/// How many geocoding results to ask for (the Kotlin app's `limit`).
const SEARCH_LIMIT: u32 = 12;

// ── View-model records ────────────────────────────────────────────────────────────────────────────────────────────

/// A place the UI shows: a search result, a selected place, or a saved one. The short `name` is what the list rows and
/// the card title show; `detail` is the full address line.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub name: String,
    pub detail: String,
    pub lat: f64,
    pub lng: f64,
    pub category: Option<String>,
    pub osm_type: Option<String>,
    pub osm_id: Option<i64>,
}

impl Place {
    /// The place as `(lng, lat)`, the order the map projects with.
    pub fn lnglat(&self) -> (f64, f64) {
        (self.lng, self.lat)
    }
}

/// One computed route (an OSRM alternative): its total time and length, the geometry to draw, and the turn-by-turn
/// steps for navigation.
#[derive(Clone, Debug, PartialEq)]
pub struct RouteOption {
    pub duration_secs: f64,
    pub distance_m: f64,
    /// The road-following geometry, `(lng, lat)` per point.
    pub geometry: Vec<(f64, f64)>,
    pub steps: Vec<NavStep>,
}

impl RouteOption {
    /// The duration as the shared formatter writes it (`"14 min"`, `"1 h 05"`).
    pub fn duration_text(&self) -> String {
        fmt_duration_short(self.duration_secs)
    }

    /// The distance as the shared formatter writes it (`"6.2 km"`, `"800 m"`).
    pub fn distance_text(&self) -> String {
        fmt_distance(self.distance_m)
    }
}

/// One turn-by-turn step: the French instruction, the distance to drive it, and where its maneuver happens.
#[derive(Clone, Debug, PartialEq)]
pub struct NavStep {
    pub instruction: String,
    pub distance_m: f64,
    pub lng: f64,
    pub lat: f64,
}

// ── Server DTOs (only the fields the client reads) ───────────────────────────────────────────────────────────────

/// `{ "results": [ <Nominatim result> ] }` from `/geocode/search`.
#[derive(Deserialize)]
struct SearchResponse {
    #[serde(default)]
    results: Vec<GeoResult>,
}

/// A Nominatim result: `lat` / `lon` come as strings (Nominatim's own shape, kept by the module).
#[derive(Deserialize)]
struct GeoResult {
    display_name: String,
    lat: String,
    lon: String,
    #[serde(default)]
    osm_type: Option<String>,
    #[serde(default)]
    osm_id: Option<i64>,
    #[serde(default)]
    category: Option<String>,
    #[serde(default, rename = "type")]
    place_type: Option<String>,
}

/// `{ "routes": [ <OSRM route> ], "mode": "driving" }` from `/routes`.
#[derive(Deserialize)]
struct RouteResponse {
    #[serde(default)]
    routes: Vec<RawRoute>,
}

#[derive(Deserialize)]
struct RawRoute {
    duration: f64,
    distance: f64,
    #[serde(default)]
    geometry: RawGeometry,
    #[serde(default)]
    legs: Vec<RawLeg>,
}

/// A GeoJSON `LineString`: `coordinates` are `[lng, lat]`.
#[derive(Deserialize, Default)]
struct RawGeometry {
    #[serde(default)]
    coordinates: Vec<[f64; 2]>,
}

#[derive(Deserialize, Default)]
struct RawLeg {
    #[serde(default)]
    steps: Vec<RawStep>,
}

#[derive(Deserialize, Default)]
struct RawStep {
    #[serde(default)]
    maneuver: RawManeuver,
    #[serde(default)]
    name: String,
    #[serde(default)]
    distance: f64,
}

#[derive(Deserialize, Default)]
struct RawManeuver {
    #[serde(default, rename = "type")]
    kind: String,
    #[serde(default)]
    modifier: Option<String>,
    /// The maneuver point, `[lng, lat]`.
    #[serde(default)]
    location: Option<[f64; 2]>,
}

/// `{ "places": [ <saved place> ] }` from `/places`.
#[derive(Deserialize)]
struct PlacesResponse {
    #[serde(default)]
    places: Vec<SavedPlaceDto>,
}

#[derive(Deserialize)]
struct SavedPlaceDto {
    name: String,
    #[serde(default)]
    address: Option<String>,
    lat: f64,
    lng: f64,
    #[serde(default)]
    category: Option<String>,
    #[serde(default)]
    osm_type: Option<String>,
    #[serde(default)]
    osm_id: Option<i64>,
}

// ── Calls ─────────────────────────────────────────────────────────────────────────────────────────────────────────

/// Search places by free text (`GET /geocode/search?q=&limit=`). The results are ready to list and to select.
pub async fn geocode_search(api: &ApiClient, query: &str) -> Result<Vec<Place>, ApiError> {
    let resp = api.send(ApiRequest::get(GEOCODE_SEARCH).query("q", query).query("limit", SEARCH_LIMIT)).await?;
    let parsed: SearchResponse = resp.json()?;
    Ok(parsed.results.iter().filter_map(place_from_geo).collect())
}

/// Compute the route(s) between two points (`POST /routes`, alternatives + steps), for the given travel `mode`
/// (`"driving"`, `"cycling"`, `"foot"`). The fastest route is first (OSRM's order).
pub async fn compute_route(
    api: &ApiClient,
    origin: (f64, f64),
    dest: (f64, f64),
    mode: &str,
) -> Result<Vec<RouteOption>, ApiError> {
    let body = json!({
        "waypoints": [
            { "lat": origin.1, "lng": origin.0 },
            { "lat": dest.1, "lng": dest.0 },
        ],
        "mode": mode,
        "alternatives": true,
        "steps": true,
    });
    let resp = api.send(ApiRequest::post(ROUTES).json(body)).await?;
    let parsed: RouteResponse = resp.json()?;
    Ok(parsed.routes.into_iter().map(route_from_raw).collect())
}

/// The account's saved places (`GET /places`).
pub async fn saved_places(api: &ApiClient) -> Result<Vec<Place>, ApiError> {
    let resp = api.send(ApiRequest::get(PLACES)).await?;
    let parsed: PlacesResponse = resp.json()?;
    Ok(parsed.places.into_iter().map(place_from_saved).collect())
}

/// Save a place to the account (`POST /places`). Mirrors the Kotlin `CreatePlaceBody`.
pub async fn save_place(api: &ApiClient, place: &Place) -> Result<(), ApiError> {
    let body = json!({
        "name": place.name,
        "category": place.category,
        "address": non_empty(&place.detail),
        "lat": place.lat,
        "lng": place.lng,
        "osm_type": place.osm_type,
        "osm_id": place.osm_id,
    });
    api.send(ApiRequest::post(PLACES).json(body)).await?;
    Ok(())
}

// ── Parsing / formatting ─────────────────────────────────────────────────────────────────────────────────────────

fn non_empty(s: &str) -> Option<&str> {
    (!s.trim().is_empty()).then_some(s)
}

/// Build a [`Place`] from a geocoding result: the short name is the part before the first comma (the Kotlin
/// `displayName.substringBefore(',')`), the detail is the full display name. `None` when the coordinates do not parse.
fn place_from_geo(g: &GeoResult) -> Option<Place> {
    let lat = g.lat.trim().parse::<f64>().ok()?;
    let lng = g.lon.trim().parse::<f64>().ok()?;
    let name = g.display_name.split(',').next().unwrap_or(&g.display_name).trim().to_string();
    Some(Place {
        name: if name.is_empty() { g.display_name.clone() } else { name },
        detail: g.display_name.clone(),
        lat,
        lng,
        category: g.category.clone().or_else(|| g.place_type.clone()),
        osm_type: g.osm_type.clone(),
        osm_id: g.osm_id,
    })
}

fn place_from_saved(p: SavedPlaceDto) -> Place {
    Place {
        name: p.name,
        detail: p.address.unwrap_or_default(),
        lat: p.lat,
        lng: p.lng,
        category: p.category,
        osm_type: p.osm_type,
        osm_id: p.osm_id,
    }
}

fn route_from_raw(r: RawRoute) -> RouteOption {
    let geometry: Vec<(f64, f64)> = r.geometry.coordinates.iter().map(|c| (c[0], c[1])).collect();
    let steps: Vec<NavStep> = r
        .legs
        .iter()
        .flat_map(|leg| leg.steps.iter())
        .map(|s| {
            let loc = s.maneuver.location.unwrap_or([0.0, 0.0]);
            NavStep {
                instruction: maneuver_text(&s.maneuver.kind, s.maneuver.modifier.as_deref(), &s.name),
                distance_m: s.distance,
                lng: loc[0],
                lat: loc[1],
            }
        })
        .collect();
    RouteOption { duration_secs: r.duration, distance_m: r.distance, geometry, steps }
}

/// The French turn-by-turn instruction for an OSRM maneuver (the Kotlin `maneuverText`): the verb from the maneuver
/// type, the direction from the modifier, and `" sur <road>"` when the step names a road (except on arrival).
pub fn maneuver_text(kind: &str, modifier: Option<&str>, name: &str) -> String {
    let dir = || direction(modifier);
    let base = match kind {
        "depart" => "Départ".to_string(),
        "arrive" => "Arrivée".to_string(),
        "turn" => format!("Tournez {}", dir()),
        "continue" => format!("Continuez {}", dir()),
        "roundabout" | "rotary" => "Au rond-point".to_string(),
        "end of road" => format!("Au bout de la route, tournez {}", dir()),
        "new name" => "Continuez".to_string(),
        "merge" => format!("Rejoignez {}", dir()),
        "fork" => format!("Au croisement, serrez {}", dir()),
        "on ramp" => "Prenez la bretelle".to_string(),
        "off ramp" => "Prenez la sortie".to_string(),
        _ => format!("Continuez {}", dir()),
    };
    let base = base.trim_end().to_string();
    if kind != "arrive" && !name.trim().is_empty() {
        format!("{base} sur {}", name.trim())
    } else {
        base
    }
}

/// The French direction phrase for an OSRM modifier.
fn direction(modifier: Option<&str>) -> &'static str {
    match modifier.unwrap_or("") {
        m if m.contains("left") => "à gauche",
        m if m.contains("right") => "à droite",
        "uturn" => "- demi-tour",
        _ => "tout droit",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_geocoding_result_becomes_a_place_with_a_short_name() {
        let json = r#"{ "results": [
            { "display_name": "Tour Eiffel, Champ de Mars, 75007 Paris, France",
              "lat": "48.8582602", "lon": "2.2944991", "osm_type": "way", "osm_id": 5013364, "type": "attraction" },
            { "display_name": "bad", "lat": "x", "lon": "y" }
        ] }"#;
        let parsed: SearchResponse = serde_json::from_str(json).unwrap();
        let places: Vec<Place> = parsed.results.iter().filter_map(place_from_geo).collect();
        assert_eq!(places.len(), 1, "the result with unparseable coordinates is dropped");
        let p = &places[0];
        assert_eq!(p.name, "Tour Eiffel");
        assert_eq!(p.detail, "Tour Eiffel, Champ de Mars, 75007 Paris, France");
        assert!((p.lat - 48.8582602).abs() < 1e-6 && (p.lng - 2.2944991).abs() < 1e-6);
        assert_eq!(p.osm_type.as_deref(), Some("way"));
        assert_eq!(p.osm_id, Some(5013364));
    }

    #[test]
    fn an_osrm_response_becomes_route_options_with_geometry_and_steps() {
        let json = r#"{ "mode": "driving", "routes": [
            { "duration": 845.2, "distance": 6230.0,
              "geometry": { "type": "LineString", "coordinates": [[2.35,48.85],[2.36,48.86],[2.37,48.87]] },
              "legs": [ { "steps": [
                  { "maneuver": { "type": "depart", "location": [2.35,48.85] }, "name": "Avenue des Arts", "distance": 300.0 },
                  { "maneuver": { "type": "turn", "modifier": "right", "location": [2.36,48.86] }, "name": "Quai de la Rapée", "distance": 1100.0 },
                  { "maneuver": { "type": "arrive", "location": [2.37,48.87] }, "name": "", "distance": 0.0 }
              ] } ] }
        ] }"#;
        let parsed: RouteResponse = serde_json::from_str(json).unwrap();
        let routes: Vec<RouteOption> = parsed.routes.into_iter().map(route_from_raw).collect();
        assert_eq!(routes.len(), 1);
        let r = &routes[0];
        assert_eq!(r.geometry.len(), 3);
        assert_eq!(r.geometry[0], (2.35, 48.85));
        assert_eq!(r.duration_text(), "14 min");
        assert_eq!(r.distance_text(), "6.2 km");
        assert_eq!(r.steps.len(), 3);
        assert_eq!(r.steps[0].instruction, "Départ sur Avenue des Arts");
        assert_eq!(r.steps[1].instruction, "Tournez à droite sur Quai de la Rapée");
        assert_eq!(r.steps[2].instruction, "Arrivée");
    }

    #[test]
    fn maneuver_phrases_follow_the_kotlin_reference() {
        assert_eq!(maneuver_text("depart", None, ""), "Départ");
        assert_eq!(maneuver_text("turn", Some("left"), "Rue du Four"), "Tournez à gauche sur Rue du Four");
        assert_eq!(maneuver_text("turn", Some("slight right"), ""), "Tournez à droite");
        assert_eq!(maneuver_text("continue", Some("straight"), "Rue de Rivoli"), "Continuez tout droit sur Rue de Rivoli");
        assert_eq!(maneuver_text("roundabout", None, "Place de l'Étoile"), "Au rond-point sur Place de l'Étoile");
        assert_eq!(maneuver_text("end of road", Some("left"), "Le Quai"), "Au bout de la route, tournez à gauche sur Le Quai");
        assert_eq!(maneuver_text("arrive", None, "Ignored"), "Arrivée");
    }

    #[test]
    fn saved_places_parse() {
        let json = r#"{ "places": [
            { "name": "Maison", "address": "8 rue des Lilas, 75011 Paris", "lat": 48.86, "lng": 2.37,
              "category": "home", "osm_type": null, "osm_id": null }
        ] }"#;
        let parsed: PlacesResponse = serde_json::from_str(json).unwrap();
        let places: Vec<Place> = parsed.places.into_iter().map(place_from_saved).collect();
        assert_eq!(places.len(), 1);
        assert_eq!(places[0].name, "Maison");
        assert_eq!(places[0].detail, "8 rue des Lilas, 75011 Paris");
    }
}
