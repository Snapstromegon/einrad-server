use crate::live::{LiveBus, Topic};
use std::sync::Arc;

use axum::{Extension, Json};
use serde::Deserialize;
use time::OffsetDateTime;
use tracing::{info, instrument, warn};
use url::Url;
use utoipa::ToSchema;

use crate::{
    http_server::{ClientError, HttpError, HttpServerOptions, extractor::auth::Granted},
    ids::{ActId, KuerfotoId},
    kuerfotos::{self, Kuerfoto, SourceKind, Status},
    reloadable_sqlite::ReloadableSqlite,
    roles::permit,
};

#[derive(Debug, Deserialize, ToSchema)]
pub struct LinkKuerfotoUrlBody {
    act_id: ActId,
    /// An http(s) URL of a JPEG, PNG or WebP image.
    url: String,
}

/// Links a photo from a pasted URL to an act (a Kürfoto).
///
/// The server fetches the URL: http(s) only, redirects checked, internal
/// network addresses blocked, at most 25 MB, images only. It keeps the
/// original and a resized copy. If the fetch fails, the Kürfoto stays linked
/// with the status `unreachable` and the reason in `error`, and
/// `retry_kuerfoto` tries again. A URL that isn't an http(s) URL is refused.
#[utoipa::path(
    post,
    tags=["command", "photos"],
    path="/link_kuerfoto_url",
    request_body=LinkKuerfotoUrlBody,
    responses(
        (status=200, content_type="application/json", body=Kuerfoto),
        (status=400, content_type="application/json", body=ClientError),
        (status=401, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
        (status=409, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
// The body stays out of the log: a URL may hold a token.
#[instrument(skip_all)]
pub async fn link_kuerfoto_url(
    Extension(live): Extension<LiveBus>,
    Extension(reloadable): Extension<ReloadableSqlite>,
    Extension(options): Extension<Arc<HttpServerOptions>>,
    auth: Granted<permit::ManageActPhotos>,
    Json(body): Json<LinkKuerfotoUrlBody>,
) -> Result<Json<Kuerfoto>, HttpError> {
    let url = body.url.trim();
    if !Url::parse(url).is_ok_and(|parsed| matches!(parsed.scheme(), "http" | "https")) {
        return Err(HttpError::BadRequestMessage(
            "Die Adresse muss eine http- oder https-Adresse sein.".to_owned(),
        ));
    }
    // The row comes first: it names the files, and a fetch that never ends
    // leaves it behind for a retry.
    let id = KuerfotoId::new();
    let file = id.to_string();
    let db = reloadable.get().await.clone();
    sqlx::query(
        r#"
        INSERT INTO kuerfotos (id, act_id, source_kind, source, photo_source,
            original_file, resized_file, status, error, created_at)
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, 'Noch nicht abgerufen.', ?)
        "#,
    )
    .bind(id)
    .bind(body.act_id)
    .bind(SourceKind::Url)
    .bind(url)
    .bind(None::<&str>)
    .bind(&file)
    .bind(&file)
    .bind(Status::Unreachable)
    .bind(OffsetDateTime::now_utc())
    .execute(&db)
    .await
    .map_err(|e| match e.as_database_error() {
        Some(db_error) if db_error.is_foreign_key_violation() => HttpError::NotFound,
        Some(db_error) if db_error.is_unique_violation() => {
            HttpError::Conflict("Das Foto ist schon mit dieser Kür verknüpft.".to_owned())
        }
        _ => e.into(),
    })?;

    // Its own task: a phone that loses the connection doesn't stop the fetch.
    let url = url.to_owned();
    let task = tokio::spawn(async move {
        let fetched = kuerfotos::fetch_url(&url, options.video_downloads.settings.ip_policy).await;
        let error = match fetched {
            Ok(bytes) => kuerfotos::store(&options.data_path, &file, bytes)
                .await
                .err(),
            Err(e) => Some(e),
        };
        if let Some(e) = &error {
            warn!("Couldn't fetch the Kürfoto {id}: {e}");
        }
        // Taken anew: a restore may have swapped the database meanwhile.
        // A failure never takes `available` back, e.g. from a retry meanwhile.
        let db = reloadable.get().await.clone();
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
        .bind(id)
        .fetch_optional(&db)
        .await?;
        live.publish(Topic::Timeplan);
        let Some(kuerfoto) = kuerfoto else {
            // Unlinked or its act deleted meanwhile.
            kuerfotos::remove_files(&options.data_path, &file, &file).await;
            return Err(HttpError::NotFound);
        };
        info!(
            "{} linked the Kürfoto {id} to act {} ({:?})",
            auth.name, body.act_id, kuerfoto.status
        );
        Ok(Json(kuerfoto.checked(&options.data_path)))
    });
    task.await.map_err(|_| HttpError::InternalServerError)?
}
