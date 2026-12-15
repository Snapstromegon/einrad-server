use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use tracing::{info, instrument};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    http_server::{ClientError, HttpError, extractor::auth::Granted},
    reloadable_sqlite::{ReloadableSqlite, begin_write},
    roles::permit,
};

#[derive(Debug, Deserialize, ToSchema)]
pub struct SaveFederationRepresentativeGroupBody {
    /// The group to change; without one a new group is created.
    id: Option<Uuid>,
    name: String,
    /// Ids of kept representatives; replaces the members as a whole.
    #[schema(value_type = Vec<String>, format = Uuid)]
    members: Vec<Uuid>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SaveFederationRepresentativeGroupResponse {
    id: Uuid,
}

/// Creates or changes a group of federation representatives
/// (Verbandsvertreter) that events can use for their video qualification. A
/// person can be in several groups. Events using it get the change too.
/// System.
#[utoipa::path(
    post,
    tags=["command", "video-qualification"],
    path="/save_federation_representative_group",
    request_body=SaveFederationRepresentativeGroupBody,
    responses(
        (status=200, content_type="application/json", body=SaveFederationRepresentativeGroupResponse),
        (status=400, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
        (status=409, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db))]
#[axum::debug_handler]
pub async fn save_federation_representative_group(
    Extension(db): Extension<ReloadableSqlite>,
    _: Granted<permit::ManageSystem>,
    Json(body): Json<SaveFederationRepresentativeGroupBody>,
) -> Result<Json<SaveFederationRepresentativeGroupResponse>, HttpError> {
    let name = body.name.trim().to_string();
    if name.is_empty() {
        return Err(HttpError::BadRequestMessage(
            "Die Gruppe braucht einen Namen.".into(),
        ));
    }
    let db = db.get().await.clone();
    let mut tx = begin_write(&db).await?;
    let id = if let Some(id) = body.id {
        let changed = sqlx::query!(
            "UPDATE federation_representative_groups SET name = ? WHERE id = ?",
            name,
            id
        )
        .execute(&mut *tx)
        .await
        .map_err(name_clash)?;
        if changed.rows_affected() == 0 {
            return Err(HttpError::NotFound);
        }
        id
    } else {
        let id = Uuid::now_v7();
        sqlx::query!(
            "INSERT INTO federation_representative_groups (id, name) VALUES (?, ?)",
            id,
            name
        )
        .execute(&mut *tx)
        .await
        .map_err(name_clash)?;
        id
    };
    // The members are replaced as a whole.
    sqlx::query!(
        "DELETE FROM federation_representative_group_members WHERE group_id = ?",
        id
    )
    .execute(&mut *tx)
    .await?;
    for member in &body.members {
        // `OR IGNORE` drops a repeated id; the foreign key still refuses
        // unknown ones.
        sqlx::query!(
            "INSERT OR IGNORE INTO federation_representative_group_members (group_id, representative_id)
            VALUES (?, ?)",
            id,
            member,
        )
        .execute(&mut *tx)
        .await
        .map_err(|e| match &e {
            sqlx::Error::Database(db) if db.is_foreign_key_violation() => HttpError::BadRequestMessage(
                "Ein gewählter Verbandsvertreter existiert nicht mehr.".into(),
            ),
            _ => e.into(),
        })?;
    }
    tx.commit().await?;
    info!("Saved federation representative group {id}");
    Ok(Json(SaveFederationRepresentativeGroupResponse { id }))
}

/// The UNIQUE constraint on the name is the rule; this words its violation.
fn name_clash(error: sqlx::Error) -> HttpError {
    match &error {
        sqlx::Error::Database(db) if db.is_unique_violation() => {
            HttpError::Conflict("Es gibt schon eine Gruppe mit diesem Namen.".into())
        }
        _ => error.into(),
    }
}
