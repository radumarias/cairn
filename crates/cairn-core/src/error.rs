//! The one error enum, and the form an error takes on the wire.
//!
//! A crate can keep a richer error of its own for its internals. What crosses
//! a crate boundary on the way to the HTTP API is [`Error`].

use serde::{Deserialize, Serialize};

/// The command that installs the local graphify CLI, inside the range Cairn
/// supports. The PyPI name has a double y; the quotes are double so the line
/// pastes into sh, PowerShell and cmd. Its bounds equal `SUPPORTED_RANGE` in
/// `cairn-graph` (a test there keeps them equal).
pub const GRAPHIFY_INSTALL_COMMAND: &str = "uv tool install \"graphifyy>=0.9.128,<0.10\"";

/// The command that moves an older graphify CLI into the supported range. It
/// re-installs with the current range (`--force` replaces the constraint given
/// at install), because `uv tool upgrade` keeps the old constraint and so can
/// never pass a new minimum.
pub const GRAPHIFY_UPGRADE_COMMAND: &str = "uv tool install --force \"graphifyy>=0.9.128,<0.10\"";

/// A `Result` whose error is [`Error`].
pub type Result<T> = std::result::Result<T, Error>;

/// Everything that can go wrong on the way to answering a request.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    /// The local graphify CLI was not found. Cairn does not run without it.
    #[error("the graphify CLI was not found; install it with `{GRAPHIFY_INSTALL_COMMAND}`")]
    EngineMissing,
    /// The local graphify CLI is older than Cairn supports.
    #[error(
        "graphify {found} is too old, Cairn needs {required}; \
         upgrade it with `{GRAPHIFY_UPGRADE_COMMAND}`"
    )]
    EngineTooOld {
        /// The version that was found.
        found: String,
        /// The range of versions Cairn supports.
        required: String,
    },
    /// `graph.json` has a schema version Cairn does not read.
    #[error("graph.json has schema version {found}, Cairn reads version {supported}")]
    GraphSchemaUnsupported {
        /// The schema version in the file.
        found: String,
        /// The schema version Cairn reads.
        supported: String,
    },
    /// `graph.json` or `manifest.json` could not be read as a graph. The text
    /// says why.
    #[error("invalid graph: {0}")]
    InvalidGraph(String),
    /// An id or a file is not known. The text names it.
    #[error("not found: {0}")]
    NotFound(String),
    /// A request parameter or body is missing or malformed. The text says which.
    #[error("invalid request: {0}")]
    InvalidRequest(String),
    /// The request does not carry this run's token, or its `Host` header is
    /// not the server's own.
    #[error("unauthorized")]
    Unauthorized,
    /// Anything else. The text is for the reader.
    #[error("internal error: {0}")]
    Internal(String),
}

impl Error {
    /// The stable code for this error.
    pub fn code(&self) -> ErrorCode {
        match self {
            Self::EngineMissing => ErrorCode::EngineMissing,
            Self::EngineTooOld { .. } => ErrorCode::EngineTooOld,
            Self::GraphSchemaUnsupported { .. } => ErrorCode::GraphSchemaUnsupported,
            Self::InvalidGraph(_) => ErrorCode::InvalidGraph,
            Self::NotFound(_) => ErrorCode::NotFound,
            Self::InvalidRequest(_) => ErrorCode::InvalidRequest,
            Self::Unauthorized => ErrorCode::Unauthorized,
            Self::Internal(_) => ErrorCode::Internal,
        }
    }
}

/// What kind of failure an error is. Stable, and safe for a client to branch on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    /// A parameter or body is missing or malformed.
    InvalidRequest,
    /// The request does not carry this run's token, or its `Host` header is
    /// not the server's own.
    Unauthorized,
    /// The id or file is not known.
    NotFound,
    /// Anything else.
    Internal,
    /// The local graphify CLI was not found.
    EngineMissing,
    /// The local graphify CLI is older than Cairn supports.
    EngineTooOld,
    /// `graph.json` has a schema version Cairn does not read.
    GraphSchemaUnsupported,
    /// `graph.json` or `manifest.json` could not be read as a graph.
    InvalidGraph,
}

impl ErrorCode {
    /// The HTTP status the server answers with for this code.
    pub fn http_status(self) -> u16 {
        match self {
            Self::InvalidRequest => 400,
            Self::Unauthorized => 401,
            Self::NotFound => 404,
            Self::Internal => 500,
            Self::EngineMissing
            | Self::EngineTooOld
            | Self::GraphSchemaUnsupported
            | Self::InvalidGraph => 503,
        }
    }
}

/// The body of every HTTP response that is not a success.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorBody {
    /// What kind of failure this is.
    pub code: ErrorCode,
    /// An explanation for the reader. Not stable; do not parse it.
    pub message: String,
}

/// An error as the body of an HTTP response: its code, and its `Display` text
/// as the message.
impl From<&Error> for ErrorBody {
    fn from(error: &Error) -> Self {
        Self {
            code: error.code(),
            message: error.to_string(),
        }
    }
}
