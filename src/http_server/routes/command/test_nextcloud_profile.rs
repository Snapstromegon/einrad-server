use std::sync::Arc;

use axum::{Extension, Json};
use tracing::instrument;

use crate::{
    http_server::{
        ClientError, HttpError, HttpServerOptions,
        extractor::auth::Granted,
        routes::command::{
            save_nextcloud_profile::{ProfileInput, SaveNextcloudProfileBody, password_again},
            test_video_share_root::{TestConnectionResponse, test_connection},
        },
    },
    reloadable_sqlite::ReloadableSqlite,
    roles::permit,
    video_download::Profile,
};

/// Tests the profile form's current, unsaved values: lists the top level of
/// the account's user folder over WebDAV. An empty app password with an `id`
/// uses the stored one, as saving does. Same rights as `save_nextcloud_profile`.
#[utoipa::path(
    post,
    tags=["command", "video-qualification"],
    path="/test_nextcloud_profile",
    request_body=SaveNextcloudProfileBody,
    responses(
        (status=200, content_type="application/json", body=TestConnectionResponse),
        (status=400, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db, options, body))]
pub async fn test_nextcloud_profile(
    Extension(db): Extension<ReloadableSqlite>,
    Extension(options): Extension<Arc<HttpServerOptions>>,
    granted: Granted<permit::ManageCompetition>,
    Json(body): Json<SaveNextcloudProfileBody>,
) -> Result<Json<TestConnectionResponse>, HttpError> {
    body.scope.ensure_may_edit(&granted)?;
    let ProfileInput {
        instance_url,
        username,
        password,
        ..
    } = body.validate()?;
    let app_password = match (password, body.id) {
        (Some(typed), _) => typed,
        (None, Some(id)) => {
            let db = db.get().await.clone();
            let stored = sqlx::query!(
                r#"SELECT app_password, instance_url <> ? OR username <> ? as "moved!: bool"
                FROM nextcloud_profiles WHERE id = ? AND scope = ?"#,
                instance_url,
                username,
                id,
                body.scope
            )
            .fetch_optional(&db)
            .await?
            .ok_or(HttpError::NotFound)?;
            if stored.moved {
                return Err(password_again());
            }
            stored.app_password
        }
        (None, None) => {
            return Err(HttpError::BadRequestMessage(
                "Zum Testen eines neuen Profils braucht es ein App-Passwort.".into(),
            ));
        }
    };
    let plan = Profile {
        instance_url,
        username,
        app_password,
    }
    .listing_plan()
    .map_err(|e| HttpError::BadRequestMessage(e.into()))?;
    Ok(Json(test_connection(&options, plan).await?))
}
