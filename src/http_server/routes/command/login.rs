use crate::ids::UserId;
use crate::redacted::Redacted;
use std::sync::Arc;

use axum::{Extension, Json};
use axum_extra::extract::CookieJar;
use password_auth::verify_password;
use serde::{Deserialize, Serialize};
use tracing::instrument;
use utoipa::ToSchema;

use crate::{
    http_server::{ClientError, HttpError},
    jwt::JWTConfig,
    reloadable_sqlite::ReloadableSqlite,
};

#[derive(Debug, Serialize, ToSchema)]
pub struct LoginResponse {
    user_id: UserId,
}

#[derive(Deserialize, ToSchema)]
pub struct LoginBody {
    password: String,
    email: String,
}

impl std::fmt::Debug for LoginBody {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LoginBody")
            .field("password", &Redacted(&self.password))
            .field("email", &self.email)
            .finish()
    }
}

/// Log in with email and password.
///
/// Sets the `jwt` cookie. An unknown email and a wrong password both answer 401.
#[utoipa::path(
    post,
    tags=["command", "user"],
    path="/login",
    request_body=LoginBody,
    responses(
        (status=200, content_type="application/json", body=LoginResponse),
        (status=401, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db))]
#[axum::debug_handler]
pub async fn login(
    Extension(db): Extension<ReloadableSqlite>,
    cookies: CookieJar,
    Extension(jwt_config): Extension<Arc<JWTConfig>>,
    Json(body): Json<LoginBody>,
) -> Result<(CookieJar, Json<LoginResponse>), HttpError> {
    let jwt_config = jwt_config.as_ref().clone();
    let db = db.get().await.clone();
    let user = sqlx::query!(
        r#"
        SELECT id as "id!: UserId", password FROM users WHERE email = ?
        "#,
        body.email,
    )
    .fetch_one(&db)
    .await
    .map_err(|e| {
        tracing::error!("Failed to find user: {:?}", e);
        HttpError::InvalidCredentials
    })?;

    // Verifying is slow on purpose, so not on an async worker.
    let password_matches =
        tokio::task::spawn_blocking(move || verify_password(body.password, &user.password).is_ok())
            .await
            .map_err(|e| {
                tracing::error!("Password check failed to run: {:?}", e);
                HttpError::InternalServerError
            })?;

    if password_matches {
        Ok((
            jwt_config.add_jwt_cookie(cookies, user.id).map_err(|e| {
                tracing::error!("Failed to add JWT cookie: {:?}", e);
                HttpError::InvalidCredentials
            })?,
            Json(LoginResponse { user_id: user.id }),
        ))
    } else {
        Err(HttpError::InvalidCredentials)
    }
}
