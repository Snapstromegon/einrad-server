use crate::email_verification::EmailVerification;
use crate::ids::{ClubId, UserId};
use axum::{Extension, Json};
use tracing::instrument;

use crate::{
    http_server::{ClientError, HttpError, extractor::auth::Granted, routes::http_types::User},
    reloadable_sqlite::ReloadableSqlite,
    roles::{self, permit},
};

/// List all users.
#[utoipa::path(
    get,
    tags=["query", "club"],
    path="/list_users",
    responses(
        (status=200, content_type="application/json", body=Vec<User>),
        (status=401, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db))]
pub async fn list_users(
    Extension(db): Extension<ReloadableSqlite>,
    _: Granted<permit::ManageUsers>,
) -> Result<Json<Vec<User>>, HttpError> {
    let db = db.get().await.clone();
    let mut roles = roles::all_roles(&db).await?;
    let users = sqlx::query!(
        r#"
        SELECT id as "id!: UserId", club_id as "club_id: ClubId", name, email, email_verification as "email_verification: EmailVerification" FROM users
        "#
    )
    .fetch_all(&db)
    .await?
    .into_iter()
    .map(|user| {
        let roles = roles.remove(&user.id).unwrap_or_default();
        User {
            id: user.id,
            name: user.name,
            email: user.email,
            email_verified: user.email_verification.is_verified(),
            email_verification: user.email_verification,
            roles,
            club_id: user.club_id,
        }
    })
    .collect();
    Ok(Json(users))
}
