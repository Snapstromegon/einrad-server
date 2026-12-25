use std::sync::Arc;

use axum::{Extension, Json};
use serde::Serialize;
use tracing::instrument;
use utoipa::ToSchema;

use crate::{
    awards,
    competition::Competition,
    http_server::{
        ClientError, HttpError, HttpServerOptions, extractor::display::InfoBoardViewer,
        routes::http_types::ActParticipant,
    },
    ids::{ActId, AwardGroupId, QueueEntryId},
    kuerfotos::{Kuerfoto, Status},
    reloadable_sqlite::ReloadableSqlite,
};

/// The act on the ceremony screen. What the event's settings turn off is not
/// sent at all.
#[derive(Debug, Serialize, ToSchema)]
pub struct AwardScreenEntry {
    /// Tells the steps of a group apart.
    id: QueueEntryId,
    place: Option<i64>,
    /// The riders, or the group's name.
    names: Vec<String>,
    clubs: Vec<String>,
    act_name: Option<String>,
    /// Image URLs; `None` while the event shows no photos.
    photos: Option<Vec<String>>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct AwardScreen {
    /// Tells the groups apart, also two of one name.
    group_id: AwardGroupId,
    /// The award's name, e.g. its category's.
    group: String,
    /// `None`: only the group's title.
    entry: Option<AwardScreenEntry>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct GetAwardScreenResponse {
    /// `None`: "Siegerehrung".
    screen: Option<AwardScreen>,
}

/// What the info board's ceremony screen shows right now, and nothing that is
/// still to come.
#[utoipa::path(
    get,
    tags=["query", "awards"],
    path="/get_award_screen",
    responses(
        (status=200, content_type="application/json", body=GetAwardScreenResponse),
        (status=401, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db, options, _viewer))]
pub async fn get_award_screen(
    _viewer: InfoBoardViewer,
    Extension(db): Extension<ReloadableSqlite>,
    Extension(options): Extension<Arc<HttpServerOptions>>,
) -> Result<Json<GetAwardScreenResponse>, HttpError> {
    let db = db.get().await.clone();
    let mut tx = db.begin().await?;
    let none = Json(GetAwardScreenResponse { screen: None });
    let Some(step) = awards::screen(&mut tx).await? else {
        return Ok(none);
    };
    let Some(group) =
        sqlx::query_scalar!("SELECT name FROM award_groups WHERE id = ?", step.group_id)
            .fetch_optional(&mut *tx)
            .await?
    else {
        return Ok(none);
    };
    let competition = Competition::current(&mut *tx)
        .await?
        .ok_or(HttpError::NotFound)?;
    let (photos, details) = (
        competition.award_show_photos,
        competition.award_show_details,
    );
    let mut entry = None;
    if let Some(id) = step.entry_id
        && (photos || details)
    {
        let row = sqlx::query!(
            r#"SELECT e.place, a.id as "act_id!: ActId", a.name, a.group_name,
                a.participants as "participants!: sqlx::types::Json<Vec<ActParticipant>>"
            FROM award_queue_entries e JOIN view_act a ON a.id = e.act_id
            WHERE e.id = ?"#,
            id
        )
        .fetch_one(&mut *tx)
        .await?;
        let mut shown = AwardScreenEntry {
            id,
            place: None,
            names: vec![],
            clubs: vec![],
            act_name: None,
            photos: None,
        };
        if details {
            shown.place = row.place;
            shown.names = match row.group_name {
                Some(name) => vec![name],
                None => row
                    .participants
                    .iter()
                    .map(|p| format!("{} {}", p.firstname, p.lastname))
                    .collect(),
            };
            for participant in row.participants.iter() {
                if !shown.clubs.contains(&participant.club_name) {
                    shown.clubs.push(participant.club_name.clone());
                }
            }
            shown.act_name = Some(row.name).filter(|name| !name.is_empty());
        }
        if photos {
            let kuerfotos: Vec<Kuerfoto> = sqlx::query_as(
                "SELECT id, act_id, source_kind, status, error, created_at, original_file
                FROM kuerfotos WHERE act_id = ? ORDER BY created_at, id",
            )
            .bind(row.act_id)
            .fetch_all(&mut *tx)
            .await?;
            shown.photos = Some(
                kuerfotos
                    .into_iter()
                    .map(|kuerfoto| kuerfoto.checked(&options.data_path))
                    .filter(|kuerfoto| kuerfoto.status == Status::Available)
                    .map(|kuerfoto| kuerfoto.image_url)
                    .collect(),
            );
        }
        // An act with nothing to show leaves the group's title standing.
        if details || shown.photos.as_ref().is_some_and(|p| !p.is_empty()) {
            entry = Some(shown);
        }
    }
    Ok(Json(GetAwardScreenResponse {
        screen: Some(AwardScreen {
            group_id: step.group_id,
            group,
            entry,
        }),
    }))
}
