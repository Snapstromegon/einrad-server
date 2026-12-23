use std::sync::Arc;

use crate::ids::UserId;
use crate::{
    competition::Competition,
    http_server::{ClientError, HttpError, HttpServerOptions},
    mailer::Mailer,
    reloadable_sqlite::{ReloadableSqlite, begin_write},
    templates::PasswordResetMail,
};
use askama::Template;
use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use tracing::{Instrument, error, instrument};
use url::Url;
use utoipa::ToSchema;
use uuid::Uuid;

#[derive(Debug, Serialize, ToSchema)]
pub struct RequestPasswordResetResponse {}

#[derive(Debug, Deserialize, ToSchema)]
pub struct RequestPasswordResetBody {
    email: String,
}

/// Mail a password reset link to the account with this address, if there is one.
///
/// The answer is the same either way, so it doesn't reveal who has an account.
#[utoipa::path(
    post,
    tags=["command", "user"],
    path="/request_password_reset",
    request_body=RequestPasswordResetBody,
    responses(
        (status=200, content_type="application/json", body=RequestPasswordResetResponse),
        (status=503, content_type="application/json", body=ClientError, description="SMTP is not set"),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(mailer))]
#[axum::debug_handler]
pub async fn request_password_reset(
    Extension(http_options): Extension<Arc<HttpServerOptions>>,
    Extension(db): Extension<ReloadableSqlite>,
    mailer: Mailer,
    Json(body): Json<RequestPasswordResetBody>,
) -> Result<Json<RequestPasswordResetResponse>, HttpError> {
    let db = db.get().await.clone();
    let event_name = Competition::event_name(&db).await?;
    let mut tx = begin_write(&db).await?;
    let user = sqlx::query!(
        r#"
        SELECT id as "id!: UserId", name FROM users WHERE email = ?
        "#,
        body.email
    )
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(user) = user {
        // Drop the previous verification tokens
        sqlx::query!(
            r#"
            DELETE FROM password_resets WHERE user_id = ?
            "#,
            user.id
        )
        .execute(&mut *tx)
        .await?;
        // Create a token for password reset
        let reset_token = Uuid::new_v4();
        let now = time::OffsetDateTime::now_utc();
        sqlx::query!(
            r#"
            INSERT INTO password_resets (id, user_id, created_at)
            VALUES (?, ?, ?)
            "#,
            reset_token,
            user.id,
            now
        )
        .execute(&mut *tx)
        .await?;
        let reset_link = Url::parse(&http_options.base_url)
            .expect("Invalid Base URL")
            .join(&format!("/reset_password?token={}", reset_token))
            .expect("Invalid URL")
            .to_string();
        let subject = format!("{event_name} - Passwort zurücksetzen");
        let text = PasswordResetMail {
            event_name: &event_name,
            name: &user.name,
            reset_link: &reset_link,
        }
        .render()?;
        tx.commit().await?;
        // Sent in the background: waiting for the mail server, or reporting
        // its failure, would tell the caller that the account exists.
        tokio::spawn(
            async move {
                if let Err(e) = mailer.send_text(&body.email, &subject, &text).await {
                    error!("Password reset mail not sent: {e:?}");
                }
            }
            .in_current_span(),
        );
    }
    Ok(Json(RequestPasswordResetResponse {}))
}
