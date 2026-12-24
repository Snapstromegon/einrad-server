use std::sync::Arc;

use crate::ids::{ActId, CategoryId, RiderId};
use axum::{Extension, Json, http::StatusCode};
use sqlx::{Connection, SqliteConnection};
use tracing::instrument;

use crate::{
    act_type::ActType,
    http_server::{
        ClientError, HttpError, HttpServerOptions, extractor::startlist::StartlistAccess,
    },
    rack,
    reloadable_sqlite::ReloadableSqlite,
    timeplan::{self, Start},
};

#[derive(Debug, serde::Serialize, serde::Deserialize, utoipa::ToSchema, Clone)]
pub struct StartlistActParticipant {
    firstname: String,
    lastname: String,
    id: RiderId,
    club_name: String,
    /// Replacement riders (Ersatzfahrer) of a group.
    is_replacement: bool,
}

#[derive(Debug, serde::Serialize, serde::Deserialize, utoipa::ToSchema)]
pub struct StartlistAct {
    id: ActId,
    name: String,
    /// Group acts only.
    group_name: Option<String>,
    act_type: ActType,
    participants: Vec<StartlistActParticipant>,
    category_id: Option<CategoryId>,
    category: Option<String>,
    /// The category's age limits, for showing an age group (`U11`, `15+`).
    min_age: Option<f64>,
    under_age: Option<f64>,
    act_order: Option<i64>,
    category_order: Option<i64>,
    /// Event-wide, of its own run (a final has its own, see
    /// `predict_timeplan`); `null` only if it isn't planned.
    start_number: Option<i64>,
}

/// The public startlist: all acts with a category, in start order.
///
/// Public once an admin published it (403 before, except for the organizer
/// team), so it leaves out the riders' ages and club ids. While the rack in
/// the hall is in charge, it is the list the rack pushed (ADR 0044).
#[utoipa::path(
    get,
    tags=["query", "acts"],
    path="/startlist",
    responses(
        (status=200, content_type="application/json", body=Vec<StartlistAct>),
        (status=403, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db, options))]
pub async fn startlist(
    access: Option<StartlistAccess>,
    Extension(db): Extension<ReloadableSqlite>,
    Extension(options): Extension<Arc<HttpServerOptions>>,
) -> Result<Json<Vec<StartlistAct>>, HttpError> {
    let forbidden = HttpError::StatusCode(StatusCode::FORBIDDEN);
    let db = db.get().await.clone();
    if let Some(shown) = rack::shown(&db, &options.rack).await? {
        return Ok(Json(shown.plan.ok_or(forbidden)?.startlist));
    }
    access.ok_or(forbidden)?;
    Ok(Json(load(&mut *db.acquire().await?).await?))
}

pub(crate) async fn load(db: &mut SqliteConnection) -> sqlx::Result<Vec<StartlistAct>> {
    pub struct DBStartlistAct {
        id: ActId,
        name: String,
        group_name: Option<String>,
        act_type: ActType,
        participants: sqlx::types::Json<Vec<StartlistActParticipant>>,
        category_id: Option<CategoryId>,
        category: Option<String>,
        min_age: Option<f64>,
        under_age: Option<f64>,
        act_order: Option<i64>,
        category_order: Option<i64>,
    }
    impl From<DBStartlistAct> for StartlistAct {
        fn from(db_act: DBStartlistAct) -> Self {
            StartlistAct {
                id: db_act.id,
                name: db_act.name,
                group_name: db_act.group_name,
                act_type: db_act.act_type,
                participants: db_act.participants.0,
                category_id: db_act.category_id,
                category: db_act.category,
                min_age: db_act.min_age,
                under_age: db_act.under_age,
                act_order: db_act.act_order,
                category_order: db_act.category_order,
                start_number: None,
            }
        }
    }
    // One read transaction, so acts and numbers fit together.
    let mut tx = db.begin().await?;
    let numbers = timeplan::load(&mut tx).await?.start_numbers;
    let acts = sqlx::query_as!(
        DBStartlistAct,
        r#"
        SELECT
            view_act.id as "id!: ActId",
            view_act."order" as "act_order",
            categories."order" as "category_order",
            view_act.name,
            view_act.group_name,
            view_act.act_type as "act_type!: ActType",
            view_act.participants as "participants!: sqlx::types::Json<Vec<StartlistActParticipant>>",
            view_act.category_id as "category_id: CategoryId",
            view_act.category,
            categories.min_age,
            categories.under_age
        FROM view_act JOIN categories ON view_act.category_id = categories.id
        WHERE view_act.withdrawn_at IS NULL
        ORDER BY categories."order", view_act."order" ASC
        "#
    )
    .fetch_all(&mut *tx)
    .await?;
    Ok(acts
        .into_iter()
        .map(|db_act| {
            let start_number = numbers.get(&Start::Act(db_act.id)).copied();
            StartlistAct {
                start_number,
                ..db_act.into()
            }
        })
        .collect())
}
