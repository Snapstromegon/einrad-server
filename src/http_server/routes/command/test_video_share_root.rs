use std::sync::Arc;

use axum::{Extension, Json};
use serde::Serialize;
use tracing::instrument;
use utoipa::ToSchema;

use crate::{
    http_server::{
        ClientError, HttpError, HttpServerOptions,
        extractor::auth::Granted,
        routes::command::save_video_share_root::{
            SaveVideoShareRootBody, ShareRootInput, password_again,
        },
    },
    reloadable_sqlite::ReloadableSqlite,
    roles::permit,
    video_download::{DownloadPlan, Fetcher, Profile, ShareRoot},
};

/// The outcome of a connection test: the number of entries found, or why the
/// connection failed (German, never with a URL, token or password).
#[derive(Debug, Serialize, ToSchema)]
pub struct TestConnectionResponse {
    entries: Option<usize>,
    error: Option<String>,
}

/// Lists the folder of `plan` under the same safety rules as a download.
pub(super) async fn test_connection(
    options: &HttpServerOptions,
    plan: DownloadPlan,
) -> Result<TestConnectionResponse, HttpError> {
    let fetcher = Fetcher::new(options.video_downloads.settings.ip_policy)
        .map_err(|_| HttpError::InternalServerError)?;
    Ok(match fetcher.list(&plan).await {
        Ok(entries) => TestConnectionResponse {
            entries: Some(entries),
            error: None,
        },
        Err(error) => TestConnectionResponse {
            entries: None,
            error: Some(error.connection_message()),
        },
    })
}

/// Tests the share root form's current, unsaved values: lists the share's top
/// level (or the mapped profile's folder) over WebDAV. An empty password with
/// an `id` uses the stored one, as saving does. Same rights as
/// `save_video_share_root`.
#[utoipa::path(
    post,
    tags=["command", "video-qualification"],
    path="/test_video_share_root",
    request_body=SaveVideoShareRootBody,
    responses(
        (status=200, content_type="application/json", body=TestConnectionResponse),
        (status=400, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db, options, body))]
pub async fn test_video_share_root(
    Extension(db): Extension<ReloadableSqlite>,
    Extension(options): Extension<Arc<HttpServerOptions>>,
    granted: Granted<permit::ManageCompetition>,
    Json(body): Json<SaveVideoShareRootBody>,
) -> Result<Json<TestConnectionResponse>, HttpError> {
    body.scope.ensure_may_edit(&granted)?;
    let ShareRootInput {
        instance_url,
        token,
        folder,
        password,
    } = body.validate()?;
    let db = db.get().await.clone();
    let password = match (password, body.id, body.clear_password) {
        (Some(typed), _, _) => Some(typed),
        (None, Some(id), false) => {
            let stored = sqlx::query!(
                r#"SELECT password, instance_url <> ? OR share_token <> ? as "moved!: bool"
                FROM video_share_roots WHERE id = ? AND scope = ?"#,
                instance_url,
                token,
                id,
                body.scope
            )
            .fetch_optional(&db)
            .await?
            .ok_or(HttpError::NotFound)?;
            if stored.moved && stored.password.is_some() {
                return Err(password_again());
            }
            stored.password
        }
        (None, _, _) => None,
    };
    let mapped = match (body.profile_id, folder) {
        (Some(profile_id), Some(folder)) => Some((
            sqlx::query!(
                "SELECT instance_url, username, app_password FROM nextcloud_profiles WHERE id = ?",
                profile_id
            )
            .fetch_optional(&db)
            .await?
            .map(|p| Profile {
                instance_url: p.instance_url,
                username: p.username,
                app_password: p.app_password,
            })
            .ok_or_else(|| HttpError::BadRequestMessage("Das Profil gibt es nicht.".into()))?,
            folder,
        )),
        _ => None,
    };
    let root = ShareRoot {
        instance_url,
        token,
        password,
        mapped,
    };
    let plan = root
        .listing_plan()
        .map_err(|e| HttpError::BadRequestMessage(e.into()))?;
    Ok(Json(test_connection(&options, plan).await?))
}
