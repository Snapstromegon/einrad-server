use axum::{Extension, Json};
use tracing::instrument;

use crate::{
    http_server::{ClientError, HttpError, extractor::jury_plan::JuryPlanAccess},
    jury::{self, JuryAssignment},
    jury_sessions::SessionDoubleJury,
    reloadable_sqlite::ReloadableSqlite,
};

#[derive(Debug, serde::Serialize, utoipa::ToSchema)]
pub struct PublicJuryAssignment {
    pub judge_name: String,
    /// The club the judge belongs to, shown below the name on the printed plan.
    pub club_name: String,
    pub assignment: JuryAssignment,
}

#[derive(Debug, serde::Serialize, utoipa::ToSchema)]
pub struct PublicJuryPlan {
    #[serde(with = "time::serde::rfc3339::option")]
    pub published_at: Option<time::OffsetDateTime>,
    pub assignments: Vec<PublicJuryAssignment>,
    pub sessions: Vec<PublicJurySession>,
}

#[derive(Debug, serde::Serialize, utoipa::ToSchema)]
pub struct PublicJurySession {
    pub unit_id: crate::ids::JuryUnitId,
    pub session_id: crate::ids::JurySessionId,
    pub unit_name: String,
    pub session_label: String,
    /// The planned day and start of the Durchgang's block (`YYYY-MM-DD`), when
    /// the timeplan places it.
    pub day: Option<String>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub starts_at: Option<time::OffsetDateTime>,
    pub needed_technical: i64,
    pub needed_performance: i64,
    pub needed_dismounts: i64,
    pub reserve_technical: i64,
    pub reserve_performance: i64,
    pub reserve_dismounts: i64,
    /// The Double jury the Durchgang is in.
    pub double_jury: Option<SessionDoubleJury>,
}

/// The public, complete Juryplan.
#[utoipa::path(
    get,
    tags=["query", "jury"],
    path="/juryplan",
    responses(
        (status=200, content_type="application/json", body=PublicJuryPlan),
        (status=403, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db))]
pub async fn juryplan(
    _: JuryPlanAccess,
    Extension(db): Extension<ReloadableSqlite>,
) -> Result<Json<PublicJuryPlan>, HttpError> {
    let db = db.get().await.clone();
    let mut conn = db.acquire().await?;
    let published_at = jury::plan_published_at(&mut conn).await?;
    let judges = jury::list_judges(&mut conn, None).await?;
    drop(conn);
    let assignments = jury::plan_assignments(&db, None, false).await?;
    let blocks = jury::predicted_blocks(&db).await;
    let units = jury::list_units_in(&db, &blocks).await?;
    let sessions = units
        .iter()
        .flat_map(|unit| {
            let blocks = &blocks;
            let split = unit.sessions.len() > 1;
            unit.sessions.iter().map(move |session| {
                let block = jury::session_block(blocks, unit, session);
                let session_label = if split {
                    session
                        .categories
                        .iter()
                        .map(|category| category.name.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                } else {
                    String::new()
                };
                PublicJurySession {
                    unit_id: unit.id,
                    session_id: session.id,
                    unit_name: unit.name.clone(),
                    session_label,
                    day: block.map(|item| item.planned_start.date().to_string()),
                    starts_at: block.map(|item| item.planned_start),
                    needed_technical: session.needed_technical,
                    needed_performance: session.needed_performance,
                    needed_dismounts: session.needed_dismounts,
                    reserve_technical: session.reserve_technical,
                    reserve_performance: session.reserve_performance,
                    reserve_dismounts: session.reserve_dismounts,
                    double_jury: session.double_jury,
                }
            })
        })
        .collect();
    let names = judges
        .into_iter()
        .map(|judge| {
            (
                judge.id,
                (
                    format!("{} {}", judge.firstname, judge.lastname),
                    judge.club_name,
                ),
            )
        })
        .collect::<std::collections::HashMap<_, _>>();
    let assignments = assignments
        .into_iter()
        .map(|assignment| {
            let (judge_name, club_name) = names
                .get(&assignment.judge_id)
                .cloned()
                .unwrap_or_else(|| ("?".to_string(), String::new()));
            PublicJuryAssignment {
                judge_name,
                club_name,
                assignment,
            }
        })
        .collect();
    Ok(Json(PublicJuryPlan {
        published_at,
        assignments,
        sessions,
    }))
}
