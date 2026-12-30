//! axum routes, SSE, embedded UI assets.
//!
//! ```text
//! let snapshot = Snapshot::build(&repo, load_graph(&out)?)?;
//! let state = AppState::new(repo, snapshot);
//! let running = bind(ServeConfig::default(), state).await?;
//! println!("{}", running.url);
//! running.serve().await?;
//! ```

mod app;
mod assets;
mod derived;
mod error;
mod git;
pub mod routes;
mod serve;
pub mod source;
mod state;
mod trail_files;
pub mod watch;

pub use app::app;
pub use error::ApiError;
pub use routes::atlas::atlas_of;
pub use routes::trail::{trail_of, trail_with};
pub use serve::{Running, ServeConfig, ServeError, bind, random_token};
pub use state::{AppState, Snapshot, readme};
