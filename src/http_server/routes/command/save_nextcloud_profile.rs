use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use tracing::{info, instrument};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    http_server::{
        ClientError, HttpError, extractor::auth::Granted,
        routes::command::edit_video_qualification_settings::Scope,
    },
    redacted::Redacted,
    reloadable_sqlite::{ReloadableSqlite, begin_write},
    roles::permit,
    utils::is_http_url,
};

#[derive(Deserialize, ToSchema)]
pub struct SaveNextcloudProfileBody {
    /// The system's profiles (system admin) or the event's.
    pub(super) scope: Scope,
    /// The profile to change; without one a new profile is created.
    pub(super) id: Option<Uuid>,
    name: String,
    instance_url: String,
    /// The dedicated read-only WebDAV account.
    username: String,
    /// The app password; write-only. Left out when changing a profile, the
    /// stored one stays, unless the URL or the username changes.
    app_password: Option<String>,
}

impl std::fmt::Debug for SaveNextcloudProfileBody {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SaveNextcloudProfileBody")
            .field("scope", &self.scope)
            .field("id", &self.id)
            .field("name", &self.name)
            .field("instance_url", &self.instance_url)
            .field("username", &self.username)
            .field("app_password", &Redacted(&self.app_password))
            .finish()
    }
}

/// A profile's form values, checked and trimmed.
pub(super) struct ProfileInput {
    pub name: String,
    pub instance_url: String,
    pub username: String,
    pub password: Option<String>,
}

impl SaveNextcloudProfileBody {
    pub(super) fn validate(&self) -> Result<ProfileInput, HttpError> {
        let name = self.name.trim().to_string();
        let instance_url = self.instance_url.trim().trim_end_matches('/').to_string();
        let username = self.username.trim().to_string();
        if name.is_empty() || username.is_empty() {
            return Err(HttpError::BadRequestMessage(
                "Name und Benutzername dürfen nicht leer sein.".into(),
            ));
        }
        if !is_http_url(&instance_url) {
            return Err(HttpError::BadRequestMessage(
                "Die Nextcloud-URL muss eine http(s)-URL sein.".into(),
            ));
        }
        Ok(ProfileInput {
            name,
            instance_url,
            username,
            password: self.app_password.clone().filter(|p| !p.is_empty()),
        })
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SaveNextcloudProfileResponse {
    id: Uuid,
}

/// Creates or changes a named Nextcloud WebDAV profile (instance URL, a
/// read-only account and its app password). The password is write-only: it is
/// never returned. Event profiles: admin; system profiles: system admin.
#[utoipa::path(
    post,
    tags=["command", "video-qualification"],
    path="/save_nextcloud_profile",
    request_body=SaveNextcloudProfileBody,
    responses(
        (status=200, content_type="application/json", body=SaveNextcloudProfileResponse),
        (status=400, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
        (status=409, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db, body))]
#[axum::debug_handler]
pub async fn save_nextcloud_profile(
    Extension(db): Extension<ReloadableSqlite>,
    granted: Granted<permit::ManageCompetition>,
    Json(body): Json<SaveNextcloudProfileBody>,
) -> Result<Json<SaveNextcloudProfileResponse>, HttpError> {
    body.scope.ensure_may_edit(&granted)?;
    let ProfileInput {
        name,
        instance_url,
        username,
        password,
    } = body.validate()?;
    let db = db.get().await.clone();
    let mut tx = begin_write(&db).await?;
    let id = if let Some(id) = body.id {
        // The stored password only ever goes to the address it was typed for.
        if password.is_none() {
            let moved = sqlx::query_scalar!(
                r#"SELECT instance_url <> ? OR username <> ? as "moved!: bool"
                FROM nextcloud_profiles WHERE id = ? AND scope = ?"#,
                instance_url,
                username,
                id,
                body.scope
            )
            .fetch_optional(&mut *tx)
            .await?;
            if moved == Some(true) {
                return Err(password_again());
            }
        }
        let changed = sqlx::query!(
            "UPDATE nextcloud_profiles SET name = ?, instance_url = ?, username = ?,
                app_password = COALESCE(?, app_password) WHERE id = ? AND scope = ?",
            name,
            instance_url,
            username,
            password,
            id,
            body.scope
        )
        .execute(&mut *tx)
        .await
        .map_err(name_clash)?;
        if changed.rows_affected() == 0 {
            return Err(HttpError::NotFound);
        }
        id
    } else {
        let password = password.ok_or_else(|| {
            HttpError::BadRequestMessage("Ein neues Profil braucht ein App-Passwort.".into())
        })?;
        let id = Uuid::now_v7();
        sqlx::query!(
            "INSERT INTO nextcloud_profiles (id, scope, name, instance_url, username, app_password)
            VALUES (?, ?, ?, ?, ?, ?)",
            id,
            body.scope,
            name,
            instance_url,
            username,
            password
        )
        .execute(&mut *tx)
        .await
        .map_err(name_clash)?;
        id
    };
    tx.commit().await?;
    info!("Saved Nextcloud profile {id}");
    Ok(Json(SaveNextcloudProfileResponse { id }))
}

pub(super) fn password_again() -> HttpError {
    HttpError::BadRequestMessage(
        "Bei geänderter URL oder geändertem Benutzernamen braucht es das App-Passwort erneut."
            .into(),
    )
}

/// The UNIQUE constraint on the name is the rule; this words its violation.
fn name_clash(error: sqlx::Error) -> HttpError {
    match &error {
        sqlx::Error::Database(db) if db.is_unique_violation() => {
            HttpError::Conflict("Es gibt schon ein Profil mit diesem Namen.".into())
        }
        _ => error.into(),
    }
}
