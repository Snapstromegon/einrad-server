use std::sync::Arc;

use axum::{Extension, Json, extract::Multipart, http::StatusCode};
use serde::Serialize;
use tracing::{info, instrument, warn};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    http_server::{ClientError, HttpError, HttpServerOptions, extractor::auth::Granted},
    reloadable_sqlite::{ReloadableSqlite, begin_write},
    roles::permit,
};

/// Data folder of the uploaded application forms (ADR 0026).
pub const FORMS_DIR: &str = "video_forms";

#[derive(Debug, Serialize, ToSchema)]
pub struct SetVideoFormPdfResponse {}

/// The multipart body: the PDF as its only file.
#[derive(ToSchema, Debug)]
pub struct VideoFormUpload {
    #[allow(dead_code)]
    #[schema(value_type = String, format = Binary)]
    pub file: Vec<u8>,
}

/// Uploads the application form PDF, replacing an earlier upload. It only
/// becomes the form shown to clubs when the source `uploaded` is chosen. The
/// content must be a PDF. Admin.
#[utoipa::path(
    post,
    tags=["command", "video-qualification"],
    path="/set_video_form_pdf",
    request_body=VideoFormUpload,
    responses(
        (status=200, content_type="application/json", body=SetVideoFormPdfResponse),
        (status=400, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=413, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db, http_options, body))]
#[axum::debug_handler]
pub async fn set_video_form_pdf(
    Extension(db): Extension<ReloadableSqlite>,
    Extension(http_options): Extension<Arc<HttpServerOptions>>,
    _: Granted<permit::ManageCompetition>,
    mut body: Multipart,
) -> Result<Json<SetVideoFormPdfResponse>, HttpError> {
    let field = body
        .next_field()
        .await
        .map_err(|e| HttpError::StatusCode(e.status()))?
        .ok_or(HttpError::StatusCode(StatusCode::BAD_REQUEST))?;
    // A body over the request limit fails here, as 413.
    let data = field
        .bytes()
        .await
        .map_err(|e| HttpError::StatusCode(e.status()))?;
    if !data.starts_with(b"%PDF") {
        return Err(HttpError::BadRequestMessage(
            "Die Datei ist kein PDF.".into(),
        ));
    }
    let dir = http_options.data_path.join(FORMS_DIR);
    let name = format!("{}.pdf", Uuid::now_v7());
    tokio::fs::create_dir_all(&dir).await.map_err(|e| {
        warn!("Cannot create {}: {e}", dir.display());
        HttpError::InternalServerError
    })?;
    tokio::fs::write(dir.join(&name), &data)
        .await
        .map_err(|e| {
            warn!("Cannot save the form PDF: {e}");
            HttpError::InternalServerError
        })?;
    let db = db.get().await.clone();
    let mut tx = begin_write(&db).await?;
    let previous =
        sqlx::query_scalar!("SELECT form_pdf FROM video_qualification_settings WHERE id = 1")
            .fetch_one(&mut *tx)
            .await?;
    sqlx::query!(
        "UPDATE video_qualification_settings SET form_pdf = ? WHERE id = 1",
        name
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    if let Some(previous) = previous {
        // Names come from this handler; a failure only leaves an unused file.
        let _ = tokio::fs::remove_file(dir.join(previous)).await;
    }
    info!("Saved the application form PDF {name}");
    Ok(Json(SetVideoFormPdfResponse {}))
}
