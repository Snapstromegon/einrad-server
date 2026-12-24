use std::sync::Arc;

use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use tracing::{info, instrument};
use utoipa::ToSchema;

use crate::{
    http_server::{ClientError, HttpError, HttpServerOptions, extractor::auth::Granted},
    live::{Event, LiveBus},
    reloadable_sqlite::ReloadableSqlite,
    roles::permit,
};

#[derive(Debug, Deserialize, ToSchema)]
pub struct SetRackInChargeBody {
    in_charge: bool,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SetRackInChargeResponse {}

/// Hands the event over to the rack in the hall, or takes it back. While the
/// rack is in charge this server refuses changes and shows the plan the rack
/// pushes; taking it back forgets that plan. Only a server with a rack token
/// can hand over. Systemadmin only.
#[utoipa::path(
    post,
    tags=["command", "admin"],
    path="/set_rack_in_charge",
    request_body=SetRackInChargeBody,
    responses(
        (status=200, content_type="application/json", body=SetRackInChargeResponse),
        (status=400, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db, options, live))]
pub async fn set_rack_in_charge(
    Extension(db): Extension<ReloadableSqlite>,
    Extension(options): Extension<Arc<HttpServerOptions>>,
    Extension(live): Extension<LiveBus>,
    _: Granted<permit::ManageSystem>,
    Json(body): Json<SetRackInChargeBody>,
) -> Result<Json<SetRackInChargeResponse>, HttpError> {
    if body.in_charge && !options.rack.accepts_pushes() {
        return Err(HttpError::BadRequestMessage(
            "Auf diesem Server ist kein Rack-Token eingerichtet.".into(),
        ));
    }
    let db = db.get().await.clone();
    let statement = if body.in_charge {
        "INSERT INTO rack_takeover (id) VALUES (1) ON CONFLICT DO NOTHING"
    } else {
        "DELETE FROM rack_takeover"
    };
    sqlx::query(statement).execute(&db).await?;
    // What visitors see and what may be changed differs now.
    live.publish(Event::Resync);
    info!("The rack in the hall is in charge: {}", body.in_charge);
    Ok(Json(SetRackInChargeResponse {}))
}
