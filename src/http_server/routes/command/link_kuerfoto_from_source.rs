use std::sync::Arc;

use axum::{Extension, Json};
use serde::Deserialize;
use time::OffsetDateTime;
use tracing::{info, instrument, warn};
use utoipa::ToSchema;

use crate::{
    http_server::{ClientError, HttpError, HttpServerOptions, extractor::auth::Granted},
    ids::{ActId, KuerfotoId},
    kuerfotos::{self, Kuerfoto, SourceKind, Status},
    photos::{Photos, source_key},
    reloadable_sqlite::ReloadableSqlite,
    roles::permit,
};

#[derive(Debug, Deserialize, ToSchema)]
pub struct LinkKuerfotoFromSourceBody {
    act_id: ActId,
    /// The `id` of a photo of the competition's photo source (`get_photos`).
    photo_id: String,
}

/// Links a photo of the competition's photo source to an act (a Kürfoto).
///
/// Stores the photo's location in the source (WebDAV href or local path),
/// not the id, which changes with the file, and keeps the original and a
/// resized copy. If the file can't be read, the Kürfoto stays linked with
/// the status `unreachable` and `retry_kuerfoto` tries again.
#[utoipa::path(
    post,
    tags=["command", "photos"],
    path="/link_kuerfoto_from_source",
    request_body=LinkKuerfotoFromSourceBody,
    responses(
        (status=200, content_type="application/json", body=Kuerfoto),
        (status=401, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
        (status=409, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
// The body stays out of the log: a URL may hold a token.
#[instrument(skip_all)]
pub async fn link_kuerfoto_from_source(
    Extension(reloadable): Extension<ReloadableSqlite>,
    Extension(photos): Extension<Arc<Photos>>,
    Extension(options): Extension<Arc<HttpServerOptions>>,
    auth: Granted<permit::ManageActPhotos>,
    Json(body): Json<LinkKuerfotoFromSourceBody>,
) -> Result<Json<Kuerfoto>, HttpError> {
    let (location, photo_source) = photos
        .location_of(&body.photo_id)
        .ok_or(HttpError::NotFound)?;
    // The row comes first: it names the files, and a fetch that never ends
    // leaves it behind for a retry.
    let id = KuerfotoId::new();
    let file = id.to_string();
    let db = reloadable.get().await.clone();
    // The same source written another way (e.g. since as a login) is stored as
    // before, so the unique index sees the photo is linked already.
    let linked: Vec<String> = sqlx::query_scalar(
        "SELECT photo_source FROM kuerfotos
        WHERE act_id = ? AND source = ? AND photo_source IS NOT NULL",
    )
    .bind(body.act_id)
    .bind(&location)
    .fetch_all(&db)
    .await?;
    let photo_source = linked
        .into_iter()
        .find(|linked| source_key(linked) == source_key(&photo_source))
        .unwrap_or(photo_source);
    sqlx::query(
        r#"
        INSERT INTO kuerfotos (id, act_id, source_kind, source, photo_source,
            original_file, resized_file, status, error, created_at)
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, 'Noch nicht abgerufen.', ?)
        "#,
    )
    .bind(id)
    .bind(body.act_id)
    .bind(SourceKind::PhotoSource)
    .bind(&location)
    .bind(Some(&photo_source))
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
    let task = tokio::spawn(async move {
        let fetched = photos.read_original(&location, &photo_source).await;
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
