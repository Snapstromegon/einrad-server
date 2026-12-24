use std::{path::PathBuf, sync::Arc};

use axum::{Json, response::IntoResponse};
use serde::Serialize;
use tracing::{error, info};

use crate::{
    jwt::JWTConfig, live::LiveBus, photos::Photos, player::PlayerHub,
    reloadable_sqlite::ReloadableSqlite,
};

pub mod extractor;
pub mod routes;

#[derive(Debug, thiserror::Error)]
pub enum HttpError {
    #[error("Template error: {0}")]
    TemplateError(#[from] askama::Error),
    #[error("Not found")]
    NotFound,
    /// An entity the request names doesn't exist (404), with a German
    /// message for the user.
    #[error("{0}")]
    NotFoundMessage(String),
    /// The caller may not do this (403), with a German message for the user.
    #[error("{0}")]
    ForbiddenMessage(String),
    /// The request is invalid (400), with a German message for the user.
    #[error("{0}")]
    BadRequestMessage(String),
    #[error("Internal server error")]
    InternalServerError,
    #[error("Database error: {0}")]
    DBError(#[from] sqlx::Error),
    #[error("Mail error: {0}")]
    MailError(#[from] crate::mailer::MailError),
    #[error("{0}")]
    MailUnavailable(#[from] crate::mailer::MailUnavailable),
    #[error("{0}")]
    ErrorMessages(String),
    /// The request clashes with the current state (409), with a German
    /// message for the user.
    #[error("{0}")]
    Conflict(String),
    #[error("Invalid credentials")]
    InvalidCredentials,
    #[error("Status code: {0}")]
    StatusCode(axum::http::StatusCode),
}

impl IntoResponse for HttpError {
    fn into_response(self) -> axum::response::Response {
        // The cause stays in the server log (inside the request span, so the
        // line carries the request id); the client only gets a generic body.
        match &self {
            HttpError::TemplateError(e) => error!("Template error: {e:?}"),
            HttpError::DBError(e) => error!("Database error: {e:?}"),
            HttpError::MailError(e) => error!("Mail error: {e:?}"),
            HttpError::MailUnavailable(e) => error!("Mail unavailable: {e}"),
            _ => {}
        }
        ClientError::from(self).into_response()
    }
}

#[derive(Debug, thiserror::Error, Serialize, utoipa::ToSchema)]
#[serde(tag = "type", content = "message")]
pub enum ClientError {
    #[error("Not found")]
    NotFound,
    /// An entity the request names doesn't exist; the message is German.
    #[error("{0}")]
    NotFoundMessage(String),
    /// The caller may not do this; the message is German.
    #[error("{0}")]
    ForbiddenMessage(String),
    /// The request is invalid; the message is German.
    #[error("{0}")]
    BadRequestMessage(String),
    #[error("Internal server error")]
    InternalServerError,
    #[error("Invalid credentials")]
    InvalidCredentials,
    #[error("{0}")]
    Generic(String),
    /// The request clashes with the current state; the message is German.
    #[error("{0}")]
    Conflict(String),
    /// A feature that needs something the server doesn't have set up; the
    /// message is German.
    #[error("{0}")]
    ServiceUnavailable(String),
    #[error("Status code: {0}")]
    StatusCode(u16),
}

impl From<HttpError> for ClientError {
    fn from(e: HttpError) -> Self {
        match e {
            // Internal causes are logged in `HttpError::into_response`, never sent.
            HttpError::TemplateError(_) => ClientError::InternalServerError,
            HttpError::NotFound => ClientError::NotFound,
            HttpError::NotFoundMessage(e) => ClientError::NotFoundMessage(e),
            HttpError::ForbiddenMessage(e) => ClientError::ForbiddenMessage(e),
            HttpError::BadRequestMessage(e) => ClientError::BadRequestMessage(e),
            HttpError::InternalServerError => ClientError::InternalServerError,
            HttpError::DBError(_) => ClientError::InternalServerError,
            HttpError::MailError(_) => ClientError::Generic(
                "Die E-Mail konnte nicht gesendet werden. Bitte später erneut versuchen."
                    .to_string(),
            ),
            // The reason stays in the log; the German messages carry no secrets.
            HttpError::MailUnavailable(crate::mailer::MailUnavailable::NotConfigured) => {
                ClientError::ServiceUnavailable(
                    "Der Mailversand ist nicht eingerichtet.".to_string(),
                )
            }
            HttpError::MailUnavailable(_) => ClientError::Generic(
                "Die E-Mail konnte nicht gesendet werden. Bitte später erneut versuchen."
                    .to_string(),
            ),
            HttpError::ErrorMessages(e) => ClientError::Generic(format!("{e:?}")),
            HttpError::Conflict(e) => ClientError::Conflict(e),
            HttpError::InvalidCredentials => ClientError::InvalidCredentials,
            HttpError::StatusCode(code) => ClientError::StatusCode(code.as_u16()),
        }
    }
}

impl IntoResponse for ClientError {
    fn into_response(self) -> axum::http::Response<axum::body::Body> {
        (
            match &self {
                Self::NotFound | Self::NotFoundMessage(_) => axum::http::StatusCode::NOT_FOUND,
                Self::ForbiddenMessage(_) => axum::http::StatusCode::FORBIDDEN,
                Self::BadRequestMessage(_) => axum::http::StatusCode::BAD_REQUEST,
                Self::InternalServerError => axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                Self::Generic(_) => axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                Self::Conflict(_) => axum::http::StatusCode::CONFLICT,
                Self::ServiceUnavailable(_) => axum::http::StatusCode::SERVICE_UNAVAILABLE,
                Self::InvalidCredentials => axum::http::StatusCode::UNAUTHORIZED,
                Self::StatusCode(code) => axum::http::StatusCode::from_u16(*code).unwrap(),
            },
            Json(self),
        )
            .into_response()
    }
}

#[derive(Clone)]
pub struct HttpServerOptions {
    pub bind_address: String,
    pub base_url: String,
    pub data_path: PathBuf,
    /// Lets a logged-in non-admin reload the database; without one only
    /// admins can.
    pub reload_db_token: Option<String>,
    /// Bearer token for `GET /metrics`; without one the endpoint is off.
    pub metrics_token: Option<String>,
    /// The competition id in the competition file the server started with.
    pub competition_file_id: Option<String>,
    /// The push between the rack in the hall and this server (ADR 0044).
    pub rack: Arc<crate::rack::Rack>,
    /// The video download worker (#414); the system setting `video_downloads`
    /// switches it.
    pub video_downloads: Arc<crate::video_download::VideoDownloads>,
}

impl std::fmt::Debug for HttpServerOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HttpServerOptions")
            .field("bind_address", &self.bind_address)
            .field("base_url", &self.base_url)
            .field("data_path", &self.data_path)
            .field(
                "reload_db_token",
                &crate::redacted::Redacted(&self.reload_db_token),
            )
            .field(
                "metrics_token",
                &crate::redacted::Redacted(&self.metrics_token),
            )
            .field("competition_file_id", &self.competition_file_id)
            .field("rack", &self.rack)
            .field("video_downloads", &self.video_downloads.settings)
            .finish()
    }
}

pub struct HttpServer {
    db: ReloadableSqlite,
    jwt: Arc<JWTConfig>,
    options: Arc<HttpServerOptions>,
    player_hub: Arc<PlayerHub>,
    photos: Arc<Photos>,
    live: LiveBus,
}

impl HttpServer {
    pub fn new(
        options: HttpServerOptions,
        db: ReloadableSqlite,
        jwt: Arc<JWTConfig>,
        player_hub: Arc<PlayerHub>,
        photos: Arc<Photos>,
        live: LiveBus,
    ) -> Self {
        Self {
            db,
            options: Arc::new(options),
            jwt,
            player_hub,
            photos,
            live,
        }
    }

    /// The routes of the normal server, without a listener.
    pub fn router(&self) -> axum::Router {
        routes::get_router(
            self.options.clone(),
            self.db.clone(),
            self.jwt.clone(),
            self.player_hub.clone(),
            self.photos.clone(),
            self.live.clone(),
        )
    }

    pub fn start<F>(&mut self, shutdown_signal: F) -> tokio::task::JoinHandle<()>
    where
        F: std::future::Future<Output = ()> + Send + 'static,
    {
        let app = self.router();
        let address = self.options.bind_address.clone();

        tokio::spawn(async move {
            info!("Starting server on {}", address);
            let listener = tokio::net::TcpListener::bind(address).await.unwrap();
            axum::serve(listener, app)
                .with_graceful_shutdown(shutdown_signal)
                .await
                .unwrap();
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::StatusCode;

    async fn response_parts(error: HttpError) -> (StatusCode, serde_json::Value) {
        let response = error.into_response();
        let status = response.status();
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        (status, serde_json::from_slice(&body).unwrap())
    }

    #[tokio::test]
    async fn not_found_maps_to_404() {
        let (status, body) = response_parts(HttpError::NotFound).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(body, serde_json::json!({ "type": "NotFound" }));
    }

    #[tokio::test]
    async fn invalid_credentials_maps_to_401() {
        let (status, body) = response_parts(HttpError::InvalidCredentials).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(body, serde_json::json!({ "type": "InvalidCredentials" }));
    }

    #[tokio::test]
    async fn internal_server_error_maps_to_500() {
        let (status, body) = response_parts(HttpError::InternalServerError).await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(body, serde_json::json!({ "type": "InternalServerError" }));
    }

    #[tokio::test]
    async fn status_code_is_passed_through() {
        let (status, body) = response_parts(HttpError::StatusCode(StatusCode::FORBIDDEN)).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(
            body,
            serde_json::json!({ "type": "StatusCode", "message": 403 })
        );
    }

    #[tokio::test]
    async fn error_messages_become_generic_500_with_message() {
        let (status, body) =
            response_parts(HttpError::ErrorMessages("Etwas ging schief".into())).await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(body["type"], "Generic");
        assert!(
            body["message"]
                .as_str()
                .unwrap()
                .contains("Etwas ging schief")
        );
    }

    #[tokio::test]
    async fn database_errors_become_plain_500_without_details() {
        let (status, body) = response_parts(HttpError::DBError(sqlx::Error::Protocol(
            "no such column players.secret_col (constraint uq_players_email)".into(),
        )))
        .await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(body, serde_json::json!({ "type": "InternalServerError" }));
    }

    #[tokio::test]
    async fn template_errors_become_plain_500_without_details() {
        let (status, body) = response_parts(HttpError::TemplateError(askama::Error::Custom(
            "secret".into(),
        )))
        .await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(body, serde_json::json!({ "type": "InternalServerError" }));
    }

    #[tokio::test]
    async fn unset_smtp_becomes_503_with_a_german_message() {
        let (status, body) = response_parts(HttpError::MailUnavailable(
            crate::mailer::MailUnavailable::NotConfigured,
        ))
        .await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            body,
            serde_json::json!({
                "type": "ServiceUnavailable",
                "message": "Der Mailversand ist nicht eingerichtet."
            })
        );
    }

    #[tokio::test]
    async fn mail_errors_become_500_with_german_message_without_details() {
        let (status, body) = response_parts(HttpError::MailError(
            crate::mailer::MailError::FromAddress("smtp-secret.internal".into()),
        ))
        .await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(
            body,
            serde_json::json!({
                "type": "Generic",
                "message": "Die E-Mail konnte nicht gesendet werden. Bitte später erneut versuchen."
            })
        );
    }
}
