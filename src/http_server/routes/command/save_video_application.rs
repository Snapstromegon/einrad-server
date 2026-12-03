use std::sync::Arc;

use axum::{Extension, Json, extract::Multipart, http::StatusCode};
use time::OffsetDateTime;
use tracing::{info, instrument, warn};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    competition::Competition,
    groups::ensure_act_access,
    http_server::{ClientError, HttpError, HttpServerOptions, extractor::auth::Auth},
    ids::ActId,
    mailer::Mailer,
    reloadable_sqlite::{ReloadableSqlite, begin_write},
    video_applications::{
        APPLICATIONS_DIR, MAX_PDF_SIZE, MailContext, VideoApplicationView, build_view,
        classify_url, deadline_passed, is_pdf_name, load_act, load_settings,
        send_application_mails, send_receipt,
    },
    video_download::remove_video_file,
    video_qualification::{ApplicationStatus, Change, Mode, classify_change, is_http_url},
};

/// The multipart body of `save_video_application`.
#[derive(ToSchema, Debug)]
pub struct SaveVideoApplicationBody {
    #[allow(dead_code)]
    pub act_id: ActId,
    /// The video's URL (`http`/`https`).
    #[allow(dead_code)]
    pub video_url: String,
    /// Optional share password, write-only; kept only for a Nextcloud public
    /// share the event has no entry for, ignored otherwise.
    #[allow(dead_code)]
    pub share_password: Option<String>,
    /// The completed official application as PDF (not in `link_to_form`).
    #[allow(dead_code)]
    #[schema(value_type = Option<String>, format = Binary)]
    pub file: Option<Vec<u8>>,
}

/// id, video URL (none after an admin deleted the media), share password,
/// status, first submission, PDF file and downloaded video file.
type Existing = (
    Uuid,
    Option<String>,
    Option<String>,
    ApplicationStatus,
    OffsetDateTime,
    Option<String>,
    Option<String>,
);

/// Saves an act's video qualification application: its video URL, an optional
/// per-act share password and an optional completed PDF. Creates the
/// application or changes it; a changed URL or a new PDF resets the decision
/// to pending, a new password alone doesn't. Only for clubs with access to an
/// eligible act, while the mode takes applications and before the deadline.
/// Event contacts (and in mode `on` the representatives) get a mail per
/// submission; the submitter gets a receipt at their verified address. A mail
/// that fails to send doesn't fail the save.
#[utoipa::path(
    post,
    tags=["command", "video-qualification"],
    path="/save_video_application",
    request_body=SaveVideoApplicationBody,
    responses(
        (status=200, content_type="application/json", body=VideoApplicationView),
        (status=400, content_type="application/json", body=ClientError),
        (status=401, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
        (status=413, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
// No body in the span: it holds the share password.
#[instrument(skip_all)]
#[axum::debug_handler]
pub async fn save_video_application(
    Extension(db): Extension<ReloadableSqlite>,
    Extension(options): Extension<Arc<HttpServerOptions>>,
    Extension(mailer): Extension<Arc<Mailer>>,
    auth: Auth,
    mut body: Multipart,
) -> Result<Json<VideoApplicationView>, HttpError> {
    let bad = |message: &str| HttpError::BadRequestMessage(message.into());
    let status_of = |e: axum::extract::multipart::MultipartError| HttpError::StatusCode(e.status());
    let (mut act_id, mut video_url, mut password, mut pdf) = (None, None, None, None);
    while let Some(field) = body.next_field().await.map_err(status_of)? {
        let name = field.name().map(str::to_owned);
        match name.as_deref() {
            Some("act_id") => act_id = Some(field.text().await.map_err(status_of)?),
            Some("video_url") => video_url = Some(field.text().await.map_err(status_of)?),
            Some("share_password") => password = Some(field.text().await.map_err(status_of)?),
            // A body over the request limit fails here, as 413.
            Some("file") => {
                let data = field.bytes().await.map_err(status_of)?;
                if !data.is_empty() {
                    pdf = Some(data);
                }
            }
            _ => {}
        }
    }
    let act_id = act_id
        .and_then(|id| id.trim().parse::<Uuid>().ok())
        .map(ActId)
        .ok_or_else(|| bad("Die Kür fehlt."))?;
    let video_url = video_url.unwrap_or_default().trim().to_string();
    if !is_http_url(&video_url) {
        return Err(bad("Gib die http(s)-URL des Videos an."));
    }
    if let Some(data) = &pdf {
        if data.len() > MAX_PDF_SIZE {
            return Err(HttpError::StatusCode(StatusCode::PAYLOAD_TOO_LARGE));
        }
        if !data.starts_with(b"%PDF") {
            return Err(bad("Die Datei ist kein PDF."));
        }
    }
    let new_password = password
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty());

    let db = db.get().await.clone();
    let mut tx = begin_write(&db).await?;
    ensure_act_access(&mut tx, &auth, act_id).await?;
    let loaded = load_settings(&mut tx).await?;
    let settings = &loaded.settings;
    let now = OffsetDateTime::now_utc();
    if settings.mode == Mode::Off {
        return Err(HttpError::ForbiddenMessage(
            "Die Videoqualifikation ist für diese Veranstaltung nicht freigeschaltet.".into(),
        ));
    }
    let act = load_act(&mut tx, act_id).await?;
    if !settings.eligible_act_types.contains(&act.act_type) {
        return Err(HttpError::ForbiddenMessage(
            "Für diese Kür ist keine Videoqualifikation vorgesehen.".into(),
        ));
    }
    if deadline_passed(settings, now) {
        return Err(HttpError::ForbiddenMessage(
            "Die Frist für Videoqualifikationen ist abgelaufen.".into(),
        ));
    }
    if pdf.is_some() && !settings.mode.tracks() {
        return Err(HttpError::ForbiddenMessage(
            "In diesem Modus kann kein PDF hochgeladen werden.".into(),
        ));
    }
    // A password only for a share the event doesn't know: the server decides,
    // not the client.
    let asks = classify_url(&mut tx, &video_url).await?.asks_for_password();
    let new_password = new_password.filter(|_| asks);

    let existing: Option<Existing> = sqlx::query_as(
        "SELECT id, video_url, share_password, status, submitted_at, pdf_file, video_file
        FROM video_applications WHERE act_id = ?",
    )
    .bind(act_id)
    .fetch_optional(&mut *tx)
    .await?;
    let password_changed = new_password.is_some()
        && new_password.as_deref() != existing.as_ref().and_then(|e| e.2.as_deref());
    // A new video after a deletion is a new submission.
    let change = match &existing {
        Some((_, None, ..)) => Change::Resubmit,
        _ => classify_change(
            existing.as_ref().and_then(|e| e.1.as_deref()),
            &video_url,
            pdf.is_some(),
            password_changed,
        ),
    };
    let url_changed = existing
        .as_ref()
        .is_some_and(|e| e.1.as_deref() != Some(video_url.as_str()));
    let event_name = Competition::event_name(&mut *tx).await?;
    if change == Change::Unchanged {
        drop(tx);
        let mut conn = db.acquire().await?;
        return Ok(Json(
            build_view(
                &mut conn,
                act_id,
                now,
                options.video_downloads.settings.enabled,
            )
            .await?,
        ));
    }

    let mut new_file = None;
    if let Some(data) = &pdf {
        let dir = options.data_path.join(APPLICATIONS_DIR);
        let name = format!("{}.pdf", Uuid::now_v7());
        tokio::fs::create_dir_all(&dir).await.map_err(|e| {
            warn!("Cannot create {}: {e}", dir.display());
            HttpError::InternalServerError
        })?;
        tokio::fs::write(dir.join(&name), data).await.map_err(|e| {
            warn!("Cannot save the application PDF: {e}");
            HttpError::InternalServerError
        })?;
        new_file = Some(name);
    }

    let reset = change != Change::PasswordOnly;
    // The application after the change: its id, the original submission, the
    // status before, the stored password and PDF, and the PDF that is replaced.
    let (id, submitted_at, previous_status, stored_password, file, replaced) = match &existing {
        None => {
            let id = Uuid::now_v7();
            sqlx::query(
                "INSERT INTO video_applications
                    (id, act_id, video_url, share_password, pdf_file, submitted_by,
                     submitted_at, updated_at)
                VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(id)
            .bind(act_id)
            .bind(&video_url)
            .bind(&new_password)
            .bind(&new_file)
            .bind(auth.user_id)
            .bind(now)
            .bind(now)
            .execute(&mut *tx)
            .await?;
            (
                id,
                now,
                ApplicationStatus::Pending,
                new_password.clone(),
                new_file.clone(),
                None,
            )
        }
        Some((id, url, password, status, submitted_at, pdf_file, _)) => {
            // A password belongs to its share: a new URL drops the old one.
            let password = new_password.clone().or_else(|| {
                (url.as_deref() == Some(video_url.as_str()))
                    .then(|| password.clone())
                    .flatten()
            });
            let file = new_file.clone().or_else(|| pdf_file.clone());
            sqlx::query(
                "UPDATE video_applications SET video_url = ?, share_password = ?, pdf_file = ?,
                    status = CASE WHEN ? THEN 'pending' ELSE status END,
                    public_note = CASE WHEN ? THEN '' ELSE public_note END,
                    updated_at = ?,
                    -- A new URL drops the downloaded copy and queues a download.
                    download_state = CASE WHEN ? THEN 'queued' ELSE download_state END,
                    download_error = CASE WHEN ? THEN NULL ELSE download_error END,
                    video_file = CASE WHEN ? THEN NULL ELSE video_file END,
                    video_size = CASE WHEN ? THEN NULL ELSE video_size END,
                    video_content_type = CASE WHEN ? THEN NULL ELSE video_content_type END,
                    downloaded_at = CASE WHEN ? THEN NULL ELSE downloaded_at END,
                    media_deleted_at = CASE WHEN ? THEN NULL ELSE media_deleted_at END,
                    download_generation = download_generation + ?
                WHERE id = ?",
            )
            .bind(&video_url)
            .bind(&password)
            .bind(&file)
            .bind(reset)
            .bind(reset)
            .bind(now)
            .bind(url_changed)
            .bind(url_changed)
            .bind(url_changed)
            .bind(url_changed)
            .bind(url_changed)
            .bind(url_changed)
            .bind(url_changed)
            .bind(i64::from(url_changed))
            .bind(id)
            .execute(&mut *tx)
            .await?;
            let replaced = new_file.as_ref().and(pdf_file.clone());
            (*id, *submitted_at, *status, password, file, replaced)
        }
    };
    // A new password gives a download that wants or lacked one another try.
    let retry_download = password_changed && !url_changed && existing.is_some();
    if retry_download {
        sqlx::query(
            "UPDATE video_applications SET download_state = 'queued', download_error = NULL,
                download_generation = download_generation + 1
            WHERE act_id = ? AND download_state <> 'ready'",
        )
        .bind(act_id)
        .execute(&mut *tx)
        .await?;
    }
    let kind = match change {
        Change::New => "submitted",
        Change::Resubmit => "resubmitted",
        _ => "password_updated",
    };
    sqlx::query(
        "INSERT INTO video_application_history
            (id, application_id, at, kind, status, video_url, has_pdf, user_id)
        VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(Uuid::now_v7())
    .bind(id)
    .bind(now)
    .bind(kind)
    .bind(if reset {
        ApplicationStatus::Pending
    } else {
        previous_status
    })
    .bind(&video_url)
    .bind(file.is_some())
    .bind(auth.user_id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    if url_changed && let Some(Some(old)) = existing.as_ref().map(|e| e.6.as_deref()) {
        remove_video_file(&options.data_path, old).await;
    }
    options.video_downloads.trigger();
    if let Some(replaced) = replaced.filter(|name| is_pdf_name(name)) {
        // A failure only leaves an unused file.
        let _ =
            tokio::fs::remove_file(options.data_path.join(APPLICATIONS_DIR).join(replaced)).await;
    }
    info!("Saved the video application of act {act_id:?} ({kind})");

    if settings.mode.tracks() {
        let pdf = match (&file, change) {
            (Some(name), Change::New | Change::Resubmit) if is_pdf_name(name) => {
                tokio::fs::read(options.data_path.join(APPLICATIONS_DIR).join(name))
                    .await
                    .ok()
            }
            _ => None,
        };
        let is_update = change == Change::PasswordOnly;
        let context = MailContext {
            event_name: &event_name,
            act: &act,
            video_url: &video_url,
            share_password: stored_password.as_deref(),
            submitted_at: if is_update { submitted_at } else { now },
            status: previous_status,
            pdf,
        };
        send_application_mails(&mailer, settings, &context, is_update).await;
        if !is_update && auth.email_verified {
            send_receipt(
                &mailer,
                &auth.email,
                &auth.name,
                &event_name,
                &act,
                &video_url,
            )
            .await;
        }
    }
    let mut conn = db.acquire().await?;
    Ok(Json(
        build_view(
            &mut conn,
            act_id,
            now,
            options.video_downloads.settings.enabled,
        )
        .await?,
    ))
}
