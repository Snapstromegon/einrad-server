use axum::{Extension, Json};
use serde::Serialize;
use time::OffsetDateTime;
use tracing::instrument;
use utoipa::ToSchema;

use crate::{
    http_server::{ClientError, HttpError, extractor::auth::Granted},
    ids::ActId,
    reloadable_sqlite::ReloadableSqlite,
    roles::permit,
};

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum WorkQueueKind {
    /// Loudness-normalized copies of uploaded songs, one at a time.
    SongNormalization,
    /// Downloads of the videos of video qualification applications, one at a
    /// time.
    VideoDownloads,
    /// Mails of a club mail (Rundmail) being sent. A restart ends the
    /// sending; what is left then isn't sent later.
    ClubMails,
}

/// Work the server does in the background, as the database knows it.
#[derive(Debug, Serialize, ToSchema)]
pub struct WorkQueue {
    kind: WorkQueueKind,
    /// Switched off by a setting: its jobs wait until it is on again.
    paused: bool,
    /// What isn't done yet: what is running, then the rest in the order it
    /// is worked off.
    jobs: Vec<QueuedJob>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct QueuedJob {
    /// Unique within its queue.
    id: String,
    /// Whom it is for: an act's riders or group, a club or an address.
    subject: String,
    /// The act's or the mail's title; may be empty.
    title: String,
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, format = DateTime)]
    queued_at: Option<OffsetDateTime>,
    /// Being worked on now.
    running: bool,
}

/// The background work queues with everything still waiting in them. What
/// failed or is done isn't listed. Systemadmin only.
#[utoipa::path(
    get,
    tags=["query", "admin"],
    path="/list_work_queues",
    responses(
        (status=200, content_type="application/json", body=Vec<WorkQueue>),
        (status=401, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db))]
pub async fn list_work_queues(
    Extension(db): Extension<ReloadableSqlite>,
    _: Granted<permit::ManageSystem>,
) -> Result<Json<Vec<WorkQueue>>, HttpError> {
    let db = db.get().await.clone();
    // The copy's name is "<act id>.<UUIDv7>.normalized.mp3", new whenever a
    // song is queued, so what follows the act id sorts by that moment.
    let songs = sqlx::query!(
        r#"
        SELECT
            id as "id!: ActId",
            name as title,
            normalization_started_at IS NOT NULL as "running!: bool",
            COALESCE(group_name, (
                SELECT group_concat(rider.firstname || ' ' || rider.lastname, ' & ')
                FROM act_participants JOIN rider ON rider.id = act_participants.rider_id
                WHERE act_participants.act_id = acts.id AND NOT is_replacement
            ), '') as "subject!: String"
        FROM acts
        WHERE normalization_status = 'pending' AND song_file IS NOT NULL
        ORDER BY normalization_started_at IS NULL,
            substr(song_file_normalized, instr(song_file_normalized, '.'))
        "#
    )
    .fetch_all(&db)
    .await?
    .into_iter()
    .map(|row| QueuedJob {
        id: row.id.to_string(),
        subject: row.subject,
        title: row.title,
        queued_at: None,
        running: row.running,
    })
    .collect();
    let downloads_on = sqlx::query_scalar!(
        r#"
        SELECT s.video_downloads AND q.enabled as "on!: bool"
        FROM system_settings s, video_qualification_settings q
        WHERE s.id = 1 AND q.id = 1
        "#
    )
    .fetch_one(&db)
    .await?;
    let videos = sqlx::query!(
        r#"
        SELECT
            acts.id as "id!: ActId",
            acts.name as title,
            COALESCE(acts.group_name, (
                SELECT group_concat(rider.firstname || ' ' || rider.lastname, ' & ')
                FROM act_participants JOIN rider ON rider.id = act_participants.rider_id
                WHERE act_participants.act_id = acts.id AND NOT is_replacement
            ), '') as "subject!: String",
            video_applications.updated_at as "queued_at!: OffsetDateTime",
            download_state = 'downloading' as "running!: bool"
        FROM video_applications JOIN acts ON acts.id = video_applications.act_id
        WHERE download_state IN ('queued', 'downloading')
        ORDER BY download_state = 'queued', video_applications.updated_at, video_applications.id
        "#
    )
    .fetch_all(&db)
    .await?
    .into_iter()
    .map(|row| QueuedJob {
        id: row.id.to_string(),
        subject: row.subject,
        title: row.title,
        queued_at: Some(row.queued_at),
        running: row.running,
    })
    .collect();
    let mails = sqlx::query!(
        r#"
        SELECT
            club_mail_messages.id as "id!: i64",
            COALESCE(club_name, (
                SELECT group_concat(value, ', ') FROM json_each(addresses)
            ), '') as "subject!: String",
            club_mail_messages.subject as title,
            sending_started_at IS NOT NULL as "running!: bool",
            club_mails.sent_at as "queued_at!: OffsetDateTime"
        FROM club_mail_messages JOIN club_mails ON club_mails.id = club_mail_messages.mail_id
        WHERE status = 'pending'
        ORDER BY sending_started_at IS NULL, club_mail_messages.id
        "#
    )
    .fetch_all(&db)
    .await?
    .into_iter()
    .map(|row| QueuedJob {
        id: row.id.to_string(),
        subject: row.subject,
        title: row.title,
        queued_at: Some(row.queued_at),
        running: row.running,
    })
    .collect();
    Ok(Json(vec![
        WorkQueue {
            kind: WorkQueueKind::SongNormalization,
            paused: false,
            jobs: songs,
        },
        WorkQueue {
            kind: WorkQueueKind::VideoDownloads,
            paused: !downloads_on,
            jobs: videos,
        },
        WorkQueue {
            kind: WorkQueueKind::ClubMails,
            paused: false,
            jobs: mails,
        },
    ]))
}
