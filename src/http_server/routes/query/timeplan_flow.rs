//! The timeplan as a flat list of what happens, in the order it starts in
//! (#627). A projection of the prediction: no times of its own.

use axum::{Extension, Json, extract::Query};
use time::{Duration, OffsetDateTime};
use tracing::instrument;

use crate::{
    http_server::{
        ClientError, HttpError,
        extractor::{auth::Granted, startlist::StartlistAccess},
        routes::query::predict_timeplan::{
            PredictTimeplanQuery, Timeplan, TimeplanEntry, TimeplanItemStatus, TimeplanSlot,
            predict,
        },
    },
    ids::{ActId, CategoryId, FinalId},
    reloadable_sqlite::ReloadableSqlite,
    roles::permit,
    timeplan::Audience,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum FlowKind {
    WarmUp,
    Act,
    /// A final's reserved slot.
    Finalist,
    /// A break inside a start block.
    Break,
    /// A custom timeplan entry: a break, an award ceremony, …
    Entry,
}

#[derive(Debug, serde::Serialize, utoipa::ToSchema)]
pub struct FlowItem {
    /// Stays the same when the order changes.
    pub id: String,
    pub kind: FlowKind,
    /// The timeplan entry it runs in; for `entry` items their own.
    pub block_id: i64,
    pub status: TimeplanItemStatus,
    #[serde(with = "time::serde::iso8601")]
    pub planned_start: OffsetDateTime,
    #[serde(with = "time::serde::iso8601")]
    pub planned_end: OffsetDateTime,
    #[serde(with = "time::serde::iso8601")]
    pub predicted_start: OffsetDateTime,
    #[serde(with = "time::serde::iso8601")]
    pub predicted_end: OffsetDateTime,
    #[serde(with = "time::serde::iso8601::option")]
    pub started_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::iso8601::option")]
    pub ended_at: Option<OffsetDateTime>,
    /// Acts and finalists: judged until then; may overlap the next item.
    #[serde(with = "time::serde::iso8601::option")]
    pub judged_until: Option<OffsetDateTime>,
    /// The performing act; `null` for an open finalist slot.
    pub act_id: Option<ActId>,
    /// The performing act's category.
    pub category_id: Option<CategoryId>,
    /// The final a finalist slot, or a direct act, runs in.
    pub final_id: Option<FinalId>,
    /// The break's or entry's label, or "1. Finalist (E EM)".
    pub label: Option<String>,
    pub start_number: Option<i64>,
    pub rerun: bool,
    /// An internal entry; never set for the public.
    pub internal: bool,
}

#[derive(Debug, serde::Serialize, utoipa::ToSchema)]
pub struct FlowStream {
    pub id: String,
    pub name: String,
    pub main: bool,
    /// In the order things start in; the order "Weiter" walks through.
    pub items: Vec<FlowItem>,
}

/// A start nothing calls any more, named like its item would be.
#[derive(Debug, serde::Serialize, utoipa::ToSchema)]
pub struct NeverCalled {
    pub act_id: Option<ActId>,
    /// Empty for an act without a title.
    pub label: String,
}

/// A start block, also an empty or skipped one without items.
#[derive(Debug, serde::Serialize, utoipa::ToSchema)]
pub struct FlowBlock {
    pub id: i64,
    pub name: String,
    pub description: String,
    pub category_id: Option<CategoryId>,
    pub final_id: Option<FinalId>,
    /// The block that shows in its place, under both names.
    pub merged_into: Option<i64>,
    pub status: TimeplanItemStatus,
    #[serde(with = "time::serde::iso8601")]
    pub planned_start: OffsetDateTime,
    /// With the last judging, as planned.
    #[serde(with = "time::serde::iso8601")]
    pub planned_end: OffsetDateTime,
    #[serde(with = "time::serde::iso8601")]
    pub predicted_start: OffsetDateTime,
    #[serde(with = "time::serde::iso8601::option")]
    pub ended_at: Option<OffsetDateTime>,
    /// Starts added after the block ended: nothing calls them any more.
    pub never_called: Vec<NeverCalled>,
}

#[derive(Debug, serde::Serialize, utoipa::ToSchema)]
pub struct TimeplanFlow {
    pub delay_seconds: i64,
    pub streams: Vec<FlowStream>,
    pub blocks: Vec<FlowBlock>,
}

/// As the prediction frees a jury: the planned act and judging time after the
/// start, but never before the act is over.
fn judged_until(
    start: OffsetDateTime,
    end: OffsetDateTime,
    act_seconds: i64,
    judge_seconds: i64,
) -> OffsetDateTime {
    end.max(start + Duration::seconds(act_seconds + judge_seconds))
}

fn flow(timeplan: Timeplan) -> TimeplanFlow {
    let mut blocks = vec![];
    // Entries that have started come first, as "Weiter" walks them.
    let (mut items, mut upcoming) = (vec![], vec![]);
    for item in timeplan.items {
        let into = if item.started_at.is_some() {
            &mut items
        } else {
            &mut upcoming
        };
        let entry_item = |id: String, kind: FlowKind| FlowItem {
            id,
            kind,
            block_id: item.id,
            status: TimeplanItemStatus::Planned,
            planned_start: item.planned_start,
            planned_end: item.planned_end,
            predicted_start: item.predicted_start,
            predicted_end: item.predicted_end,
            started_at: None,
            ended_at: None,
            judged_until: None,
            act_id: None,
            category_id: None,
            final_id: None,
            label: None,
            start_number: None,
            rerun: false,
            internal: false,
        };
        match item.timeplan_entry {
            TimeplanEntry::Custom {
                label, internal, ..
            } => into.push(FlowItem {
                status: item.status,
                started_at: item.started_at,
                ended_at: item.ended_at,
                label: Some(label),
                internal,
                ..entry_item(format!("entry:{}", item.id), FlowKind::Entry)
            }),
            TimeplanEntry::Acts {
                name,
                description,
                merged_into,
                home_category_id,
                final_id,
                warmup_seconds,
                slots,
                ..
            } => {
                let mut runs = vec![];
                let mut never_called = vec![];
                let empty = slots.iter().all(|s| matches!(s, TimeplanSlot::Break(_)));
                for slot in slots.into_iter().filter(|_| !empty) {
                    let run = match slot {
                        TimeplanSlot::Act(act) => {
                            let id = act.rerun.map_or_else(
                                || format!("act:{}", act.id),
                                |rerun| format!("rerun:{rerun}"),
                            );
                            FlowItem {
                                status: act.status,
                                planned_start: act.planned_start,
                                planned_end: act.planned_end,
                                predicted_start: act.predicted_start,
                                predicted_end: act.predicted_end,
                                started_at: act.started_at,
                                ended_at: act.ended_at,
                                judged_until: Some(judged_until(
                                    act.predicted_start,
                                    act.predicted_end,
                                    act.act_duration_seconds,
                                    act.judge_duration_seconds,
                                )),
                                act_id: Some(act.id),
                                category_id: Some(act.category_id),
                                final_id: act.final_id,
                                start_number: act.start_number,
                                rerun: act.rerun.is_some(),
                                label: Some(act.name),
                                ..entry_item(id, FlowKind::Act)
                            }
                        }
                        TimeplanSlot::Finalist(f) => {
                            let id = f.rerun.map_or_else(
                                || format!("finalist:{}:{}", f.heat_id, f.number),
                                |rerun| format!("rerun:{rerun}"),
                            );
                            FlowItem {
                                status: f.status,
                                planned_start: f.planned_start,
                                planned_end: f.planned_end,
                                predicted_start: f.predicted_start,
                                predicted_end: f.predicted_end,
                                started_at: f.started_at,
                                ended_at: f.ended_at,
                                judged_until: Some(judged_until(
                                    f.predicted_start,
                                    f.predicted_end,
                                    f.act_duration_seconds,
                                    f.judge_duration_seconds,
                                )),
                                act_id: f.act.as_ref().map(|act| act.id),
                                category_id: f.act.as_ref().map(|act| act.category_id),
                                final_id: Some(f.final_id),
                                start_number: f.start_number,
                                rerun: f.rerun.is_some(),
                                label: Some(f.act.map_or(f.label, |act| act.name)),
                                ..entry_item(id, FlowKind::Finalist)
                            }
                        }
                        TimeplanSlot::Break(pause) => FlowItem {
                            status: pause.status,
                            planned_start: pause.planned_start,
                            planned_end: pause.planned_end,
                            predicted_start: pause.predicted_start,
                            predicted_end: pause.predicted_end,
                            started_at: pause.started_at,
                            ended_at: pause.ended_at,
                            label: Some(pause.label),
                            ..entry_item(format!("break:{}", pause.id), FlowKind::Break)
                        },
                    };
                    if item.status == TimeplanItemStatus::Ended
                        && run.status == TimeplanItemStatus::Planned
                    {
                        never_called.push(NeverCalled {
                            act_id: run.act_id,
                            label: run.label.unwrap_or_default(),
                        });
                    } else {
                        runs.push(run);
                    }
                }
                if warmup_seconds > 0 && !runs.is_empty() {
                    // Over once the first start runs, or the block has ended.
                    let first_started = runs.iter().filter_map(|r| r.started_at).min();
                    let over = first_started.or(item.ended_at);
                    let warmup = Duration::seconds(warmup_seconds);
                    into.push(FlowItem {
                        status: match (item.started_at, over) {
                            (None, _) => TimeplanItemStatus::Planned,
                            (Some(_), None) => TimeplanItemStatus::Started,
                            (Some(_), Some(_)) => TimeplanItemStatus::Ended,
                        },
                        planned_end: item.planned_start + warmup,
                        predicted_end: over.unwrap_or(item.predicted_start + warmup),
                        started_at: item.started_at,
                        ended_at: over,
                        ..entry_item(format!("warmup:{}", item.id), FlowKind::WarmUp)
                    });
                }
                into.append(&mut runs);
                blocks.push(FlowBlock {
                    id: item.id,
                    name,
                    description,
                    category_id: home_category_id,
                    final_id,
                    merged_into,
                    status: item.status,
                    planned_start: item.planned_start,
                    planned_end: item.planned_end,
                    predicted_start: item.predicted_start,
                    ended_at: item.ended_at,
                    never_called,
                });
            }
        }
    }
    items.append(&mut upcoming);
    TimeplanFlow {
        delay_seconds: timeplan.offset,
        // Today's timeplan is one row; #620 adds more.
        streams: vec![FlowStream {
            id: "main".to_string(),
            name: "Wettbewerb".to_string(),
            main: true,
            items,
        }],
        blocks,
    }
}

/// The timeplan as a flat list per stream, in the order things start in.
/// Before an admin published the timeplan only the organizer team gets it.
#[utoipa::path(
    get,
    tags=["query", "timeplan"],
    path="/timeplan_flow",
    params(PredictTimeplanQuery),
    responses(
        (status=200, content_type="application/json", body=TimeplanFlow),
        (status=403, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db))]
pub async fn timeplan_flow(
    _: StartlistAccess,
    Extension(db): Extension<ReloadableSqlite>,
    internal: Option<Granted<permit::ViewInternalEntries>>,
    Query(query): Query<PredictTimeplanQuery>,
) -> Result<Json<TimeplanFlow>, HttpError> {
    let db = db.get().await.clone();
    let audience = if internal.is_some() && !query.public {
        Audience::OrganizerTeam
    } else {
        Audience::Public
    };
    Ok(Json(flow(predict(&db, audience).await?)))
}
