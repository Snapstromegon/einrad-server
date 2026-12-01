use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use tracing::{info, instrument};
use utoipa::ToSchema;

use crate::{
    http_server::{ClientError, HttpError, extractor::auth::Granted},
    ids::JuryAssignmentId,
    jury::JuryEnabled,
    jury_sessions,
    reloadable_sqlite::{ReloadableSqlite, begin_write},
    roles::permit,
};

#[derive(Debug, Serialize, ToSchema)]
pub struct SetAssignmentAbsentResponse {}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SetAssignmentAbsentBody {
    pub assignment_id: JuryAssignmentId,
    /// `true`: the judge is missing; `false`: takes the mark back.
    pub absent: bool,
}

/// Mark an assignment of the Juryplan absent ("fehlt"), reserves included,
/// or take the mark back. An absent row stays as history, no longer occupies
/// its seat, is left out of the published plan and doesn't block seating the
/// judge again in the Durchgang. Taking the mark back is refused (409) if the
/// seat is taken or the judge sits elsewhere in the Durchgang. Jury lead.
#[utoipa::path(
    post,
    tags=["command", "jury"],
    path="/set_assignment_absent",
    request_body=SetAssignmentAbsentBody,
    responses(
        (status=200, content_type="application/json", body=SetAssignmentAbsentResponse),
        (status=403, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
        (status=409, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db))]
#[axum::debug_handler]
pub async fn set_assignment_absent(
    _jury: JuryEnabled,
    Extension(db): Extension<ReloadableSqlite>,
    _: Granted<permit::ManageJury>,
    Json(body): Json<SetAssignmentAbsentBody>,
) -> Result<Json<SetAssignmentAbsentResponse>, HttpError> {
    let db = db.get().await.clone();
    let mut transaction = begin_write(&db).await?;
    info!(
        "Marking jury assignment {} absent: {}",
        body.assignment_id, body.absent
    );
    jury_sessions::set_absent(&mut transaction, body.assignment_id, body.absent).await?;
    transaction.commit().await?;
    Ok(Json(SetAssignmentAbsentResponse {}))
}
