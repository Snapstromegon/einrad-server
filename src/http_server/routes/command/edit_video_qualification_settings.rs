use std::sync::Arc;

use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use tracing::{info, instrument};
use utoipa::ToSchema;

use crate::{
    http_server::{ClientError, HttpError, HttpServerOptions, extractor::auth::Granted},
    reloadable_sqlite::{ReloadableSqlite, begin_write},
    roles::permit,
    video_qualification::Settings,
};

#[derive(Debug, Deserialize, ToSchema)]
pub struct EditVideoQualificationSettingsBody {
    settings: Settings,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct EditVideoQualificationSettingsResponse {}

/// Saves the competition's video qualification settings: mode, form source,
/// instructions, contacts, recipients, eligible act types and deadline.
/// Every mode but `off` needs a usable form source; nothing falls back to
/// another one. A mode change keeps existing applications and media. Admin.
#[utoipa::path(
    post,
    tags=["command", "video-qualification"],
    path="/edit_video_qualification_settings",
    request_body=EditVideoQualificationSettingsBody,
    responses(
        (status=200, content_type="application/json", body=EditVideoQualificationSettingsResponse),
        (status=400, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db))]
#[axum::debug_handler]
pub async fn edit_video_qualification_settings(
    Extension(db): Extension<ReloadableSqlite>,
    Extension(options): Extension<Arc<HttpServerOptions>>,
    _: Granted<permit::ManageCompetition>,
    Json(body): Json<EditVideoQualificationSettingsBody>,
) -> Result<Json<EditVideoQualificationSettingsResponse>, HttpError> {
    let mut settings = body.settings;
    settings.normalize();
    let db = db.get().await.clone();
    let mut tx = begin_write(&db).await?;
    let has_pdf = sqlx::query_scalar!(
        r#"SELECT form_pdf IS NOT NULL as "present!: bool" FROM video_qualification_settings WHERE id = 1"#
    )
    .fetch_one(&mut *tx)
    .await?;
    let errors = settings.validate(has_pdf);
    if !errors.is_empty() {
        return Err(HttpError::BadRequestMessage(errors.join(" ")));
    }
    let event_recipients = serde_json::to_string(&settings.event_recipients)
        .map_err(|_| HttpError::InternalServerError)?;
    let representative_recipients = serde_json::to_string(&settings.representative_recipients)
        .map_err(|_| HttpError::InternalServerError)?;
    let act_types = serde_json::to_string(&settings.eligible_act_types)
        .map_err(|_| HttpError::InternalServerError)?;
    sqlx::query!(
        "UPDATE video_qualification_settings SET
            mode = ?, form_source = ?, form_url = ?, instructions = ?,
            public_event_contact = ?, public_representative_contact = ?,
            event_recipients = ?, representative_recipients = ?,
            eligible_act_types = ?, deadline = ?
        WHERE id = 1",
        settings.mode,
        settings.form_source,
        settings.form_url,
        settings.instructions,
        settings.public_event_contact,
        settings.public_representative_contact,
        event_recipients,
        representative_recipients,
        act_types,
        settings.deadline,
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    // A mode that downloads may have queued applications waiting.
    options.video_downloads.trigger();
    info!("Video qualification mode is now {:?}", settings.mode);
    Ok(Json(EditVideoQualificationSettingsResponse {}))
}
