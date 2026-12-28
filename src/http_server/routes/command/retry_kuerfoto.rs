use crate::live::{LiveBus, Topic};
use std::sync::Arc;

use axum::{Extension, Json};
use serde::Deserialize;
use tracing::{info, instrument, warn};
use utoipa::ToSchema;

use crate::{
    http_server::{ClientError, HttpError, HttpServerOptions, extractor::auth::Granted},
    ids::KuerfotoId,
    kuerfotos::{self, Kuerfoto, SourceKind},
    photos::Photos,
    reloadable_sqlite::ReloadableSqlite,
    roles::permit,
};

#[derive(Debug, Deserialize, ToSchema)]
pub struct RetryKuerfotoBody {
    id: KuerfotoId,
}

#[derive(sqlx::FromRow)]
struct DBKuerfotoSource {
    source_kind: SourceKind,
    source: String,
    photo_source: Option<String>,
    original_file: String,
    resized_file: String,
}

/// Fetches a Kürfoto's photo again, e.g. one that is `unreachable`. On
/// success its files are replaced. On failure the answer says why in `error`;
/// a Kürfoto whose photo the server still has stays `available`.
#[utoipa::path(
    post,
    tags=["command", "photos"],
    path="/retry_kuerfoto",
    request_body=RetryKuerfotoBody,
    responses(
        (status=200, content_type="application/json", body=Kuerfoto),
        (status=401, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(reloadable, photos, options, live))]
pub async fn retry_kuerfoto(
    Extension(live): Extension<LiveBus>,
    Extension(reloadable): Extension<ReloadableSqlite>,
    Extension(photos): Extension<Arc<Photos>>,
    Extension(options): Extension<Arc<HttpServerOptions>>,
    auth: Granted<permit::ManageActPhotos>,
    Json(body): Json<RetryKuerfotoBody>,
) -> Result<Json<Kuerfoto>, HttpError> {
    let db = reloadable.get().await.clone();
    let row: DBKuerfotoSource = sqlx::query_as(
        r#"
        SELECT source_kind, source, photo_source, original_file, resized_file
        FROM kuerfotos WHERE id = ?
        "#,
    )
    .bind(body.id)
    .fetch_optional(&db)
    .await?
    .ok_or(HttpError::NotFound)?;

    // Its own task: a phone that loses the connection doesn't stop the fetch.
    let task = tokio::spawn(async move {
        let fetched = match row.source_kind {
            SourceKind::Url => {
                kuerfotos::fetch_url(&row.source, options.video_downloads.settings.ip_policy).await
            }
            SourceKind::PhotoSource => {
                photos
                    .read_original(&row.source, row.photo_source.as_deref().unwrap_or_default())
                    .await
            }
        };
        let error = match fetched {
            Ok(bytes) => kuerfotos::store(&options.data_path, &row.original_file, bytes)
                .await
                .err(),
            Err(e) => Some(e),
        };
        // Taken anew: a restore may have swapped the database meanwhile.
        let db = reloadable.get().await.clone();
        // A failure never takes `available` back, e.g. from a parallel retry.
        let kuerfoto: Option<Kuerfoto> = sqlx::query_as(
            r#"
        UPDATE kuerfotos
        SET status = CASE WHEN ?1 IS NULL THEN 'available' ELSE status END,
            error = CASE WHEN ?1 IS NULL OR status = 'available' THEN NULL ELSE ?1 END
        WHERE id = ?2
        RETURNING id, act_id, source_kind, status, error, created_at, original_file
        "#,
        )
        .bind(&error)
        .bind(body.id)
        .fetch_optional(&db)
        .await?;
        live.publish(Topic::Timeplan);
        let Some(kuerfoto) = kuerfoto else {
            // Unlinked meanwhile.
            kuerfotos::remove_files(&options.data_path, &row.original_file, &row.resized_file)
                .await;
            return Err(HttpError::NotFound);
        };
        let mut kuerfoto = kuerfoto.checked(&options.data_path);
        match error {
            Some(e) => {
                warn!("Couldn't fetch the Kürfoto {} again: {e}", body.id);
                kuerfoto.error = Some(e);
            }
            None => info!("{} fetched the Kürfoto {} again", auth.name, body.id),
        }
        Ok(Json(kuerfoto))
    });
    task.await.map_err(|_| HttpError::InternalServerError)?
}
