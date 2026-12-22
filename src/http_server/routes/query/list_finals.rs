use crate::ids::{ActId, FinalId, FinalSlotId, HeatId};
use std::collections::HashMap;

use axum::{Extension, Json};
use tracing::instrument;

use crate::{
    act_type::ActType,
    finals::{self, SlotGroupInfo},
    http_server::{ClientError, HttpError, extractor::auth::Granted},
    reloadable_sqlite::ReloadableSqlite,
    roles::permit,
};

#[derive(Debug, serde::Serialize, utoipa::ToSchema)]
pub struct Final {
    id: FinalId,
    /// The readable name, unique, e.g. "Finale Einzel männlich Expert".
    name: String,
    /// The short code, unique, e.g. "E EM".
    code: String,
    description: Option<String>,
    act_type: ActType,
    is_single_male: bool,
    order: i64,
    einfahrzeit_seconds: i64,
    act_duration_seconds: i64,
    judge_duration_seconds: i64,
    /// The reserved slots in start order, e.g. 5 × "JE EM".
    slot_groups: Vec<SlotGroupInfo>,
    /// The categories of its heats, whose acts can be placed in the slots.
    categories: Vec<String>,
    /// The slots in start order, with their placed acts.
    slots: Vec<FinalSlot>,
    /// Whether the placement is published: the timeplan shows the acts.
    placement_published: bool,
    /// Whether a slot has started: the slot groups can't change any more.
    started: bool,
    /// The timeplan block it runs in, if it is planned.
    timeplan_id: Option<i64>,
}

#[derive(Debug, serde::Serialize, utoipa::ToSchema)]
pub struct FinalSlot {
    id: FinalSlotId,
    /// "3. Finalist (E EM 1)".
    label: String,
    /// The heat whose acts fill the slot, by id.
    heat_id: HeatId,
    /// The heat's short code, as the label has it.
    group_label: String,
    /// Counts within the group.
    number: i64,
    /// The placed act. Before the placement is published, only for who
    /// manages results.
    act_id: Option<ActId>,
    started: bool,
}

/// List the finals, in order.
#[utoipa::path(
    get,
    tags=["query", "final"],
    path="/list_finals",
    responses(
        (status=200, content_type="application/json", body=Vec<Final>),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db))]
pub async fn list_finals(
    Extension(db): Extension<ReloadableSqlite>,
    results: Option<Granted<permit::ManageResults>>,
) -> Result<Json<Vec<Final>>, HttpError> {
    let db = db.get().await.clone();
    // One read transaction, so the finals and their slots match.
    let mut tx = db.begin().await?;
    let mut slots: HashMap<FinalId, Vec<FinalSlot>> = HashMap::new();
    // The heat of each slot, by id, name and code, for the slot groups.
    let mut slot_heats: HashMap<FinalId, Vec<(HeatId, String, String)>> = HashMap::new();
    for row in sqlx::query!(
        r#"
        SELECT
            final_slots.id as "id!: FinalSlotId",
            final_slots.final_id as "final_id!: FinalId",
            final_slots.heat_id as "heat_id!: HeatId",
            heats.name as "heat!",
            heats.code as "heat_code!",
            number,
            act_id as "act_id: ActId",
            (final_slots.started_at IS NOT NULL
                OR EXISTS (SELECT 1 FROM act_reruns WHERE final_slot_id = final_slots.id))
                as "started!: bool",
            finals.placement_published
        FROM final_slots
        JOIN finals ON finals.id = final_slots.final_id
        JOIN heats ON heats.id = final_slots.heat_id
        ORDER BY finals."order", finals.name, position
        "#
    )
    .fetch_all(&mut *tx)
    .await?
    {
        slot_heats.entry(row.final_id).or_default().push((
            row.heat_id,
            row.heat.clone(),
            row.heat_code.clone(),
        ));
        slots.entry(row.final_id).or_default().push(FinalSlot {
            id: row.id,
            label: finals::finalist_label(row.number, &row.heat_code),
            heat_id: row.heat_id,
            group_label: row.heat_code,
            number: row.number,
            act_id: row
                .act_id
                .filter(|_| results.is_some() || row.placement_published),
            started: row.started,
        });
    }
    let mut categories: HashMap<FinalId, Vec<String>> = HashMap::new();
    for row in sqlx::query!(
        r#"
        SELECT DISTINCT final_slots.final_id as "final_id!: FinalId", categories.name as "category!", categories."order"
        FROM final_slots
        JOIN categories ON categories.heat_id = final_slots.heat_id
        ORDER BY final_slots.final_id, categories."order", categories.name
        "#
    )
    .fetch_all(&mut *tx)
    .await?
    {
        categories
            .entry(row.final_id)
            .or_default()
            .push(row.category);
    }
    let rows = sqlx::query!(
        r#"
        SELECT
            id as "id!: FinalId",
            name as "name!",
            code as "code!",
            description,
            act_type as "act_type: ActType",
            is_single_male,
            "order",
            einfahrzeit_seconds,
            act_duration_seconds,
            judge_duration_seconds,
            placement_published,
            (SELECT id FROM timeplan WHERE timeplan.final_id = finals.id) as "timeplan_id: i64"
        FROM finals
        ORDER BY "order", name
        "#
    )
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;

    Ok(Json(
        rows.into_iter()
            .map(|row| {
                let slots = slots.remove(&row.id).unwrap_or_default();
                Final {
                    slot_groups: finals::group_slot_infos(
                        slot_heats
                            .remove(&row.id)
                            .unwrap_or_default()
                            .iter()
                            .map(|(id, name, code)| (*id, name.as_str(), code.as_str())),
                    ),
                    started: slots.iter().any(|slot| slot.started),
                    slots,
                    categories: categories.remove(&row.id).unwrap_or_default(),
                    id: row.id,
                    placement_published: row.placement_published,
                    name: row.name,
                    code: row.code,
                    description: row.description,
                    act_type: row.act_type,
                    is_single_male: row.is_single_male,
                    order: row.order,
                    einfahrzeit_seconds: row.einfahrzeit_seconds,
                    act_duration_seconds: row.act_duration_seconds,
                    judge_duration_seconds: row.judge_duration_seconds,
                    timeplan_id: row.timeplan_id,
                }
            })
            .collect(),
    ))
}
