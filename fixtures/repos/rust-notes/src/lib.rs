//! A tiny notes service used as a fixture. Request flow:
//! `main` -> `app::handle_request` -> `router::dispatch` -> `handler::create_note`
//! -> `service::NoteService::create` -> `store::MemoryStore::save` (leaf: `validate::check_title`).
pub mod app;
pub mod error;
pub mod handler;
pub mod model;
pub mod router;
pub mod service;
pub mod store;
pub mod validate;
