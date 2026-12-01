use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use tracing::{info, instrument};
use utoipa::ToSchema;

use crate::{
    http_server::{ClientError, HttpError, extractor::auth::Granted},
    ids::{JudgeId, JurySessionId},
    jury::{JudgeTask, JuryEnabled},
    jury_sessions,
    reloadable_sqlite::{ReloadableSqlite, begin_write},
    roles::permit,
};

#[derive(Debug, Serialize, ToSchema)]
pub struct SubstituteReserveResponse {}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SubstituteReserveBody {
    /// The Durchgang.
    pub session_id: JurySessionId,
    /// The task and number of the regular seat whose judge is missing.
    pub task: JudgeTask,
    pub seat: i64,
    /// The reserve to bring in, who must sit on a reserve seat of the
    /// Durchgang; absent or `null`: the reserve of the lowest reserve seat
    /// of the same task.
    #[serde(default)]
    pub reserve_judge_id: Option<JudgeId>,
}

/// "Fehlt, Ersatz einsetzen": mark the judge on a regular seat of a Durchgang
/// absent and move a reserve into that seat, in one transaction. The reserve
/// seat becomes free again. Refused if the seat is empty, there is no such
/// reserve, or the reserve may not judge the seat's task. Jury lead.
#[utoipa::path(
    post,
    tags=["command", "jury"],
    path="/substitute_reserve",
    request_body=SubstituteReserveBody,
    responses(
        (status=200, content_type="application/json", body=SubstituteReserveResponse),
        (status=403, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
        (status=409, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db))]
#[axum::debug_handler]
pub async fn substitute_reserve(
    _jury: JuryEnabled,
    Extension(db): Extension<ReloadableSqlite>,
    _: Granted<permit::ManageJury>,
    Json(body): Json<SubstituteReserveBody>,
) -> Result<Json<SubstituteReserveResponse>, HttpError> {
    let db = db.get().await.clone();
    let mut transaction = begin_write(&db).await?;
    info!(
        "Substituting {:?} {} of jury session {} with a reserve",
        body.task, body.seat, body.session_id
    );
    jury_sessions::substitute_reserve(
        &mut transaction,
        body.session_id,
        body.task,
        body.seat,
        body.reserve_judge_id,
    )
    .await?;
    transaction.commit().await?;
    Ok(Json(SubstituteReserveResponse {}))
}
