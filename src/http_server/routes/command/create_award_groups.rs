use std::{collections::HashMap, sync::Arc};

use axum::{Extension, Json};
use serde::Serialize;
use tracing::{info, instrument};
use utoipa::ToSchema;

use crate::{
    awards::act_label,
    http_server::{
        ClientError, HttpError, extractor::auth::Granted, routes::http_types::ActParticipant,
    },
    ids::{ActId, AwardGroupId, CategoryId, FinalId, QueueEntryId},
    player::PlayerHub,
    reloadable_sqlite::{ReloadableSqlite, begin_write},
    roles::permit,
    timeplan::{self, EntryKind},
};

#[derive(Debug, Serialize, ToSchema)]
pub struct CreateAwardGroupsResponse {}

/// A group to take over: its source and acts.
struct Default {
    category_id: Option<CategoryId>,
    final_id: Option<FinalId>,
    name: String,
    /// Where it comes in the ceremony: its block, then its own order.
    order: (usize, i64),
    acts: Vec<ActId>,
}

/// Takes over the award groups from the categories and finals that have acts,
/// in timeplan order. A group category is the award of its group final, so
/// that final gets no group. Existing groups stay as they are, also renamed
/// ones, and only get the acts they miss, e.g. finalists placed since.
#[utoipa::path(
    post,
    tags=["command", "awards"],
    path="/create_award_groups",
    responses(
        (status=200, content_type="application/json", body=CreateAwardGroupsResponse),
        (status=403, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db, player_hub))]
#[axum::debug_handler]
pub async fn create_award_groups(
    Extension(db): Extension<ReloadableSqlite>,
    Extension(player_hub): Extension<Arc<PlayerHub>>,
    _: Granted<permit::ControlMusic>,
) -> Result<Json<CreateAwardGroupsResponse>, HttpError> {
    let db = db.get().await.clone();
    let mut tx = begin_write(&db).await?;
    let plan = timeplan::load(&mut tx).await?;
    let block = |found: &dyn Fn(&timeplan::Entry) -> bool| {
        plan.entries
            .iter()
            .position(|e| e.kind == EntryKind::Acts && found(e))
            .unwrap_or(usize::MAX)
    };

    let mut defaults = vec![];
    for category in sqlx::query!(
        r#"SELECT id as "id!: CategoryId", COALESCE(description, name) as "name!: String", "order"
        FROM categories ORDER BY "order", name"#
    )
    .fetch_all(&mut *tx)
    .await?
    {
        defaults.push(Default {
            category_id: Some(category.id),
            final_id: None,
            name: category.name,
            order: (
                block(&|e| e.category_id == Some(category.id)),
                category.order.unwrap_or(i64::MAX),
            ),
            acts: plan
                .acts
                .values()
                .filter(|act| act.category_id == category.id)
                .map(|act| act.id)
                .collect(),
        });
    }
    for award_final in sqlx::query!(
        r#"SELECT id as "id!: FinalId", name, "order" FROM finals
        WHERE act_type IN ('single', 'pair') ORDER BY "order", name"#
    )
    .fetch_all(&mut *tx)
    .await?
    {
        // The finalists placed in its slots, and the acts of skipped heats.
        let mut acts = sqlx::query_scalar!(
            r#"SELECT act_id as "act_id!: ActId" FROM final_slots
            WHERE final_id = ? AND act_id IS NOT NULL"#,
            award_final.id
        )
        .fetch_all(&mut *tx)
        .await?;
        acts.extend(
            plan.direct_acts
                .iter()
                .filter(|(_, id)| **id == award_final.id)
                .map(|(act, _)| *act),
        );
        defaults.push(Default {
            category_id: None,
            final_id: Some(award_final.id),
            name: award_final.name,
            order: (
                block(&|e| e.final_id == Some(award_final.id)),
                award_final.order,
            ),
            acts,
        });
    }
    defaults.sort_by_key(|group| group.order);

    // Label and song version of every act that still takes part.
    let acts: HashMap<ActId, (String, bool)> = sqlx::query!(
        r#"SELECT id as "id!: ActId", name, group_name, use_original_song as "original: bool",
            participants as "participants!: sqlx::types::Json<Vec<ActParticipant>>"
        FROM view_act WHERE withdrawn_at IS NULL"#
    )
    .fetch_all(&mut *tx)
    .await?
    .into_iter()
    .map(|act| {
        let label = act_label(&act.name, act.group_name.as_deref(), &act.participants);
        (act.id, (label, act.original))
    })
    .collect();

    for group in defaults {
        let mut members: Vec<(&ActId, &(String, bool))> = group
            .acts
            .iter()
            .filter_map(|id| acts.get_key_value(id))
            .collect();
        if members.is_empty() {
            continue;
        }
        members.sort_by(|a, b| a.1.0.cmp(&b.1.0));
        let existing = sqlx::query_scalar!(
            r#"SELECT id as "id!: AwardGroupId" FROM award_groups
            WHERE category_id IS ? AND final_id IS ?"#,
            group.category_id,
            group.final_id
        )
        .fetch_optional(&mut *tx)
        .await?;
        let group_id = match existing {
            Some(id) => id,
            None => {
                let id = AwardGroupId::new();
                sqlx::query!(
                    "INSERT INTO award_groups (id, name, position, category_id, final_id)
                    VALUES (?, ?, (SELECT COALESCE(MAX(position) + 1, 0) FROM award_groups), ?, ?)",
                    id,
                    group.name,
                    group.category_id,
                    group.final_id
                )
                .execute(&mut *tx)
                .await?;
                info!("Added award group {}", group.name);
                id
            }
        };
        for (act_id, (label, original)) in members {
            let id = QueueEntryId::new();
            sqlx::query!(
                "INSERT INTO award_queue_entries (id, act_id, position, original, label, group_id)
                VALUES (?, ?, (SELECT COALESCE(MAX(position) + 1, 0) FROM award_queue_entries), ?, ?, ?)
                ON CONFLICT (group_id, act_id) DO NOTHING",
                id,
                act_id,
                original,
                label,
                group_id
            )
            .execute(&mut *tx)
            .await?;
        }
    }
    tx.commit().await?;
    player_hub.load_queue().await?;
    Ok(Json(CreateAwardGroupsResponse {}))
}
