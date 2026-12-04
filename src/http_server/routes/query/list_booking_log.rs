use crate::ids::{BookingId, ClubId, UserId};
use axum::{Extension, Json, extract::Query};
use time::OffsetDateTime;
use tracing::instrument;

use crate::{
    bookings::{Booking, BookingAction, BookingLogEntry},
    fee_waivers::FeeWaiver,
    http_server::{ClientError, HttpError, extractor::auth::Granted},
    reloadable_sqlite::ReloadableSqlite,
    roles::permit,
};

#[derive(Debug, serde::Deserialize, utoipa::IntoParams)]
pub struct ListBookingLogQuery {
    /// Only changes to payments of this club, before or after the change.
    club_id: Option<ClubId>,
}

/// The payment log: every change to a booking with the values before and
/// after, newest first. Treasurer.
#[utoipa::path(
    get,
    tags=["query", "payment"],
    path="/list_booking_log",
    params(ListBookingLogQuery),
    responses(
        (status=200, content_type="application/json", body=Vec<BookingLogEntry>),
        (status=401, content_type="application/json", body=ClientError),
        (status=403, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db))]
pub async fn list_booking_log(
    Extension(db): Extension<ReloadableSqlite>,
    _: Granted<permit::ManagePayments>,
    Query(query): Query<ListBookingLogQuery>,
) -> Result<Json<Vec<BookingLogEntry>>, HttpError> {
    let db = db.get().await.clone();
    let rows = sqlx::query!(
        r#"
        SELECT
            booking_id as "booking_id: BookingId",
            at as "at: OffsetDateTime",
            user_id as "user_id: UserId",
            user_name,
            roles,
            action as "action: BookingAction",
            before,
            after,
            waiver
        FROM booking_log
        ORDER BY id DESC
        "#
    )
    .fetch_all(&db)
    .await?;
    let decode = |e: serde_json::Error| sqlx::Error::Decode(e.into());
    let booking = |json: Option<String>| {
        json.map(|json| serde_json::from_str::<Booking>(&json))
            .transpose()
            .map_err(decode)
    };
    let mut log = rows
        .into_iter()
        .map(|row| {
            Ok(BookingLogEntry {
                booking_id: row.booking_id,
                at: row.at,
                user_id: row.user_id,
                user_name: row.user_name,
                roles: serde_json::from_str(&row.roles).map_err(decode)?,
                action: row.action,
                before: booking(row.before)?,
                after: booking(row.after)?,
                waiver: row
                    .waiver
                    .map(|json| serde_json::from_str::<FeeWaiver>(&json))
                    .transpose()
                    .map_err(decode)?,
            })
        })
        .collect::<Result<Vec<_>, sqlx::Error>>()?;
    if let Some(club_id) = query.club_id {
        log.retain(|entry| entry.concerns_club(club_id));
    }
    Ok(Json(log))
}
