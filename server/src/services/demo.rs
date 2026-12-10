//! Demo mode (`KUBUNO_DEMO_MODE=1`, set by the core on a public demo).
//!
//! Maps only talks to fixed public providers (tiles, geocoding, routing, POI)
//! chosen by the administrator, never to a URL typed by a user, so nothing has
//! to be refused here. In the demo, each user gets a small set of fictional
//! saved places and one collection the first time the lists are read.

use uuid::Uuid;

use crate::{
    models::place::{CreateCollectionDto, CreatePlaceDto},
    services::place_service,
    state::AppState,
};

/// One sample place: (name, category, address, lat, lng, icon, note).
type SeedPlace = (&'static str, &'static str, &'static str, f64, f64, &'static str, &'static str);

/// Public landmarks, used as plain coordinates (no external lookup).
const PLACES: &[SeedPlace] = &[
    ("Eiffel Tower", "attraction", "Champ de Mars, Paris", 48.8584, 2.2945, "🗼", "Sample place for the demo."),
    ("Louvre Museum", "museum", "Rue de Rivoli, Paris", 48.8606, 2.3376, "🏛️", "Sample place for the demo."),
    ("Notre-Dame de Paris", "attraction", "Parvis Notre-Dame, Paris", 48.8530, 2.3499, "⛪", "Sample place for the demo."),
    ("Jardin du Luxembourg", "park", "Rue de Médicis, Paris", 48.8462, 2.3372, "🌳", "Sample place for the demo."),
];

/// Seeds the sample collection and places of `user_id` when the user has no
/// place and no collection yet. A no-op outside demo mode. Failures are logged
/// and ignored: sample data must never break the page.
pub async fn ensure_seed(state: &AppState, user_id: Uuid) {
    if !state.settings.demo_mode {
        return;
    }
    if let Err(e) = seed(state, user_id).await {
        tracing::error!(error = %e, user_id = %user_id, "Demo sample places could not be created");
    }
}

/// Serialises seeding so the parallel first requests of a page load do not seed twice.
static SEED_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn seed(state: &AppState, user_id: Uuid) -> crate::errors::Result<()> {
    let _guard = SEED_LOCK.lock().await;
    let places = place_service::list_places(&state.db, user_id, None).await?;
    let collections = place_service::list_collections(&state.db, user_id).await?;
    if !places.is_empty() || !collections.is_empty() {
        return Ok(());
    }
    let collection = place_service::create_collection(
        &state.db,
        user_id,
        &CreateCollectionDto {
            name: "Paris sample".to_string(),
            description: Some("Fictional collection created for the demo.".to_string()),
            icon: Some("🗺️".to_string()),
            color: None,
            is_public: Some(false),
        },
    )
    .await?;
    for (name, category, address, lat, lng, icon, note) in PLACES {
        place_service::create_place(
            &state.db,
            user_id,
            &CreatePlaceDto {
                collection_id: Some(collection.id),
                osm_type: None,
                osm_id: None,
                place_id: None,
                name: (*name).to_string(),
                category: Some((*category).to_string()),
                address: Some((*address).to_string()),
                lat: *lat,
                lng: *lng,
                nominatim_data: None,
                user_note: Some((*note).to_string()),
                user_tags: Some(vec!["demo".to_string()]),
                icon: Some((*icon).to_string()),
            },
        )
        .await?;
    }
    tracing::info!(user_id = %user_id, "Demo sample places created");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_places_are_valid_coordinates() {
        assert!(!PLACES.is_empty());
        for (name, _, _, lat, lng, _, _) in PLACES {
            assert!(!name.is_empty());
            assert!((-90.0..=90.0).contains(lat) && (-180.0..=180.0).contains(lng));
        }
    }
}
