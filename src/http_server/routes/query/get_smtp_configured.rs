use std::sync::Arc;

use axum::{Extension, Json};
use tracing::instrument;

use crate::{
    http_server::{ClientError, HttpError},
    mailer::MailHandle,
};

#[derive(Debug, serde::Serialize, utoipa::ToSchema)]
pub struct SmtpConfigured {
    /// Whether mails can be sent: SMTP is set by the CLI, the environment or
    /// the config file, or stored in the system settings. Never carries the
    /// settings themselves.
    configured: bool,
}

/// Whether the server can send mails.
#[utoipa::path(
    get,
    tags=["query"],
    path="/get_smtp_configured",
    responses(
        (status=200, content_type="application/json", body=SmtpConfigured),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(mailer))]
pub async fn get_smtp_configured(
    Extension(mailer): Extension<Arc<MailHandle>>,
) -> Result<Json<SmtpConfigured>, HttpError> {
    Ok(Json(SmtpConfigured {
        configured: mailer.effective().await?.is_some(),
    }))
}
