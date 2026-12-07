use crate::ids::{ActId, ClubId, RiderId};
use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use tracing::{info, instrument};
use utoipa::ToSchema;

use crate::{
    bookings::{self, Actor},
    fee_waivers::{self, FeeWaiver, Target, WaiverClub},
    http_server::{ClientError, HttpError, extractor::auth::Granted},
    reloadable_sqlite::{ReloadableSqlite, begin_write},
    roles::permit,
};

#[derive(Debug, Serialize, ToSchema)]
pub struct SetFeeWaivedResponse {}

/// Exactly one of `club_id`, `rider_id` and `act_id`.
#[derive(Debug, Deserialize, ToSchema)]
pub struct SetFeeWaivedBody {
    /// All the club's fees: start fees and jury fee.
    club_id: Option<ClubId>,
    /// All the rider's starts.
    rider_id: Option<RiderId>,
    /// The act's start, for every rider.
    act_id: Option<ActId>,
    /// Why the fees are waived, e.g. "Veranstalter"; `null` charges them
    /// again.
    reason: Option<String>,
}

/// Waive the fees of a club, a rider or an act in full, or charge them
/// again. Treasurer.
#[utoipa::path(
    post,
    tags=["command", "payment"],
    path="/set_fee_waived",
    request_body=SetFeeWaivedBody,
    responses(
        (status=200, content_type="application/json", body=SetFeeWaivedResponse),
        (status=400, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db))]
#[axum::debug_handler]
pub async fn set_fee_waived(
    Extension(db): Extension<ReloadableSqlite>,
    granted: Granted<permit::ManagePayments>,
    Json(body): Json<SetFeeWaivedBody>,
) -> Result<Json<SetFeeWaivedResponse>, HttpError> {
    let target = match (body.club_id, body.rider_id, body.act_id) {
        (Some(id), None, None) => Target::Club(id),
        (None, Some(id), None) => Target::Rider(id),
        (None, None, Some(id)) => Target::Act(id),
        _ => {
            return Err(HttpError::ErrorMessages(
                "Bitte genau einen Verein, eine FahrerIn oder eine Kür angeben.".to_string(),
            ));
        }
    };
    info!("Setting the fee waiver of {target:?} to {:?}", body.reason);
    let reason = fee_waivers::normalize_reason(body.reason.as_deref())
        .map_err(|e| HttpError::ErrorMessages(e.to_string()))?;
    let id = target.id();
    let db = db.get().await.clone();
    let mut tx = begin_write(&db).await?;
    let current = match target {
        Target::Club(_) => {
            sqlx::query_scalar!("SELECT fee_waiver FROM clubs WHERE id = ?", id)
                .fetch_optional(&mut *tx)
                .await?
        }
        Target::Rider(_) => {
            sqlx::query_scalar!("SELECT fee_waiver FROM rider WHERE id = ?", id)
                .fetch_optional(&mut *tx)
                .await?
        }
        Target::Act(_) => {
            sqlx::query_scalar!("SELECT fee_waiver FROM acts WHERE id = ?", id)
                .fetch_optional(&mut *tx)
                .await?
        }
    }
    .ok_or(HttpError::NotFound)?;
    if current.as_deref() == reason {
        tx.commit().await?;
        return Ok(Json(SetFeeWaivedResponse {}));
    }
    match target {
        Target::Club(_) => {
            sqlx::query!("UPDATE clubs SET fee_waiver = ? WHERE id = ?", reason, id)
                .execute(&mut *tx)
                .await?;
        }
        Target::Rider(_) => {
            sqlx::query!("UPDATE rider SET fee_waiver = ? WHERE id = ?", reason, id)
                .execute(&mut *tx)
                .await?;
        }
        Target::Act(_) => {
            sqlx::query!("UPDATE acts SET fee_waiver = ? WHERE id = ?", reason, id)
                .execute(&mut *tx)
                .await?;
        }
    }
    if let Some((action, logged_reason)) = fee_waivers::log_entry(reason, current) {
        let name = match target {
            Target::Club(_) => {
                sqlx::query_scalar!("SELECT name FROM clubs WHERE id = ?", id)
                    .fetch_one(&mut *tx)
                    .await?
            }
            Target::Rider(_) => sqlx::query_scalar!(
                r#"SELECT firstname || ' ' || lastname as "name!: String" FROM rider WHERE id = ?"#,
                id
            )
            .fetch_one(&mut *tx)
            .await?,
            Target::Act(_) => {
                sqlx::query_scalar!(
                    r#"
                    SELECT COALESCE(
                        NULLIF(acts.name, ''),
                        acts.group_name,
                        (
                            SELECT group_concat(s.firstname || ' ' || s.lastname, ' & ')
                            FROM act_participants p JOIN rider s ON s.id = p.rider_id
                            WHERE p.act_id = acts.id
                        ),
                        ''
                    ) as "name!: String"
                    FROM acts WHERE id = ?
                    "#,
                    id
                )
                .fetch_one(&mut *tx)
                .await?
            }
        };
        let clubs = match target {
            Target::Club(_) => {
                sqlx::query_as!(
                    WaiverClub,
                    r#"SELECT id as "id!: ClubId", name FROM clubs WHERE id = ?"#,
                    id
                )
                .fetch_all(&mut *tx)
                .await?
            }
            Target::Rider(_) => {
                sqlx::query_as!(
                    WaiverClub,
                    r#"
                    SELECT clubs.id as "id!: ClubId", clubs.name
                    FROM rider JOIN clubs ON clubs.id = rider.club_id
                    WHERE rider.id = ?
                    "#,
                    id
                )
                .fetch_all(&mut *tx)
                .await?
            }
            Target::Act(_) => {
                sqlx::query_as!(
                    WaiverClub,
                    r#"
                    SELECT DISTINCT clubs.id as "id!: ClubId", clubs.name
                    FROM act_participants p
                    JOIN rider s ON s.id = p.rider_id
                    JOIN clubs ON clubs.id = s.club_id
                    WHERE p.act_id = ?
                    ORDER BY clubs.name
                    "#,
                    id
                )
                .fetch_all(&mut *tx)
                .await?
            }
        };
        let waiver = FeeWaiver {
            level: target.level(),
            target_id: id,
            name,
            clubs,
            reason: logged_reason,
        };
        bookings::log_waiver(&mut tx, &Actor::of(&granted), action, &waiver).await?;
    }
    tx.commit().await?;
    Ok(Json(SetFeeWaivedResponse {}))
}
