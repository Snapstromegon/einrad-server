use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use tracing::{info, instrument};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    federation_representatives::contact_errors,
    http_server::{ClientError, HttpError, extractor::auth::Granted},
    reloadable_sqlite::{ReloadableSqlite, begin_write},
    roles::permit,
};

#[derive(Debug, Deserialize, ToSchema)]
pub struct SaveFederationRepresentativeBody {
    /// The person to change; without one a new person is added.
    id: Option<Uuid>,
    name: String,
    email: String,
    /// E.g. the federation they belong to; may be empty.
    #[serde(default)]
    label: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SaveFederationRepresentativeResponse {
    id: Uuid,
}

/// Adds or changes a federation representative (Verbandsvertreter) that
/// groups can contain. Each address once. Every group with the person, and
/// every event using such a group, gets the change. System.
#[utoipa::path(
    post,
    tags=["command", "video-qualification"],
    path="/save_federation_representative",
    request_body=SaveFederationRepresentativeBody,
    responses(
        (status=200, content_type="application/json", body=SaveFederationRepresentativeResponse),
        (status=400, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
        (status=409, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db))]
#[axum::debug_handler]
pub async fn save_federation_representative(
    Extension(db): Extension<ReloadableSqlite>,
    _: Granted<permit::ManageSystem>,
    Json(body): Json<SaveFederationRepresentativeBody>,
) -> Result<Json<SaveFederationRepresentativeResponse>, HttpError> {
    let name = body.name.trim();
    let email = body.email.trim();
    let label = body.label.trim();
    let errors = contact_errors([(name, email)]);
    if !errors.is_empty() {
        return Err(HttpError::BadRequestMessage(errors.join(" ")));
    }
    let db = db.get().await.clone();
    let mut tx = begin_write(&db).await?;
    let id = if let Some(id) = body.id {
        let changed = sqlx::query!(
            "UPDATE federation_representatives SET name = ?, email = ?, label = ? WHERE id = ?",
            name,
            email,
            label,
            id
        )
        .execute(&mut *tx)
        .await
        .map_err(address_clash)?;
        if changed.rows_affected() == 0 {
            return Err(HttpError::NotFound);
        }
        id
    } else {
        let id = Uuid::now_v7();
        sqlx::query!(
            "INSERT INTO federation_representatives (id, name, email, label) VALUES (?, ?, ?, ?)",
            id,
            name,
            email,
            label
        )
        .execute(&mut *tx)
        .await
        .map_err(address_clash)?;
        id
    };
    tx.commit().await?;
    info!("Saved federation representative {id}");
    Ok(Json(SaveFederationRepresentativeResponse { id }))
}

/// The UNIQUE constraint on the address is the rule; this words its violation.
fn address_clash(error: sqlx::Error) -> HttpError {
    match &error {
        sqlx::Error::Database(db) if db.is_unique_violation() => {
            HttpError::Conflict("Es gibt schon einen Verbandsvertreter mit dieser Adresse.".into())
        }
        _ => error.into(),
    }
}
