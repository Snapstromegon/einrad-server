use crate::ids::UserId;
use crate::{
    http_server::{ClientError, HttpError},
    reloadable_sqlite::{ReloadableSqlite, begin_write},
    utils::check_password,
};
use axum::{Extension, Json};
use password_auth::generate_hash;
use serde::{Deserialize, Serialize};
use tracing::instrument;
use utoipa::ToSchema;
use uuid::Uuid;

const LINK_LIFETIME: time::Duration = time::Duration::hours(1);

#[derive(Debug, Serialize, ToSchema)]
pub struct PasswordResetResponse {}

#[derive(Deserialize, ToSchema)]
pub struct PasswordResetBody {
    token: Uuid,
    new_password: String,
}

impl std::fmt::Debug for PasswordResetBody {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PasswordResetBody")
            .field("token", &crate::redacted::Redacted(&self.token))
            .field(
                "new_password",
                &crate::redacted::Redacted(&self.new_password),
            )
            .finish()
    }
}

/// Set a new password with the token from a password reset mail.
///
/// Unknown, used and expired tokens all answer the same 404.
#[utoipa::path(
    post,
    tags=["command", "user"],
    path="/reset_password",
    request_body=PasswordResetBody,
    responses(
        (status=200, content_type="application/json", body=PasswordResetResponse),
        (status=404, content_type="application/json", body=ClientError, description="Unknown, used or expired token"),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db))]
#[axum::debug_handler]
pub async fn reset_password(
    Extension(db): Extension<ReloadableSqlite>,
    Json(body): Json<PasswordResetBody>,
) -> Result<Json<PasswordResetResponse>, HttpError> {
    check_password(&body.new_password).map_err(HttpError::ErrorMessages)?;
    // Hashed before the transaction, which holds the only write lock.
    let password_hash = tokio::task::spawn_blocking(move || generate_hash(body.new_password))
        .await
        .map_err(|_| HttpError::InternalServerError)?;
    let db = db.get().await.clone();
    let mut tx = begin_write(&db).await?;
    let user = sqlx::query!(
        r#"
        SELECT user_id as "user_id!: UserId", created_at as "created_at!: time::OffsetDateTime"
        FROM password_resets WHERE id = ?
        "#,
        body.token
    )
    .fetch_optional(&mut *tx)
    .await?
    .filter(|reset| time::OffsetDateTime::now_utc() - reset.created_at < LINK_LIFETIME)
    .ok_or_else(|| {
        HttpError::NotFoundMessage(
            "Der Link ist ungültig oder abgelaufen. Bitte fordere einen neuen an.".to_string(),
        )
    })?;
    // Update the password
    sqlx::query!(
        r#"
        UPDATE users SET password = ? WHERE id = ?
        "#,
        password_hash,
        user.user_id
    )
    .execute(&mut *tx)
    .await?;
    // Drop the previous verification tokens
    sqlx::query!(
        r#"
        DELETE FROM password_resets WHERE user_id = ?
        "#,
        user.user_id
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Json(PasswordResetResponse {}))
}
