use std::collections::HashSet;

use axum::{Extension, Json, http::StatusCode};
use serde::{Deserialize, Serialize};
use tracing::{info, instrument};
use utoipa::ToSchema;

use crate::{
    http_server::{ClientError, HttpError, extractor::auth::Granted},
    ids::{DoubleJuryId, JurySessionId},
    jury::{self, JudgeTask, JuryEnabled},
    jury_sessions::{self, JurySession},
    reloadable_sqlite::{ReloadableSqlite, begin_write},
    roles::permit,
};

#[derive(Debug, Serialize, ToSchema)]
pub struct SaveDoubleJuryResponse {
    pub id: DoubleJuryId,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct DoubleJuryMember {
    pub session_id: JurySessionId,
    /// Added to the local seat number for display; absent: the sum of the
    /// needed judges of the preceding sessions.
    #[serde(default)]
    pub offset_technical: Option<i64>,
    #[serde(default)]
    pub offset_performance: Option<i64>,
    #[serde(default)]
    pub offset_dismounts: Option<i64>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SaveDoubleJuryBody {
    /// The link to edit; absent creates one.
    #[serde(default)]
    pub id: Option<DoubleJuryId>,
    /// All sessions of the link, in seat order. On an edit this replaces the
    /// members, so send the offsets to keep.
    pub sessions: Vec<DoubleJuryMember>,
}

fn bad(message: &str) -> HttpError {
    HttpError::BadRequestMessage(message.to_string())
}

/// Create or edit a Double jury (Doppeljury): at least two Durchgänge of one
/// planned day that share a table and one set of seat numbers. Refused (409)
/// if a Durchgang is in another link, a judge sits in two of them, or two
/// would share a seat number. Jury lead.
#[utoipa::path(
    post,
    tags=["command", "jury"],
    path="/save_double_jury",
    request_body=SaveDoubleJuryBody,
    responses(
        (status=200, content_type="application/json", body=SaveDoubleJuryResponse),
        (status=400, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
        (status=409, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db))]
#[axum::debug_handler]
pub async fn save_double_jury(
    _jury: JuryEnabled,
    Extension(db): Extension<ReloadableSqlite>,
    _: Granted<permit::ManageJury>,
    Json(body): Json<SaveDoubleJuryBody>,
) -> Result<Json<SaveDoubleJuryResponse>, HttpError> {
    if body.sessions.len() < 2 {
        return Err(bad("Eine Doppeljury braucht mindestens zwei Durchgänge."));
    }
    let mut distinct = HashSet::new();
    if !body.sessions.iter().all(|m| distinct.insert(m.session_id)) {
        return Err(bad("Ein Durchgang ist doppelt aufgeführt."));
    }
    if body
        .sessions
        .iter()
        .flat_map(|m| [m.offset_technical, m.offset_performance, m.offset_dismounts])
        .flatten()
        .any(|offset| offset < 0)
    {
        return Err(bad("Der Platzversatz darf nicht negativ sein."));
    }
    let db = db.get().await.clone();
    // The days come from the predicted timeplan, which reads the pool: before
    // the write transaction.
    let units = jury::list_units(&db).await?;
    let sessions = body
        .sessions
        .iter()
        .map(|member| {
            units
                .iter()
                .flat_map(|unit| &unit.sessions)
                .find(|s| s.id == member.session_id)
                .ok_or(HttpError::StatusCode(StatusCode::NOT_FOUND))
        })
        .collect::<Result<Vec<&JurySession>, _>>()?;
    let day = sessions[0].day;
    if day.is_none() || sessions.iter().any(|s| s.day != day) {
        return Err(bad(
            "Alle Durchgänge einer Doppeljury müssen am selben Tag im Zeitplan stehen.",
        ));
    }

    let mut transaction = begin_write(&db).await?;
    let id = body.id.unwrap_or_else(DoubleJuryId::new);
    info!("Saving double jury {id}");
    let removed = sqlx::query!(
        "DELETE FROM double_jury_sessions WHERE double_jury_id = ?",
        id
    )
    .execute(&mut *transaction)
    .await?;
    if body.id.is_some() && removed.rows_affected() == 0 {
        return Err(HttpError::StatusCode(StatusCode::NOT_FOUND));
    }
    let session_ids = serde_json::to_string(
        &sessions
            .iter()
            .map(|s| s.id.uuid().simple().to_string())
            .collect::<Vec<_>>(),
    )
    .map_err(|_| HttpError::InternalServerError)?;
    let linked = sqlx::query_scalar!(
        r#"SELECT COUNT(*) as "count!: i64" FROM double_jury_sessions
        WHERE session_id IN (SELECT unhex(value) FROM json_each(?))"#,
        session_ids
    )
    .fetch_one(&mut *transaction)
    .await?;
    if linked > 0 {
        return Err(HttpError::Conflict(
            "Ein Durchgang gehört schon zu einer anderen Doppeljury.".to_string(),
        ));
    }
    // The triggers refuse this too, but without saying who.
    let doubled = sqlx::query_scalar!(
        r#"SELECT j.firstname || ' ' || j.lastname as "name!: String"
        FROM jury_assignments a
        JOIN view_judge j ON j.id = a.judge_id
        WHERE NOT a.absent AND a.session_id IN (SELECT unhex(value) FROM json_each(?))
        GROUP BY a.judge_id HAVING COUNT(*) > 1
        ORDER BY 1"#,
        session_ids
    )
    .fetch_all(&mut *transaction)
    .await?;
    if !doubled.is_empty() {
        return Err(HttpError::Conflict(format!(
            "Eine JurorIn sitzt nur in einem Durchgang einer Doppeljury. Mehrfach eingeteilt: {}.",
            doubled.join(", ")
        )));
    }

    let mut next = [0; 3];
    for (position, (member, session)) in (1_i64..).zip(body.sessions.iter().zip(&sessions)) {
        let technical = member.offset_technical.unwrap_or(next[0]);
        let performance = member.offset_performance.unwrap_or(next[1]);
        let dismounts = member.offset_dismounts.unwrap_or(next[2]);
        sqlx::query!(
            "INSERT INTO double_jury_sessions (session_id, double_jury_id, position, offset_technical, offset_performance, offset_dismounts) VALUES (?, ?, ?, ?, ?, ?)",
            member.session_id,
            id,
            position,
            technical,
            performance,
            dismounts,
        )
        .execute(&mut *transaction)
        .await?;
        next[0] += session.needed_technical;
        next[1] += session.needed_performance;
        next[2] += session.needed_dismounts;
    }
    let overlap = sqlx::query_scalar!(
        r#"SELECT task as "task!: JudgeTask" FROM view_double_jury_overlap
        WHERE double_jury_id = ? LIMIT 1"#,
        id
    )
    .fetch_optional(&mut *transaction)
    .await?;
    if let Some(task) = overlap {
        return Err(jury_sessions::overlap_refusal(task));
    }
    transaction.commit().await?;
    Ok(Json(SaveDoubleJuryResponse { id }))
}
