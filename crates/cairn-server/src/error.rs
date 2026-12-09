//! How an error becomes an HTTP response: an `ErrorBody` with the status that
//! follows from its code.

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use cairn_core::{Error, ErrorBody};

/// A [`cairn_core::Error`] on its way out as a response.
#[derive(Debug)]
pub struct ApiError(pub Error);

impl From<Error> for ApiError {
    fn from(error: Error) -> Self {
        Self(error)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status = StatusCode::from_u16(self.0.code().http_status())
            .unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        (status, Json(ErrorBody::from(&self.0))).into_response()
    }
}

/// The result of a handler.
pub type ApiResult<T> = Result<Json<T>, ApiError>;

/// The answer to a request whose method the route does not take: status 405
/// with an `ErrorBody` (the contract has no code of its own for it).
pub async fn method_not_allowed() -> Response {
    let body = ErrorBody::from(&Error::InvalidRequest("method not allowed".into()));
    (StatusCode::METHOD_NOT_ALLOWED, Json(body)).into_response()
}
