//! Holds `cairn-core`, `api/openapi.yaml` and `fixtures/api/` together.
//!
//! - `spec`: the spec is linted. It is well formed, every reference resolves,
//!   every field is documented, and nothing stable depends on an `x-unstable`
//!   schema.
//! - `types`: every schema example validates against the spec, and the Rust
//!   type that carries the schema serialises to exactly that JSON and agrees
//!   with the schema on which properties can be `null`.
//! - `fixtures`: every file under `fixtures/api/` validates against the spec
//!   and round-trips through its Rust type.
//! - `no_secrets`: no schema and no Rust type has a field for a credential or
//!   for the address of a service.

mod fixtures;
mod no_secrets;
mod spec;
mod support;
mod types;
