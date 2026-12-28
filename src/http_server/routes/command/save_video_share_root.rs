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
    video_applications::parse_share_link,
};

#[derive(Deserialize, ToSchema)]
pub struct SaveVideoShareRootBody {
    /// The system's share roots (system admin) or the event's.
    pub(super) scope: Scope,
    /// The entry to change; without one a new entry is created.
    pub(super) id: Option<Uuid>,
    /// The share's public link, e.g. `https://cloud.example.org/s/AbC123`;
    /// the server splits it into instance and token.
    share_link: String,
    /// The share's password; write-only. `None` keeps the stored one, with
    /// `clear_password` it is removed.
    password: Option<String>,
    #[serde(default)]
    pub(super) clear_password: bool,
    /// For a share that disallows downloads: the profile and its user folder
    /// the share maps to; both or neither.
    pub(super) profile_id: Option<Uuid>,
    folder_path: Option<String>,
}

impl std::fmt::Debug for SaveVideoShareRootBody {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SaveVideoShareRootBody")
            .field("scope", &self.scope)
            .field("id", &self.id)
            .field("share_link", &Redacted(&self.share_link))
            .field("password", &Redacted(&self.password))
            .field("profile_id", &self.profile_id)
            .field("folder_path", &self.folder_path)
            .finish()
    }
}

/// A share root's form values, checked.
pub(super) struct ShareRootInput {
    pub instance_url: String,
    pub token: String,
    pub folder: Option<String>,
    pub password: Option<String>,
}

impl SaveVideoShareRootBody {
    /// Splits the link and checks that a profile comes with its folder.
    pub(super) fn validate(&self) -> Result<ShareRootInput, HttpError> {
        let (instance_url, token) = parse_share_link(&self.share_link).ok_or_else(|| {
            HttpError::BadRequestMessage(
                "Gib den Link der Freigabe an, z. B. https://cloud.example.org/s/AbC123.".into(),
            )
        })?;
        let folder = self
            .folder_path
            .as_deref()
            .map(str::trim)
            .filter(|f| !f.is_empty())
            .map(str::to_string);
        if self.profile_id.is_some() != folder.is_some() {
            return Err(HttpError::BadRequestMessage(
                "Profil und Ordner gehören zusammen: gib beide an oder keins von beiden.".into(),
            ));
        }
        Ok(ShareRootInput {
            instance_url,
            token,
            folder,
            password: self.password.clone().filter(|p| !p.is_empty()),
        })
    }
}

pub(super) fn password_again() -> HttpError {
    HttpError::BadRequestMessage("Bei geändertem Link braucht es das Passwort erneut.".into())
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SaveVideoShareRootResponse {
    id: Uuid,
}

/// Creates or changes a public share root (the share's link, password), optionally mapped to a profile's user folder for shares that
/// disallow downloads. The password is write-only. Event entries: admin and
/// either kind of profile; system entries: system admin and system profiles.
#[utoipa::path(
    post,
    tags=["command", "video-qualification"],
    path="/save_video_share_root",
    request_body=SaveVideoShareRootBody,
    responses(
        (status=200, content_type="application/json", body=SaveVideoShareRootResponse),
        (status=400, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
        (status=409, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db, body))]
#[axum::debug_handler]
pub async fn save_video_share_root(
    Extension(db): Extension<ReloadableSqlite>,
    granted: Granted<permit::ManageCompetition>,
    Json(body): Json<SaveVideoShareRootBody>,
) -> Result<Json<SaveVideoShareRootResponse>, HttpError> {
    body.scope.ensure_may_edit(&granted)?;
    let ShareRootInput {
        instance_url,
        token,
        folder,
        password,
    } = body.validate()?;
    let db = db.get().await.clone();
    let mut tx = begin_write(&db).await?;
    // The foreign key needs the profile's scope next to its id.
    let profile_scope = match body.profile_id {
        Some(profile_id) => Some(
            sqlx::query_scalar!(
                r#"SELECT scope as "scope: Scope" FROM nextcloud_profiles WHERE id = ?"#,
                profile_id
            )
            .fetch_optional(&mut *tx)
            .await?
            .ok_or_else(|| HttpError::BadRequestMessage("Das Profil gibt es nicht.".into()))?,
        ),
        None => None,
    };
    // The stored password only ever goes to the share it was typed for.
    if let Some(id) = body.id
        && password.is_none()
        && !body.clear_password
    {
        let moved = sqlx::query_scalar!(
            r#"SELECT password IS NOT NULL AND (instance_url <> ? OR share_token <> ?)
                as "moved!: bool"
            FROM video_share_roots WHERE id = ? AND scope = ?"#,
            instance_url,
            token,
            id,
            body.scope
        )
        .fetch_optional(&mut *tx)
        .await?;
        if moved == Some(true) {
            return Err(password_again());
        }
    }
    let id = if let Some(id) = body.id {
        let changed = sqlx::query!(
            "UPDATE video_share_roots SET instance_url = ?, share_token = ?,
                password = CASE WHEN ? THEN NULL ELSE COALESCE(?, password) END,
                profile_id = ?, profile_scope = ?, folder_path = ? WHERE id = ? AND scope = ?",
            instance_url,
            token,
            body.clear_password,
            password,
            body.profile_id,
            profile_scope,
            folder,
            id,
            body.scope
        )
        .execute(&mut *tx)
        .await
        .map_err(constraint_error)?;
        if changed.rows_affected() == 0 {
            return Err(HttpError::NotFound);
        }
        id
    } else {
        let id = Uuid::now_v7();
        sqlx::query!(
            "INSERT INTO video_share_roots
                (id, scope, instance_url, share_token, password, profile_id, profile_scope,
                 folder_path)
            VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            id,
            body.scope,
            instance_url,
            token,
            password,
            body.profile_id,
            profile_scope,
            folder
        )
        .execute(&mut *tx)
        .await
        .map_err(constraint_error)?;
        id
    };
    tx.commit().await?;
    info!("Saved video share root {id}");
    Ok(Json(SaveVideoShareRootResponse { id }))
}

/// The UNIQUE, FOREIGN KEY and CHECK constraints are the rules; this words them.
fn constraint_error(error: sqlx::Error) -> HttpError {
    match &error {
        sqlx::Error::Database(db) if db.is_unique_violation() => {
            HttpError::Conflict("Diese Freigabe ist schon eingetragen.".into())
        }
        sqlx::Error::Database(db) if db.is_foreign_key_violation() => {
            HttpError::BadRequestMessage("Das Profil gibt es nicht.".into())
        }
        sqlx::Error::Database(db) if db.is_check_violation() => HttpError::BadRequestMessage(
            "Eine Freigabe des Systems kann nur ein Profil des Systems verwenden.".into(),
        ),
        _ => error.into(),
    }
}
