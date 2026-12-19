use std::sync::Arc;

use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use tracing::{info, instrument};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    http_server::{ClientError, HttpError, HttpServerOptions, extractor::auth::Granted},
    ids::ActId,
    reloadable_sqlite::{ReloadableSqlite, begin_write},
    roles::permit,
    video_applications::{APPLICATIONS_DIR, is_pdf_name},
};

#[derive(Debug, Deserialize, ToSchema)]
pub struct DeleteVideoApplicationPdfBody {
    act_id: ActId,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct DeleteVideoApplicationPdfResponse {}

/// Removes the uploaded PDF of an application from the disk. The video link,
/// the downloaded copy, the decision and the history stay. A club may upload
/// a new PDF later, which counts as a resubmission. Idempotent; nothing
/// happens without a PDF. Admin.
#[utoipa::path(
    post,
    tags=["command", "video-qualification"],
    path="/delete_video_application_pdf",
    request_body=DeleteVideoApplicationPdfBody,
    responses(
        (status=200, content_type="application/json", body=DeleteVideoApplicationPdfResponse),
        (status=401, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip_all)]
pub async fn delete_video_application_pdf(
    Extension(db): Extension<ReloadableSqlite>,
    Extension(options): Extension<Arc<HttpServerOptions>>,
    _: Granted<permit::ManageCompetition>,
    Json(body): Json<DeleteVideoApplicationPdfBody>,
) -> Result<Json<DeleteVideoApplicationPdfResponse>, HttpError> {
    let db = db.get().await.clone();
    let mut tx = begin_write(&db).await?;
    let row: Option<(Uuid, Option<String>)> =
        sqlx::query_as("SELECT id, pdf_file FROM video_applications WHERE act_id = ?")
            .bind(body.act_id)
            .fetch_optional(&mut *tx)
            .await?;
    let (id, pdf) = row.ok_or(HttpError::NotFound)?;
    if let Some(pdf) = pdf {
        sqlx::query(
            "UPDATE video_applications SET pdf_file = NULL, pdf_deleted_at = ? WHERE id = ?",
        )
        .bind(OffsetDateTime::now_utc())
        .bind(id)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        if is_pdf_name(&pdf) {
            // A failure only leaves an unused file.
            let _ =
                tokio::fs::remove_file(options.data_path.join(APPLICATIONS_DIR).join(pdf)).await;
        }
        info!(
            "Deleted the PDF of the video application of act {:?}",
            body.act_id
        );
    }
    Ok(Json(DeleteVideoApplicationPdfResponse {}))
}
