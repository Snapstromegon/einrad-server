use crate::ids::UserId;
use crate::live::{LiveBus, Topic};
use axum::{Extension, Json, http::StatusCode};
use serde::{Deserialize, Serialize};
use tracing::{info, instrument};
use utoipa::ToSchema;

use crate::{
    http_server::{ClientError, HttpError, extractor::auth::Granted},
    reloadable_sqlite::{ReloadableSqlite, begin_write},
    roles::{Permission, Role, permit},
};

#[derive(Debug, Serialize, ToSchema)]
pub struct SetUserRolesResponse {}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SetUserRolesBody {
    user_id: UserId,
    /// Every role the user holds afterwards.
    roles: Vec<Role>,
}

/// Grant a user exactly these roles.
///
/// Needs user management. Only a Systemadmin may touch a Systemadmin or grant
/// the role, and the last Systemadmin keeps it.
#[utoipa::path(
    post,
    tags=["command", "user"],
    path="/set_user_roles",
    request_body=SetUserRolesBody,
    responses(
        (status=200, content_type="application/json", body=SetUserRolesResponse),
        (status=403, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db, live))]
#[axum::debug_handler]
pub async fn set_user_roles(
    Extension(db): Extension<ReloadableSqlite>,
    Extension(live): Extension<LiveBus>,
    auth: Granted<permit::ManageUsers>,
    Json(body): Json<SetUserRolesBody>,
) -> Result<Json<SetUserRolesResponse>, HttpError> {
    let db = db.get().await.clone();
    let mut transaction = begin_write(&db).await?;

    let exists: Option<i64> = sqlx::query_scalar("SELECT 1 FROM users WHERE id = ?")
        .bind(body.user_id)
        .fetch_optional(&mut *transaction)
        .await?;
    exists.ok_or(HttpError::NotFound)?;

    let was_admin: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM user_roles WHERE user_id = ? AND role = 'system_admin')",
    )
    .bind(body.user_id)
    .fetch_one(&mut *transaction)
    .await?;
    let is_admin = body.roles.contains(&Role::SystemAdmin);
    if (was_admin || is_admin) && !auth.can(Permission::ManageSystem) {
        return Err(HttpError::StatusCode(StatusCode::FORBIDDEN));
    }
    if was_admin && !is_admin {
        let admins: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM user_roles WHERE role = 'system_admin'")
                .fetch_one(&mut *transaction)
                .await?;
        if admins <= 1 {
            return Err(HttpError::StatusCode(StatusCode::FORBIDDEN));
        }
    }

    sqlx::query("DELETE FROM user_roles WHERE user_id = ?")
        .bind(body.user_id)
        .execute(&mut *transaction)
        .await?;
    for role in &body.roles {
        sqlx::query("INSERT OR IGNORE INTO user_roles (user_id, role) VALUES (?, ?)")
            .bind(body.user_id)
            .bind(role)
            .execute(&mut *transaction)
            .await?;
    }

    transaction.commit().await?;
    live.publish(Topic::User(body.user_id));
    info!("Set the roles of user {} to {:?}", body.user_id, body.roles);
    Ok(Json(SetUserRolesResponse {}))
}
