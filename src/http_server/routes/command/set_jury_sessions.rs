use axum::{Extension, Json};
use serde::Deserialize;
use tracing::{info, instrument};
use utoipa::ToSchema;

use crate::{
    http_server::{ClientError, HttpError, extractor::auth::Granted},
    ids::JuryUnitId,
    jury::{JuryEnabled, JuryUnitKind},
    jury_sessions::{self, DeleteAssignment, KeepAssignment, SessionSplit, SplitResult},
    reloadable_sqlite::{ReloadableSqlite, begin_write},
    roles::permit,
};

#[derive(Debug, Deserialize, ToSchema)]
pub struct SetJurySessionsBody {
    pub kind: JuryUnitKind,
    /// The heat's or the final's id.
    pub id: JuryUnitId,
    /// The unit's Durchgänge (jury sessions), each with its categories.
    /// Every category of the unit is in exactly one. A listed `id` keeps that
    /// Durchgang's assignments and overrides; without an `id` it is new; the
    /// unit's Durchgänge that are not listed are removed (merged).
    pub sessions: Vec<SessionSplit>,
    /// What a merge keeps, each with its seat: of the removed Durchgänge,
    /// which move to the listed Durchgang that receives most of the removed
    /// one's categories, and of that Durchgang itself, on their present seat.
    /// Empty when no Durchgang is removed.
    pub keep_assignments: Vec<KeepAssignment>,
    /// What a merge deletes, each with why. Every assignment of these
    /// Durchgänge is in exactly one of the two lists. An absent one of a
    /// removed Durchgang can only be deleted, with the reason `absent`; one of
    /// the remaining Durchgang is not listed.
    pub delete_assignments: Vec<DeleteAssignment>,
}

/// Split a jury unit into Durchgänge (jury sessions) or merge them again,
/// in one step. A merge that would seat a judge twice in a Double jury, or
/// whose seats don't match the current plan, is
/// refused (409). Jury lead.
#[utoipa::path(
    post,
    tags=["command", "jury"],
    path="/set_jury_sessions",
    request_body=SetJurySessionsBody,
    responses(
        (status=200, content_type="application/json", body=SplitResult),
        (status=400, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
        (status=409, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db))]
#[axum::debug_handler]
pub async fn set_jury_sessions(
    _jury: JuryEnabled,
    Extension(db): Extension<ReloadableSqlite>,
    _: Granted<permit::ManageJury>,
    Json(body): Json<SetJurySessionsBody>,
) -> Result<Json<SplitResult>, HttpError> {
    let db = db.get().await.clone();
    let mut transaction = begin_write(&db).await?;
    info!(
        "Setting the sessions of jury unit {:?} {}",
        body.kind, body.id
    );
    let result = jury_sessions::set_sessions(
        &mut transaction,
        body.kind,
        body.id,
        body.sessions,
        body.keep_assignments,
        body.delete_assignments,
    )
    .await?;
    transaction.commit().await?;
    Ok(Json(result))
}
