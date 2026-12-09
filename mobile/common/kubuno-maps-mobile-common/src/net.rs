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
use serde::{Deserialize, Serialize};
use serde_json::json;

/// The Maps endpoints, under the server base URL (the core proxies the module at `/api/v1/maps/`).
const GEOCODE_SEARCH: &str = "/api/v1/maps/geocode/search";
const GEOCODE_REVERSE: &str = "/api/v1/maps/geocode/reverse";
const ROUTES: &str = "/api/v1/maps/routes";
const PLACES: &str = "/api/v1/maps/places";
const OVERPASS_NEARBY: &str = "/api/v1/maps/overpass/nearby";
const HISTORY: &str = "/api/v1/maps/search/history";
const GPX: &str = "/api/v1/maps/gpx";

/// How many geocoding results to ask for (the Kotlin app's `limit`).
const SEARCH_LIMIT: u32 = 12;
/// How many places one explore chip lists.
const NEARBY_LIMIT: u32 = 60;

// ── View-model records ────────────────────────────────────────────────────────────────────────────────────────────

/// A place the UI shows: a search result, a selected place, or a saved one. The short `name` is what the list rows and
/// the card title show; `detail` is the full address line.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Place {
    /// The server id of a saved place (needed to remove it); `None` for a place that is not saved.
    #[serde(default)]
    pub id: Option<String>,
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
    /// The Lucide icon of the maneuver (see [`maneuver_icon`]), shown in the navigation banner.
    pub icon: &'static str,
    pub distance_m: f64,
    pub lng: f64,
    pub lat: f64,
}

/// One entry of the account's search history: what was typed and, when a result was picked, the place it led to.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub query: String,
    /// The place picked from that search, when the server kept one.
    pub place: Option<Place>,
}

/// A GPX track of the account (a row of the list).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Trace {
    pub id: String,
    pub name: String,
    pub distance_m: f64,
    pub elevation_gain_m: f64,
    pub duration_secs: Option<i64>,
}

/// One point of an opened track.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrackPoint {
    pub lng: f64,
    pub lat: f64,
    /// Elevation in metres, when the file has it.
    pub ele: Option<f64>,
    /// Distance from the start, in metres.
    pub dist: f64,
}

/// An opened track: the resampled points and the statistics the track card shows.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Track {
    pub points: Vec<TrackPoint>,
    pub distance_m: f64,
    pub elevation_gain_m: f64,
    pub elevation_loss_m: f64,
    pub min_ele: Option<f64>,
    pub max_ele: Option<f64>,
    pub duration_secs: Option<i64>,
}

impl Track {
    /// The elevation profile as `(distance, elevation)` pairs (the points that have an elevation).
    pub fn profile(&self) -> Vec<(f64, f64)> {
        self.points.iter().filter_map(|p| p.ele.map(|e| (p.dist, e))).collect()
    }

    /// The geometry to draw on the map, `(lng, lat)` per point.
    pub fn geometry(&self) -> Vec<(f64, f64)> {
        self.points.iter().map(|p| (p.lng, p.lat)).collect()
    }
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
    #[serde(default)]
    id: Option<String>,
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

/// `{ "result": <Nominatim result> }` from `/geocode/reverse`.
#[derive(Deserialize)]
struct ReverseResponse {
    result: Option<GeoResult>,
}

/// `{ "results": [ <POI> ] }` from `/overpass/nearby`.
#[derive(Deserialize)]
struct NearbyResponse {
    #[serde(default)]
    results: Vec<PoiDto>,
}

#[derive(Deserialize)]
struct PoiDto {
    lat: f64,
    lng: f64,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    category: Option<String>,
    #[serde(default)]
    osm_type: Option<String>,
    #[serde(default)]
    osm_id: Option<i64>,
}

/// `{ "history": [ ... ] }` from `/search/history`.
#[derive(Deserialize)]
struct HistoryResponse {
    #[serde(default)]
    history: Vec<HistoryDto>,
}

#[derive(Deserialize)]
struct HistoryDto {
    query: String,
    #[serde(default)]
    result_name: Option<String>,
    #[serde(default)]
    result_lat: Option<f64>,
    #[serde(default)]
    result_lng: Option<f64>,
    #[serde(default)]
    result_osm_type: Option<String>,
    #[serde(default)]
    result_osm_id: Option<i64>,
}

/// `{ "traces": [ ... ] }` from `/gpx`.
#[derive(Deserialize)]
struct TracesResponse {
    #[serde(default)]
    traces: Vec<TraceDto>,
}

#[derive(Deserialize)]
struct TraceDto {
    id: String,
    name: String,
    #[serde(default)]
    distance_meters: Option<f64>,
    #[serde(default)]
    elevation_gain: Option<f64>,
    #[serde(default)]
    duration_secs: Option<i64>,
}

/// `{ "track": { ... } }` from `/gpx/{id}/track`.
#[derive(Deserialize)]
struct TrackResponse {
    track: TrackDto,
}

#[derive(Deserialize, Default)]
struct TrackDto {
    #[serde(default)]
    points: Vec<TrackPointDto>,
    #[serde(default)]
    distance_meters: f64,
    #[serde(default)]
    elevation_gain: f64,
    #[serde(default)]
    elevation_loss: f64,
    #[serde(default)]
    min_elevation: Option<f64>,
    #[serde(default)]
    max_elevation: Option<f64>,
    #[serde(default)]
    duration_secs: Option<i64>,
}

#[derive(Deserialize)]
struct TrackPointDto {
    lat: f64,
    lng: f64,
    #[serde(default)]
    ele: Option<f64>,
    #[serde(default)]
    dist: f64,
}

/// `{ "place": { "id": ... } }` from `POST /places`.
#[derive(Deserialize)]
struct CreatedPlace {
    place: SavedPlaceDto,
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

/// Save a place to the account (`POST /places`, the Kotlin `CreatePlaceBody`); returns the new place's id, which lets
/// the card offer to remove it again.
pub async fn save_place(api: &ApiClient, place: &Place) -> Result<Option<String>, ApiError> {
    let body = json!({
        "name": place.name,
        "category": place.category,
        "address": non_empty(&place.detail),
        "lat": place.lat,
        "lng": place.lng,
        "osm_type": place.osm_type,
        "osm_id": place.osm_id,
    });
    let resp = api.send(ApiRequest::post(PLACES).json(body)).await?;
    Ok(resp.json::<CreatedPlace>().ok().and_then(|c| c.place.id))
}

/// Remove a saved place from the account (`DELETE /places/{id}`).
pub async fn delete_place(api: &ApiClient, id: &str) -> Result<(), ApiError> {
    api.send(ApiRequest::delete(format!("{PLACES}/{id}"))).await?;
    Ok(())
}

/// What is at a point (`GET /geocode/reverse`), for the long press on the map. `None` when nothing is known there.
pub async fn reverse_geocode(api: &ApiClient, lng: f64, lat: f64) -> Result<Option<Place>, ApiError> {
    let resp = api.send(ApiRequest::get(GEOCODE_REVERSE).query("lat", lat).query("lng", lng).query("zoom", 18)).await?;
    let parsed: ReverseResponse = resp.json()?;
    Ok(parsed.result.as_ref().and_then(place_from_geo))
}

/// The places of one category around a point (`GET /overpass/nearby`, the explore chips), nearest first.
pub async fn nearby(api: &ApiClient, center: (f64, f64), radius_m: u32, category: &str) -> Result<Vec<Place>, ApiError> {
    let resp = api
        .send(
            ApiRequest::get(OVERPASS_NEARBY)
                .query("lat", center.1)
                .query("lng", center.0)
                .query("radius", radius_m)
                .query("categories", category)
                .query("limit", NEARBY_LIMIT),
        )
        .await?;
    let parsed: NearbyResponse = resp.json()?;
    let mut places: Vec<Place> = parsed.results.into_iter().map(place_from_poi).collect();
    let from_center = |p: &Place| kubuno_maps_core::geo::haversine([center.0, center.1], [p.lng, p.lat]);
    places.sort_by(|a, b| from_center(a).total_cmp(&from_center(b)));
    Ok(places)
}

/// The account's recent searches (`GET /search/history`), newest first.
pub async fn search_history(api: &ApiClient) -> Result<Vec<HistoryEntry>, ApiError> {
    let resp = api.send(ApiRequest::get(HISTORY)).await?;
    let parsed: HistoryResponse = resp.json()?;
    Ok(parsed.history.into_iter().map(entry_from_dto).collect())
}

/// Forget the account's search history (`DELETE /search/history`).
pub async fn clear_history(api: &ApiClient) -> Result<(), ApiError> {
    api.send(ApiRequest::delete(HISTORY)).await?;
    Ok(())
}

/// The account's GPX tracks (`GET /gpx`).
pub async fn traces(api: &ApiClient) -> Result<Vec<Trace>, ApiError> {
    let resp = api.send(ApiRequest::get(GPX)).await?;
    let parsed: TracesResponse = resp.json()?;
    Ok(parsed.traces.into_iter().map(trace_from_dto).collect())
}

/// Open a track: its resampled points with elevation, and its statistics (`GET /gpx/{id}/track`).
pub async fn track(api: &ApiClient, id: &str) -> Result<Track, ApiError> {
    let resp = api.send(ApiRequest::get(format!("{GPX}/{id}/track"))).await?;
    let parsed: TrackResponse = resp.json()?;
    Ok(track_from_dto(parsed.track))
}

/// Import a GPX file (`POST /gpx`: the raw file is the body, the display name a query parameter).
pub async fn upload_trace(api: &ApiClient, name: &str, bytes: Vec<u8>) -> Result<(), ApiError> {
    api.send(ApiRequest::post(GPX).query("name", name).bytes(bytes, "application/gpx+xml")).await?;
    Ok(())
}

/// Delete a track (`DELETE /gpx/{id}`).
pub async fn delete_trace(api: &ApiClient, id: &str) -> Result<(), ApiError> {
    api.send(ApiRequest::delete(format!("{GPX}/{id}"))).await?;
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
        id: None,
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
        id: p.id,
        name: p.name,
        detail: p.address.unwrap_or_default(),
        lat: p.lat,
        lng: p.lng,
        category: p.category,
        osm_type: p.osm_type,
        osm_id: p.osm_id,
    }
}

/// A POI of the explore chips as a place; an unnamed one is called after its category.
fn place_from_poi(p: PoiDto) -> Place {
    let name = p.name.filter(|n| !n.trim().is_empty()).unwrap_or_else(|| pretty_category(p.category.as_deref()));
    Place {
        id: None,
        name,
        detail: String::new(),
        lat: p.lat,
        lng: p.lng,
        category: p.category,
        osm_type: p.osm_type,
        osm_id: p.osm_id,
    }
}

/// `"fuel_station"` becomes `"Fuel station"`; « Lieu » when there is no category.
pub fn pretty_category(raw: Option<&str>) -> String {
    let text = raw.unwrap_or("").replace('_', " ");
    let mut chars = text.trim().chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => "Lieu".into(),
    }
}

fn entry_from_dto(h: HistoryDto) -> HistoryEntry {
    let place = match (h.result_lat, h.result_lng) {
        (Some(lat), Some(lng)) => Some(Place {
            id: None,
            name: h.result_name.clone().filter(|n| !n.trim().is_empty()).unwrap_or_else(|| h.query.clone()),
            detail: h.result_name.clone().unwrap_or_default(),
            lat,
            lng,
            category: None,
            osm_type: h.result_osm_type,
            osm_id: h.result_osm_id,
        }),
        _ => None,
    };
    HistoryEntry { query: h.query, place }
}

fn trace_from_dto(t: TraceDto) -> Trace {
    Trace {
        id: t.id,
        name: t.name,
        distance_m: t.distance_meters.unwrap_or(0.0),
        elevation_gain_m: t.elevation_gain.unwrap_or(0.0),
        duration_secs: t.duration_secs,
    }
}

fn track_from_dto(t: TrackDto) -> Track {
    Track {
        points: t.points.into_iter().map(|p| TrackPoint { lng: p.lng, lat: p.lat, ele: p.ele, dist: p.dist }).collect(),
        distance_m: t.distance_meters,
        elevation_gain_m: t.elevation_gain,
        elevation_loss_m: t.elevation_loss,
        min_ele: t.min_elevation,
        max_ele: t.max_elevation,
        duration_secs: t.duration_secs,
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
                icon: maneuver_icon(&s.maneuver.kind, s.maneuver.modifier.as_deref()),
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

/// The Lucide icon for an OSRM maneuver: left / right turns (slight and sharp included), U-turn, roundabout,
/// arrival and departure; anything else goes straight ahead.
pub fn maneuver_icon(kind: &str, modifier: Option<&str>) -> &'static str {
    let modifier = modifier.unwrap_or("");
    match kind {
        "arrive" => "Flag",
        "roundabout" | "rotary" | "roundabout turn" | "exit roundabout" | "exit rotary" => "RefreshCw",
        "depart" => "ArrowUp",
        _ if modifier == "uturn" => "Undo2",
        _ if modifier.contains("left") => "CornerUpLeft",
        _ if modifier.contains("right") => "CornerUpRight",
        _ => "ArrowUp",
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
    fn the_maneuver_icon_follows_the_direction() {
        assert_eq!(maneuver_icon("turn", Some("left")), "CornerUpLeft");
        assert_eq!(maneuver_icon("turn", Some("slight left")), "CornerUpLeft");
        assert_eq!(maneuver_icon("end of road", Some("sharp left")), "CornerUpLeft");
        assert_eq!(maneuver_icon("turn", Some("right")), "CornerUpRight");
        assert_eq!(maneuver_icon("fork", Some("slight right")), "CornerUpRight");
        assert_eq!(maneuver_icon("continue", Some("straight")), "ArrowUp");
        assert_eq!(maneuver_icon("new name", None), "ArrowUp");
        assert_eq!(maneuver_icon("continue", Some("uturn")), "Undo2");
        assert_eq!(maneuver_icon("roundabout", Some("right")), "RefreshCw");
        assert_eq!(maneuver_icon("arrive", Some("left")), "Flag");
        assert_eq!(maneuver_icon("depart", Some("left")), "ArrowUp");
    }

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

    #[test]
    fn explore_history_and_tracks_parse() {
        let nearby: NearbyResponse = serde_json::from_str(
            r#"{ "count": 2, "results": [
                { "osm_type": "node", "osm_id": 7, "lat": 48.86, "lng": 2.35, "name": "Chez Paul", "category": "restaurant" },
                { "osm_type": "node", "osm_id": 8, "lat": 48.87, "lng": 2.36, "name": null, "category": "fuel_station" } ] }"#,
        )
        .unwrap();
        let places: Vec<Place> = nearby.results.into_iter().map(place_from_poi).collect();
        assert_eq!(places[0].name, "Chez Paul");
        assert_eq!(places[1].name, "Fuel station", "an unnamed POI is called after its category");

        let history: HistoryResponse = serde_json::from_str(
            r#"{ "history": [
                { "query": "tour eiffel", "result_name": "Tour Eiffel", "result_lat": 48.85, "result_lng": 2.29 },
                { "query": "boulangerie" } ] }"#,
        )
        .unwrap();
        let entries: Vec<HistoryEntry> = history.history.into_iter().map(entry_from_dto).collect();
        assert_eq!(entries[0].place.as_ref().map(|p| p.name.as_str()), Some("Tour Eiffel"));
        assert!(entries[1].place.is_none(), "a query without a picked result has no place");

        let track: TrackResponse = serde_json::from_str(
            r#"{ "track": { "points": [
                { "lat": 45.0, "lng": 6.0, "ele": 1000.0, "dist": 0.0 },
                { "lat": 45.01, "lng": 6.01, "ele": 1100.0, "dist": 1500.0 },
                { "lat": 45.02, "lng": 6.02, "dist": 3000.0 } ],
              "distance_meters": 3000.0, "elevation_gain": 100.0, "elevation_loss": 0.0,
              "min_elevation": 1000.0, "max_elevation": 1100.0, "duration_secs": 3600 } }"#,
        )
        .unwrap();
        let t = track_from_dto(track.track);
        assert_eq!(t.profile(), vec![(0.0, 1000.0), (1500.0, 1100.0)], "points without elevation are skipped");
        assert_eq!(t.geometry().len(), 3);
        assert_eq!(t.duration_secs, Some(3600));
    }

    #[test]
    fn a_created_place_carries_its_id() {
        let c: CreatedPlace = serde_json::from_str(r#"{ "place": { "id": "abc", "name": "X", "lat": 1.0, "lng": 2.0 } }"#).unwrap();
        assert_eq!(c.place.id.as_deref(), Some("abc"));
    }
}
