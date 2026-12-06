use std::sync::Arc;

use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use tracing::{info, instrument};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    competition::Competition,
    http_server::{ClientError, HttpError, extractor::auth::Granted},
    ids::ActId,
    mailer::Mailer,
    reloadable_sqlite::{ReloadableSqlite, begin_write},
    roles::permit,
    video_applications::{load_act, load_settings, send_status, verified_contact},
    video_qualification::ApplicationStatus,
};

#[derive(Debug, Deserialize, ToSchema)]
pub struct DecideVideoApplicationBody {
    act_id: ActId,
    /// The representatives' external decision.
    status: ApplicationStatus,
    /// Shown to the club; may be empty.
    public_note: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct DecideVideoApplicationResponse {}

/// Records the freestyle representatives' decision on an application: the
/// status and an optional public note, kept in the history. The system does
/// not decide eligibility. Available in every mode and after the deadline.
/// A confirmed or denied decision is mailed to the user who submitted the
/// application (verified address only, no PDF, no password) in the modes
/// that track applications. Admin.
#[utoipa::path(
    post,
    tags=["command", "video-qualification"],
    path="/decide_video_application",
    request_body=DecideVideoApplicationBody,
    responses(
        (status=200, content_type="application/json", body=DecideVideoApplicationResponse),
        (status=401, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db, mailer))]
pub async fn decide_video_application(
    Extension(db): Extension<ReloadableSqlite>,
    Extension(mailer): Extension<Arc<Mailer>>,
    granted: Granted<permit::ManageCompetition>,
    Json(body): Json<DecideVideoApplicationBody>,
) -> Result<Json<DecideVideoApplicationResponse>, HttpError> {
    let note = body.public_note.trim().to_string();
    let db = db.get().await.clone();
    let mut tx = begin_write(&db).await?;
    // id, status, note, video URL, has PDF, submitter.
    type Row = (
        Uuid,
        ApplicationStatus,
        String,
        Option<String>,
        bool,
        Option<Uuid>,
    );
    let row: Option<Row> = sqlx::query_as(
        "SELECT id, status, public_note, video_url, pdf_file IS NOT NULL, submitted_by
            FROM video_applications WHERE act_id = ?",
    )
    .bind(body.act_id)
    .fetch_optional(&mut *tx)
    .await?;
    let (id, status, old_note, video_url, has_pdf, submitted_by) =
        row.ok_or(HttpError::NotFound)?;
    if status == body.status && old_note == note {
        return Ok(Json(DecideVideoApplicationResponse {}));
    }
    sqlx::query(
        "UPDATE video_applications SET status = ?, public_note = ?, updated_at = ? WHERE id = ?",
    )
    .bind(body.status)
    .bind(&note)
    .bind(OffsetDateTime::now_utc())
    .bind(id)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO video_application_history
            (id, application_id, at, kind, status, public_note, video_url, has_pdf, user_id)
        VALUES (?, ?, ?, 'decided', ?, ?, ?, ?, ?)",
    )
    .bind(Uuid::now_v7())
    .bind(id)
    .bind(OffsetDateTime::now_utc())
    .bind(body.status)
    .bind(&note)
    .bind(video_url.unwrap_or_default())
    .bind(has_pdf)
    .bind(granted.user_id)
    .execute(&mut *tx)
    .await?;
    let settings = load_settings(&mut tx).await?.settings;
    let act = load_act(&mut tx, body.act_id).await?;
    let event_name = Competition::event_name(&mut *tx).await?;
    let contact = match submitted_by {
        Some(user) => verified_contact(&mut tx, user).await?,
        None => None,
    };
    tx.commit().await?;
    info!("Decided the video application of act {:?}", body.act_id);

    // Only a decision is news; the mode decides whether clubs hear of status.
    if settings.mode.tracks()
        && body.status != ApplicationStatus::Pending
        && status != body.status
        && let Some((email, name)) = contact
    {
        send_status(
            &mailer,
            &email,
            &name,
            &event_name,
            &act,
            body.status,
            &note,
        )
        .await;
    }
    Ok(Json(DecideVideoApplicationResponse {}))
}
