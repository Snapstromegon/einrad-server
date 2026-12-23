use std::sync::Arc;

use crate::ids::UserId;
use axum::{Extension, Json};
use axum_extra::extract::CookieJar;
use serde::{Deserialize, Serialize};
use tracing::{info, instrument};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    http_server::{ClientError, HttpError},
    jwt::JWTConfig,
    reloadable_sqlite::{ReloadableSqlite, begin_write},
};

const LINK_LIFETIME: time::Duration = time::Duration::days(7);

#[derive(Debug, Serialize, ToSchema)]
pub struct VerifyMailResponse {
    user_id: UserId,
}

#[derive(Deserialize, ToSchema)]
pub struct VerifyMailBody {
    token: Uuid,
}

impl std::fmt::Debug for VerifyMailBody {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VerifyMailBody")
            .field("token", &crate::redacted::Redacted(&self.token))
            .finish()
    }
}

/// Confirm an email address with the token from the verification mail, and log
/// the user in.
///
/// Unknown, used and expired tokens all answer the same 404.
#[utoipa::path(
    post,
    tags=["command", "user"],
    path="/verify_email",
    responses(
        (status=200, content_type="application/json", body=VerifyMailResponse),
        (status=404, content_type="application/json", body=ClientError, description="Unknown, used or expired token"),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db, jwt_config))]
#[axum::debug_handler]
pub async fn verify_email(
    Extension(db): Extension<ReloadableSqlite>,
    Extension(jwt_config): Extension<Arc<JWTConfig>>,
    cookies: CookieJar,
    Json(body): Json<VerifyMailBody>,
) -> Result<(CookieJar, Json<VerifyMailResponse>), HttpError> {
    info!("Verifying email");
    let db = db.get().await.clone();
    let mut tx = begin_write(&db).await?;
    let user = sqlx::query!(
        r#"
        SELECT user_id as "user_id!: UserId", created_at as "created_at!: time::OffsetDateTime"
        FROM mail_verification WHERE id = ?
        "#,
        body.token
    )
    .fetch_optional(&mut *tx)
    .await?
    .filter(|token| time::OffsetDateTime::now_utc() - token.created_at < LINK_LIFETIME)
    .ok_or_else(|| {
        HttpError::NotFoundMessage(
            "Der Link wurde schon verwendet oder ist abgelaufen. Falls deine Adresse noch \
             nicht bestätigt ist, melde dich an und fordere auf der Startseite eine neue \
             Bestätigungsmail an."
                .to_string(),
        )
    })?;
    sqlx::query!(
        r#"UPDATE users SET email_verification = 'verified' WHERE id = ?"#,
        user.user_id
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query!(
        r#"DELETE FROM mail_verification WHERE user_id = ?"#,
        user.user_id
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    info!("Verified user: {:?}", user.user_id);
    Ok((
        jwt_config
            .add_jwt_cookie(cookies, user.user_id)
            .map_err(|e| {
                tracing::error!("Failed to add JWT cookie: {:?}", e);
                HttpError::InvalidCredentials
            })?,
        Json(VerifyMailResponse {
            user_id: user.user_id,
        }),
    ))
}
