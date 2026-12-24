use crate::ids::RiderId;
use crate::live::{LiveBus, Topic};
use axum::{Extension, Json, http::StatusCode};
use serde::{Deserialize, Serialize};
use tracing::instrument;
use utoipa::ToSchema;

use crate::{
    groups::ensure_rider_access,
    http_server::{ClientError, HttpError, extractor::auth::Auth},
    reloadable_sqlite::{ReloadableSqlite, begin_write},
    rider_registration::{self, LinkedJudgeChoice},
    system_status::Capabilities,
};

#[derive(Debug, Serialize, ToSchema)]
pub struct DeleteRiderResponse {}

#[derive(Debug, Deserialize, ToSchema)]
pub struct DeleteRiderBody {
    rider_id: RiderId,
    /// What happens to the judge linked to the rider. Needed (409 without)
    /// if there is one, ignored otherwise. `delete` also needs the right to
    /// change judges.
    #[serde(default)]
    linked_judge: Option<LinkedJudgeChoice>,
}

/// Delete a rider.
///
/// Only the rider's club (or an admin) can delete them. Their single and
/// pair acts are deleted too; the partner is left with a pair request. Groups
/// keep their other riders.
#[utoipa::path(
    post,
    tags=["command", "club"],
    path="/delete_rider",
    request_body=DeleteRiderBody,
    responses(
        (status=200, content_type="application/json", body=DeleteRiderResponse),
        (status=400, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=409, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db, live))]
#[axum::debug_handler]
pub async fn delete_rider(
    Extension(db): Extension<ReloadableSqlite>,
    Extension(live): Extension<LiveBus>,
    auth: Auth,
    capabilities: Capabilities,
    Json(body): Json<DeleteRiderBody>,
) -> Result<Json<DeleteRiderResponse>, HttpError> {
    if !capabilities.can_register_rider {
        return Err(HttpError::StatusCode(StatusCode::FORBIDDEN));
    }
    let db = db.get().await.clone();
    let mut transaction = begin_write(&db).await?;
    ensure_rider_access(&mut transaction, &auth, body.rider_id).await?;

    if body.linked_judge == Some(LinkedJudgeChoice::Delete)
        && !capabilities.can_register_judge
        && rider_registration::linked_judge_counts(&mut transaction, body.rider_id)
            .await?
            .is_some()
    {
        return Err(HttpError::ForbiddenMessage(
            "Die Jurymeldung ist geschlossen. Die JurorIn kann nur behalten werden.".into(),
        ));
    }
    rider_registration::delete_rider(&mut transaction, body.rider_id, body.linked_judge).await?;

    transaction.commit().await?;
    live.publish(Topic::Timeplan);
    live.publish(Topic::Startlist);
    live.publish(Topic::CheckIn);

    Ok(Json(DeleteRiderResponse {}))
}
