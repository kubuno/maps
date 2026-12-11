//! One module per screen of the app, each holding the handlers of its `.kbview` (`../views/<screen>.kbview`):
//! `home` (the map), `search`, `place` (the card), `directions`, `navigation`, `library` (saved places and the tracks
//! tab) and `account` (sign-in, profile, sign-out). The track card's handlers live in [`crate::tracks`].

pub(crate) mod account;
pub(crate) mod directions;
pub(crate) mod home;
pub(crate) mod library;
pub(crate) mod navigation;
pub(crate) mod place;
pub(crate) mod search;
