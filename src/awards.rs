//! The award ceremony (ADR 0043): the groups, their entries in the song queue
//! with the places entered by hand, and what the info board's ceremony screen
//! shows. The screen is one step: a group's title, or one of its placed acts.

use serde::{Deserialize, Serialize};
use sqlx::SqliteConnection;
use utoipa::ToSchema;

use crate::{
    http_server::routes::http_types::ActParticipant,
    ids::{ActId, AwardGroupId, QueueEntryId},
    player::QueueState,
};

/// Only the first three places are shown, with their music.
pub const SHOWN_PLACES: i64 = 3;

#[derive(Debug, Clone, PartialEq, Serialize, ToSchema)]
pub struct AwardGroup {
    pub id: AwardGroupId,
    pub name: String,
    /// Its last place was shown: "Weiter" passes it.
    pub done: bool,
}

/// A song in the award ceremony queue, or an act of a group.
#[derive(Debug, Clone, PartialEq, Serialize, ToSchema)]
pub struct QueueEntry {
    pub id: QueueEntryId,
    pub act_id: ActId,
    /// The original upload instead of the normalized copy.
    pub original: bool,
    /// The act, e.g. "Sternenstaub – Anna Muster".
    pub label: String,
    pub state: QueueState,
    /// `None` for a song outside the groups.
    pub group_id: Option<AwardGroupId>,
    /// Only for an act of a group; ties share a place.
    pub place: Option<i64>,
}

/// What the ceremony screen shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct AwardStep {
    pub group_id: AwardGroupId,
    /// `None`: the group's title.
    pub entry_id: Option<QueueEntryId>,
}

/// Everything the awards page shows.
#[derive(Debug, Clone, Default, PartialEq, Serialize, ToSchema)]
pub struct Awards {
    /// In ceremony order.
    pub groups: Vec<AwardGroup>,
    /// Every entry, in queue order.
    pub queue: Vec<QueueEntry>,
    /// `None`: "Siegerehrung".
    pub screen: Option<AwardStep>,
    /// What "Weiter" shows. With a `screen`, `None` is "Siegerehrung";
    /// without, there is nothing left.
    pub next: Option<AwardStep>,
    /// Whether the info board shows the ceremony now, so steps can be shown.
    pub ceremony: bool,
    /// The event settings: what of a shown act the hall sees.
    pub show_photos: bool,
    pub show_details: bool,
}

/// The name of an act in the queue: its name and who performs it.
pub fn act_label(name: &str, group_name: Option<&str>, participants: &[ActParticipant]) -> String {
    let who = group_name.map(str::to_owned).unwrap_or_else(|| {
        participants
            .iter()
            .map(|p| format!("{} {}", p.firstname, p.lastname))
            .collect::<Vec<_>>()
            .join(" & ")
    });
    if name.is_empty() {
        who
    } else {
        format!("{name} – {who}")
    }
}

fn shown(entry: &QueueEntry) -> bool {
    entry.place.is_some_and(|place| place <= SHOWN_PLACES)
}

/// A group's steps: its title, then its places from the third to the first,
/// tied acts in queue order.
fn steps(queue: &[QueueEntry], group_id: AwardGroupId) -> Vec<AwardStep> {
    let mut placed: Vec<&QueueEntry> = queue
        .iter()
        .filter(|e| e.group_id == Some(group_id) && shown(e))
        .collect();
    placed.sort_by_key(|e| std::cmp::Reverse(e.place));
    std::iter::once(None)
        .chain(placed.iter().map(|e| Some(e.id)))
        .map(|entry_id| AwardStep { group_id, entry_id })
        .collect()
}

fn next_step(
    groups: &[AwardGroup],
    queue: &[QueueEntry],
    screen: Option<AwardStep>,
) -> Option<AwardStep> {
    match screen {
        None => groups
            .iter()
            .filter(|group| !group.done)
            .map(|group| steps(queue, group.id))
            .find(|steps| steps.len() > 1)
            .and_then(|steps| steps.first().copied()),
        Some(current) => steps(queue, current.group_id)
            .into_iter()
            .skip_while(|step| *step != current)
            .nth(1),
    }
}

/// The running custom entry (`timeplan` id) or break (also its slot's id), if
/// its info board state has the ceremony block.
pub async fn running_ceremony(
    db: &mut SqliteConnection,
) -> Result<Option<(i64, Option<i64>)>, sqlx::Error> {
    sqlx::query_as(
        "SELECT t.id, s.id FROM timeplan t
        LEFT JOIN timeplan_slots s ON s.timeplan_id = t.id AND s.label IS NOT NULL
            AND s.started_at IS NOT NULL AND s.ended_at IS NULL
        WHERE t.started_at IS NOT NULL AND t.ended_at IS NULL
            AND EXISTS (
                SELECT 1 FROM info_board_state_blocks b
                WHERE b.state_id = COALESCE(t.info_board_state_id, s.info_board_state_id)
                    AND b.block = 'award'
            )",
    )
    .fetch_optional(db)
    .await
}

/// What the screen shows right now: a choice never outlives the entry it was
/// made in, and an act whose place is gone leaves the group's title.
pub async fn screen(db: &mut SqliteConnection) -> Result<Option<AwardStep>, sqlx::Error> {
    let Some((timeplan_id, slot_id)) = running_ceremony(&mut *db).await? else {
        return Ok(None);
    };
    Ok(sqlx::query_as::<_, (AwardGroupId, Option<QueueEntryId>)>(
        "SELECT d.group_id, CASE WHEN e.place <= ? THEN d.entry_id END
        FROM award_display d LEFT JOIN award_queue_entries e ON e.id = d.entry_id
        WHERE d.timeplan_id = ? AND d.slot_id IS ?",
    )
    .bind(SHOWN_PLACES)
    .bind(timeplan_id)
    .bind(slot_id)
    .fetch_optional(db)
    .await?
    .map(|(group_id, entry_id)| AwardStep { group_id, entry_id }))
}

/// The act whose photos the info board shows.
pub async fn photo_act(db: &mut SqliteConnection) -> Result<Option<ActId>, sqlx::Error> {
    let Some(entry_id) = screen(&mut *db).await?.and_then(|step| step.entry_id) else {
        return Ok(None);
    };
    sqlx::query_scalar(
        "SELECT act_id FROM award_queue_entries
        WHERE id = ? AND (SELECT award_show_photos FROM competition LIMIT 1)",
    )
    .bind(entry_id)
    .fetch_optional(db)
    .await
}

pub async fn load(db: &mut SqliteConnection) -> Result<Awards, sqlx::Error> {
    let groups: Vec<AwardGroup> = sqlx::query!(
        r#"SELECT id as "id!: AwardGroupId", name, done as "done: bool"
        FROM award_groups ORDER BY position"#
    )
    .fetch_all(&mut *db)
    .await?
    .into_iter()
    .map(|g| AwardGroup {
        id: g.id,
        name: g.name,
        done: g.done,
    })
    .collect();
    let queue: Vec<QueueEntry> = sqlx::query!(
        r#"
        SELECT
            id as "id!: QueueEntryId",
            act_id as "act_id!: ActId",
            original as "original: bool",
            label,
            state as "state: QueueState",
            group_id as "group_id: AwardGroupId",
            place
        FROM award_queue_entries ORDER BY position
        "#
    )
    .fetch_all(&mut *db)
    .await?
    .into_iter()
    .map(|e| QueueEntry {
        id: e.id,
        act_id: e.act_id,
        original: e.original,
        label: e.label,
        state: e.state,
        group_id: e.group_id,
        place: e.place,
    })
    .collect();
    let ceremony = running_ceremony(&mut *db).await?.is_some();
    let (show_photos, show_details) =
        sqlx::query_as("SELECT award_show_photos, award_show_details FROM competition LIMIT 1")
            .fetch_optional(&mut *db)
            .await?
            .unwrap_or_default();
    let screen = screen(db).await?;
    let next = next_step(&groups, &queue, screen);
    Ok(Awards {
        groups,
        queue,
        screen,
        next,
        ceremony,
        show_photos,
        show_details,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn group(done: bool) -> AwardGroup {
        AwardGroup {
            id: AwardGroupId::new(),
            name: "U15".into(),
            done,
        }
    }

    fn entry(group: &AwardGroup, place: Option<i64>) -> QueueEntry {
        QueueEntry {
            id: QueueEntryId::new(),
            act_id: ActId::new(),
            original: false,
            label: "Max Müller".into(),
            state: QueueState::Queued,
            group_id: Some(group.id),
            place,
        }
    }

    #[test]
    fn weiter_goes_from_the_title_over_third_to_first_and_ties_one_by_one() {
        let groups = [group(true), group(false), group(false)];
        let empty = &groups[1];
        let g = &groups[2];
        let queue = [
            entry(empty, None),
            entry(g, Some(1)),
            entry(g, Some(3)),
            entry(g, Some(1)),
            entry(g, Some(4)),
        ];
        let mut screen = None;
        let mut shown = vec![];
        while let Some(step) = next_step(&groups, &queue, screen) {
            shown.push((step.group_id, step.entry_id));
            screen = Some(step);
        }
        assert_eq!(
            shown,
            [
                (g.id, None),
                (g.id, Some(queue[2].id)),
                (g.id, Some(queue[1].id)),
                (g.id, Some(queue[3].id)),
            ]
        );
    }
}
