use crate::live::{LiveBus, Topic};
use std::sync::Arc;

use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use sqlx::SqliteConnection;
use time::OffsetDateTime;
use tracing::{info, instrument};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    competition::Competition,
    http_server::{ClientError, HttpError, HttpServerOptions, extractor::auth::Granted},
    ids::ActId,
    mailer::Mailer,
    reloadable_sqlite::{ReloadableSqlite, begin_write},
    roles::permit,
    utils::is_http_url,
    video_applications::{
        ApplicationStatus, load_act, load_settings, send_status, verified_contact,
    },
    video_download::{change_video_url, remove_video_file},
};

#[derive(Debug, Deserialize, ToSchema)]
pub struct DecideVideoApplicationBody {
    act_id: ActId,
    /// The representatives' external decision.
    status: ApplicationStatus,
    /// Shown to the club; may be empty.
    public_note: String,
    /// The video URL, corrected by the admin if needed.
    video_url: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct DecideVideoApplicationResponse {}

/// Records the freestyle representatives' decision on an application: the
/// status and an optional public note, kept in the history. Also corrects the
/// video URL: the status stays, the old share's password goes and the video is
/// downloaded again. The system does
/// not decide eligibility. Available whether the video qualification is enabled
/// or not, and after the deadline. A confirmed or denied decision is mailed to
/// the user who submitted the application (verified address only, no PDF, no
/// password) with club tracking. Admin.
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
#[instrument(skip(db, options, mailer, live))]
pub async fn decide_video_application(
    Extension(db): Extension<ReloadableSqlite>,
    Extension(live): Extension<LiveBus>,
    Extension(options): Extension<Arc<HttpServerOptions>>,
    mailer: Option<Mailer>,
    granted: Granted<permit::ManageCompetition>,
    Json(body): Json<DecideVideoApplicationBody>,
) -> Result<Json<DecideVideoApplicationResponse>, HttpError> {
    let note = body.public_note.trim().to_string();
    let url = body.video_url.trim().to_string();
    if !is_http_url(&url) {
        return Err(HttpError::BadRequestMessage(
            "Gib die http(s)-URL des Videos an.".into(),
        ));
    }
    let db = db.get().await.clone();
    let mut tx = begin_write(&db).await?;
    // id, status, note, video URL, has PDF, submitter.
    type Row = (Uuid, ApplicationStatus, String, String, bool, Option<Uuid>);
    let row: Option<Row> = sqlx::query_as(
        "SELECT id, status, public_note, video_url, pdf_file IS NOT NULL, submitted_by
        FROM video_applications WHERE act_id = ?",
    )
    .bind(body.act_id)
    .fetch_optional(&mut *tx)
    .await?;
    let (id, status, old_note, video_url, has_pdf, submitted_by) =
        row.ok_or(HttpError::NotFound)?;
    let corrected = video_url != url;
    let decided = status != body.status || old_note != note;
    if !corrected && !decided {
        return Ok(Json(DecideVideoApplicationResponse {}));
    }
    let now = OffsetDateTime::now_utc();
    // A corrected URL is another video: the old copy goes, the download is
    // queued, and the old share's password goes with it.
    let old_copy = if corrected {
        change_video_url(&mut tx, id, &url).await?
    } else {
        None
    };
    sqlx::query(
        "UPDATE video_applications SET status = ?, public_note = ?,
            share_password = CASE WHEN ? THEN NULL ELSE share_password END,
            updated_at = ?
        WHERE id = ?",
    )
    .bind(body.status)
    .bind(&note)
    .bind(corrected)
    .bind(now)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    // A confirmed application makes a video act, which starts last in its
    // category; a rejection makes it live again and keeps its place.
    if status != body.status {
        match body.status {
            ApplicationStatus::Confirmed => move_to_end_as_video(&mut tx, body.act_id).await?,
            ApplicationStatus::Denied => {
                sqlx::query("UPDATE acts SET act_format = 'live' WHERE id = ?")
                    .bind(body.act_id)
                    .execute(&mut *tx)
                    .await?;
            }
            ApplicationStatus::Pending => {}
        }
    }
    for kind in [(corrected, "url_corrected"), (decided, "decided")]
        .into_iter()
        .filter_map(|(happened, kind)| happened.then_some(kind))
    {
        sqlx::query(
            "INSERT INTO video_application_history
                (id, application_id, at, kind, status, public_note, video_url, has_pdf, user_id)
            VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(Uuid::now_v7())
        .bind(id)
        .bind(now)
        .bind(kind)
        .bind(body.status)
        .bind(&note)
        .bind(&url)
        .bind(has_pdf)
        .bind(granted.user_id)
        .execute(&mut *tx)
        .await?;
    }
    let settings = load_settings(&mut tx).await?.settings;
    let act = load_act(&mut tx, body.act_id).await?;
    let event_name = Competition::event_name(&mut *tx).await?;
    let contact = match submitted_by {
        Some(user) => verified_contact(&mut tx, user).await?,
        None => None,
    };
    tx.commit().await?;
    live.publish(Topic::Timeplan);
    live.publish(Topic::Startlist);
    if let Some(old) = old_copy {
        remove_video_file(&options.data_path, &old).await;
    }
    if corrected {
        options.video_downloads.trigger();
    }
    info!("Decided the video application of act {:?}", body.act_id);

    // Only a decision is news; club tracking decides whether clubs hear of it.
    if settings.club_tracking
        && body.status != ApplicationStatus::Pending
        && status != body.status
        && let Some(mailer) = &mailer
        && let Some((email, name)) = contact
    {
        send_status(mailer, &email, &name, &event_name, &act, body.status, &note).await;
    }
    Ok(Json(DecideVideoApplicationResponse {}))
}

/// Sets the act to `video` and behind every other act of its category. An act
/// without a category, or alone in it, keeps its order.
async fn move_to_end_as_video(tx: &mut SqliteConnection, act_id: ActId) -> Result<(), HttpError> {
    sqlx::query(
        r#"UPDATE acts SET act_format = 'video', "order" = COALESCE((
            SELECT MAX(other."order") + 1 FROM view_act other
            JOIN view_act this ON this.id = acts.id
                AND other.category_id = this.category_id AND other.id != this.id
        ), "order")
        WHERE id = ?"#,
    )
    .bind(act_id)
    .execute(tx)
    .await?;
    Ok(())
}
