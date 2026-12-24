use crate::ids::{CategoryId, HeatId};
use std::sync::Arc;

use axum::{Extension, Json, extract::Query};
use sqlx::SqliteConnection;
use tracing::instrument;

use crate::{
    act_type::ActType,
    http_server::{ClientError, HttpError, HttpServerOptions, extractor::auth::Auth},
    rack,
    reloadable_sqlite::ReloadableSqlite,
};

#[derive(Debug, serde::Serialize, serde::Deserialize, utoipa::ToSchema)]
pub struct Category {
    id: CategoryId,
    name: String,
    description: Option<String>,
    /// The age on the determining day from which on riders belong to the
    /// category; `None` for no lower age. Fractions are months.
    min_age: Option<f64>,
    /// The age riders are under on the determining day; `None` for no
    /// upper age.
    under_age: Option<f64>,
    act_type: ActType,
    is_single_male: bool,
    order: Option<i64>,
    einfahrzeit_seconds: Option<i64>,
    act_duration_seconds: Option<i64>,
    judge_duration_seconds: Option<i64>,
    /// The heat it belongs to, if any, by id; clubs never pick it.
    heat_id: Option<HeatId>,
    /// The name of its heat.
    heat: Option<String>,
}

#[derive(Debug, serde::Deserialize, utoipa::IntoParams)]
pub struct ListCategoriesQuery {
    /// What the public start list shows: the rack's while it is in charge.
    #[serde(default)]
    public: bool,
}

/// Get information about a club.
#[utoipa::path(
    get,
    tags=["query"],
    path="/list_categories",
    params(ListCategoriesQuery),
    responses(
        (status=200, content_type="application/json", body=Vec<Category>),
        (status=404, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db, options))]
pub async fn list_categories(
    Extension(db): Extension<ReloadableSqlite>,
    Extension(options): Extension<Arc<HttpServerOptions>>,
    auth: Option<Auth>,
    Query(query): Query<ListCategoriesQuery>,
) -> Result<Json<Vec<Category>>, HttpError> {
    let db = db.get().await.clone();
    if query.public
        && let Some(plan) = rack::shown(&db, &options.rack).await?
        && let Some(plan) = plan.plan
    {
        return Ok(Json(plan.categories));
    }
    Ok(Json(load(&mut *db.acquire().await?).await?))
}

pub(crate) async fn load(db: &mut SqliteConnection) -> sqlx::Result<Vec<Category>> {
    sqlx::query_as!(
        Category,
        r#"
        SELECT id as "id!: CategoryId", name as "name!", description, min_age, under_age, act_type as "act_type: ActType", is_single_male, "order", einfahrzeit_seconds, act_duration_seconds, judge_duration_seconds, heat_id as "heat_id: HeatId", (SELECT name FROM heats WHERE heats.id = categories.heat_id) as heat
        FROM categories ORDER BY "order" ASC
        "#
    )
    .fetch_all(db)
    .await
}
