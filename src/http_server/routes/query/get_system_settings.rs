use axum::{Extension, Json};
use serde::Serialize;
use tracing::instrument;
use utoipa::ToSchema;

use crate::{
    http_server::{ClientError, HttpError, extractor::auth::Granted},
    reloadable_sqlite::ReloadableSqlite,
    roles::permit,
    system_settings,
};

/// The system settings (ADR 0028) as the System view shows them. Secrets are
/// masked here: only whether they are set leaves the server. A new setting
/// is one more field, built from the same `SystemSettings` field.
#[derive(Debug, Serialize, ToSchema)]
pub struct SystemSettingsView {
    /// Whether the secret that signs the login cookies is set.
    pub jwt_secret_set: bool,
    /// The stored official video form URL; `None` while the default is in use.
    pub official_video_form_url: Option<String>,
    /// The built-in default of the official video form URL.
    pub official_video_form_url_default: &'static str,
}

/// Read the system settings, secrets masked. Systemadmin only.
#[utoipa::path(
    get,
    tags=["query", "admin"],
    path="/get_system_settings",
    responses(
        (status=200, content_type="application/json", body=SystemSettingsView),
        (status=401, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db))]
pub async fn get_system_settings(
    Extension(db): Extension<ReloadableSqlite>,
    _: Granted<permit::ManageSystem>,
) -> Result<Json<SystemSettingsView>, HttpError> {
    let settings = system_settings::get(&*db.get().await).await?;
    Ok(Json(SystemSettingsView {
        jwt_secret_set: settings.jwt_secret.is_some(),
        official_video_form_url: settings.official_video_form_url,
        official_video_form_url_default: system_settings::DEFAULT_OFFICIAL_VIDEO_FORM_URL,
    }))
}
