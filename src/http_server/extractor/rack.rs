//! The guard of the rack's push (ADR 0044).

use std::sync::Arc;

use axum::{
    extract::FromRequestParts,
    http::{StatusCode, header, request::Parts},
};

use crate::http_server::{HttpError, HttpServerOptions};

/// The request carries the rack token this server accepts. It runs before the
/// body is read.
pub struct RackPush;

impl<S: Send + Sync> FromRequestParts<S> for RackPush {
    type Rejection = HttpError;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
        let options = parts
            .extensions
            .get::<Arc<HttpServerOptions>>()
            .ok_or(HttpError::InternalServerError)?;
        parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.strip_prefix("Bearer "))
            .filter(|token| options.rack.accepts_token(token))
            .map(|_| Self)
            .ok_or(HttpError::StatusCode(StatusCode::UNAUTHORIZED))
    }
}
