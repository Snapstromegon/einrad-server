use std::collections::HashMap;

use crate::act_format::ActFormat;
use crate::ids::{ActId, CategoryId, FinalId, FinalSlotId, HeatId};
use axum::{Extension, Json, extract::Query};
use tracing::instrument;

use crate::{
    http_server::{
        ClientError, HttpError,
        extractor::{auth::Granted, startlist::StartlistAccess},
    },
    info_board::BoardState,
    reloadable_sqlite::ReloadableSqlite,
    roles::permit,
    timeplan::{self, Audience, EntryKind, HallVideo, Slot, Start},
};

/// Who judges an act: each heat has one jury, a final's finalists share the
/// final's, a category without heat is judged on its own.
#[derive(Clone, Copy, Eq, Hash, PartialEq)]
enum JuryKey {
    Heat(HeatId),
    Category(CategoryId),
    Final(FinalId),
}

/// The jury of an act: the final's if it starts directly in one (`final_id`),
/// else its heat's, or its category's if it has no heat.
fn act_jury(
    categories: &HashMap<CategoryId, timeplan::CategoryInfo>,
    act: &timeplan::ActSlot,
    final_id: Option<FinalId>,
) -> JuryKey {
    if let Some(final_id) = final_id {
        return JuryKey::Final(final_id);
    }
    categories
        .get(&act.category_id)
        .and_then(|c| c.heat_id)
        .map_or(JuryKey::Category(act.category_id), JuryKey::Heat)
}

/// When the floor and the juries of one block are free again, planned or
/// predicted (see ADR 0027).
struct BlockClock {
    /// The previous slot of the block has ended (act time, no judging).
    floor: time::OffsetDateTime,
    /// When each jury has judged its latest act.
    juries: HashMap<JuryKey, time::OffsetDateTime>,
}

impl BlockClock {
    fn new(floor: time::OffsetDateTime) -> Self {
        Self {
            floor,
            juries: HashMap::new(),
        }
    }

    /// When the floor and everyone are free: a break starts here, the block
    /// and the next entry end here.
    fn all_free(&self) -> time::OffsetDateTime {
        self.juries.values().fold(self.floor, |a, b| a.max(*b))
    }

    /// When the next slot of `jury` (or a break, without one) can start.
    fn free_for(&self, jury: Option<JuryKey>) -> time::OffsetDateTime {
        match jury {
            Some(jury) => self
                .floor
                .max(self.juries.get(&jury).copied().unwrap_or(self.floor)),
            None => self.all_free(),
        }
    }

    /// `jury` rides from `start` for `act_duration` and is judged after it.
    fn ride(
        &mut self,
        jury: JuryKey,
        start: time::OffsetDateTime,
        act_duration: time::Duration,
        judge_duration: time::Duration,
    ) {
        self.floor = start + act_duration;
        self.juries.insert(jury, self.floor + judge_duration);
    }

    /// Everyone pauses until `end`.
    fn pause_until(&mut self, end: time::OffsetDateTime) {
        self.floor = end;
        self.juries.clear();
    }
}

#[derive(Debug, serde::Serialize, utoipa::ToSchema)]
pub struct TimeplanAct {
    pub status: TimeplanItemStatus,
    pub id: ActId,
    /// The rerun's slot id if this is a rerun (Wiederholung) of the act.
    pub rerun: Option<i64>,
    pub name: String,
    /// Event-wide; `null` only if it isn't planned (ADR 0040).
    pub start_number: Option<i64>,
    /// The final it starts in directly, as its heat's Vorlauf is skipped.
    pub final_id: Option<FinalId>,
    /// The act's own category; in a mixed block it differs from the block's.
    pub category_id: CategoryId,
    pub category: String,
    pub category_description: String,
    /// The category's age limits, for showing an age group (`U11`, `15+`).
    pub min_age: Option<f64>,
    pub under_age: Option<f64>,
    pub act_duration_seconds: i64,
    pub judge_duration_seconds: i64,
    #[serde(with = "time::serde::iso8601::option")]
    pub started_at: Option<time::OffsetDateTime>,
    #[serde(with = "time::serde::iso8601::option")]
    pub ended_at: Option<time::OffsetDateTime>,
    /// When the act's music first started while it ran; the act timer counts
    /// from here.
    #[serde(with = "time::serde::iso8601::option")]
    pub music_started_at: Option<time::OffsetDateTime>,
    pub act_format: ActFormat,
    pub hall_video: HallVideo,
    pub video_version: Option<String>,
    #[serde(with = "time::serde::iso8601")]
    pub predicted_start: time::OffsetDateTime,
    #[serde(with = "time::serde::iso8601")]
    pub predicted_end: time::OffsetDateTime,
    #[serde(with = "time::serde::iso8601")]
    pub planned_start: time::OffsetDateTime,
    #[serde(with = "time::serde::iso8601")]
    pub planned_end: time::OffsetDateTime,
}

/// A break inside a start block, e.g. an extra warm-up. It runs until
/// "Weiter" ends it; `duration_seconds` is only its plan.
#[derive(Debug, serde::Serialize, utoipa::ToSchema)]
pub struct TimeplanBreak {
    pub status: TimeplanItemStatus,
    pub id: i64,
    pub label: String,
    pub duration_seconds: i64,
    /// What the info board shows while it runs.
    pub info_board: BoardState,
    #[serde(with = "time::serde::iso8601::option")]
    pub started_at: Option<time::OffsetDateTime>,
    #[serde(with = "time::serde::iso8601::option")]
    pub ended_at: Option<time::OffsetDateTime>,
    #[serde(with = "time::serde::iso8601")]
    pub predicted_start: time::OffsetDateTime,
    #[serde(with = "time::serde::iso8601")]
    pub predicted_end: time::OffsetDateTime,
    #[serde(with = "time::serde::iso8601")]
    pub planned_start: time::OffsetDateTime,
    #[serde(with = "time::serde::iso8601")]
    pub planned_end: time::OffsetDateTime,
}

/// A reserved slot of a final, e.g. "3. Finalist (E EM 1)": it runs and is
/// judged like an act. Planned before the finalists are known; once the
/// final's placement is published, `act` is the act placed in it.
#[derive(Debug, serde::Serialize, utoipa::ToSchema)]
pub struct TimeplanFinalist {
    pub status: TimeplanItemStatus,
    pub id: FinalSlotId,
    /// The rerun's slot id if this is a rerun (Wiederholung) of the slot.
    pub rerun: Option<i64>,
    /// The slot's own event-wide number, not the placed act's.
    pub start_number: Option<i64>,
    /// "3. Finalist (E EM 1)".
    pub label: String,
    pub final_id: FinalId,
    pub final_name: String,
    pub final_description: String,
    /// The heat the finalist comes from, by id.
    pub heat_id: HeatId,
    /// The name of the heat the finalist comes from, e.g. "E EM 1".
    pub group_label: String,
    /// Counts within the group.
    pub number: i64,
    /// The act placed in the slot, once the placement is published.
    pub act: Option<TimeplanFinalistAct>,
    pub act_duration_seconds: i64,
    pub judge_duration_seconds: i64,
    #[serde(with = "time::serde::iso8601::option")]
    pub started_at: Option<time::OffsetDateTime>,
    #[serde(with = "time::serde::iso8601::option")]
    pub ended_at: Option<time::OffsetDateTime>,
    /// When the placed act's music first started while the slot ran; the
    /// timer counts from here.
    #[serde(with = "time::serde::iso8601::option")]
    pub music_started_at: Option<time::OffsetDateTime>,
    #[serde(with = "time::serde::iso8601")]
    pub predicted_start: time::OffsetDateTime,
    #[serde(with = "time::serde::iso8601")]
    pub predicted_end: time::OffsetDateTime,
    #[serde(with = "time::serde::iso8601")]
    pub planned_start: time::OffsetDateTime,
    #[serde(with = "time::serde::iso8601")]
    pub planned_end: time::OffsetDateTime,
}

/// The act placed in a final's slot. Its song plays in the slot.
#[derive(Debug, serde::Serialize, utoipa::ToSchema)]
pub struct TimeplanFinalistAct {
    pub id: ActId,
    pub name: String,
    /// The act's category, from its heat.
    pub category_id: CategoryId,
    pub category: String,
    pub category_description: String,
    /// The category's age limits, for showing an age group (`U11`, `15+`).
    pub min_age: Option<f64>,
    pub under_age: Option<f64>,
    pub act_format: ActFormat,
    pub hall_video: HallVideo,
    pub video_version: Option<String>,
}

#[derive(Debug, serde::Serialize, utoipa::ToSchema)]
pub enum TimeplanSlot {
    Act(TimeplanAct),
    Break(TimeplanBreak),
    Finalist(TimeplanFinalist),
}

#[derive(Debug, serde::Serialize, utoipa::ToSchema)]
pub enum TimeplanEntry {
    /// A start block: acts (of any category) and breaks, or a final's
    /// reserved slots.
    Acts {
        /// The short name: the block's own label, e.g. "Nachstarter",
        /// otherwise the home category's (or final's) name. With other blocks
        /// merged into it, all their names: "EWU13 + EMU13".
        name: String,
        /// What to show: like `name`, with the home's description.
        description: String,
        /// The id of the block that runs all of this one's starts and shows
        /// in its place, under both names.
        merged_into: Option<i64>,
        /// The category whose acts run here by default, by id and name.
        home_category_id: Option<CategoryId>,
        home_category: Option<String>,
        /// The final whose starts run here by default instead of a
        /// category's, by id and name.
        final_id: Option<FinalId>,
        final_name: Option<String>,
        /// The categories of the block's acts, in order of appearance.
        categories: Vec<String>,
        duration_seconds: i64,
        /// The configured warm-up: the block's own or the home category's.
        einfahrzeit_seconds: i64,
        /// The warm-up this block really gets: none for an empty block, and a
        /// block sharing the warm-up of an empty category before it gets
        /// that one (see `crate::timeplan::effective_warmups`).
        warmup_seconds: i64,
        /// The order was edited by hand (`set_block_order`).
        manually_ordered: bool,
        /// A block of a category whose heat's Vorlauf is skipped ("Vorlauf
        /// entfällt"): its acts start directly in the final, so it runs none
        /// of them and takes no time.
        preliminary_skipped: bool,
        slots: Vec<TimeplanSlot>,
    },
    Custom {
        label: String,
        duration_seconds: i64,
        /// What the info board shows while it runs.
        info_board: BoardState,
        /// Only the organizer team sees it (Interner Zeitplaneintrag).
        internal: bool,
    },
}

impl TimeplanEntry {
    pub fn duration(&self) -> time::Duration {
        match self {
            TimeplanEntry::Acts {
                duration_seconds, ..
            } => time::Duration::seconds(*duration_seconds),
            TimeplanEntry::Custom {
                duration_seconds, ..
            } => time::Duration::seconds(*duration_seconds),
        }
    }

    /// The acts that play in a start block, in order: its acts and the acts
    /// placed in its finalist slots, each with its format and its slot's
    /// status.
    pub fn acts(&self) -> impl Iterator<Item = (ActId, ActFormat, &TimeplanItemStatus)> {
        let slots = match self {
            TimeplanEntry::Acts { slots, .. } => slots.as_slice(),
            TimeplanEntry::Custom { .. } => &[],
        };
        slots.iter().filter_map(|slot| match slot {
            TimeplanSlot::Act(act) => Some((act.id, act.act_format, &act.status)),
            TimeplanSlot::Finalist(finalist) => {
                let act = finalist.act.as_ref()?;
                Some((act.id, act.act_format, &finalist.status))
            }
            TimeplanSlot::Break(_) => None,
        })
    }
}

#[derive(Debug, serde::Serialize, utoipa::ToSchema, Eq, PartialEq)]
pub enum TimeplanItemStatus {
    Planned,
    Started,
    Ended,
}

impl TimeplanItemStatus {
    fn of(
        started_at: Option<time::OffsetDateTime>,
        ended_at: Option<time::OffsetDateTime>,
    ) -> Result<Self, HttpError> {
        match (started_at, ended_at) {
            (Some(_), Some(_)) => Ok(Self::Ended),
            (Some(_), None) => Ok(Self::Started),
            (None, None) => Ok(Self::Planned),
            (None, Some(_)) => Err(HttpError::ErrorMessages(
                "Ungültiger Zeitplaneintrag".to_string(),
            )),
        }
    }
}

#[derive(Debug, serde::Serialize, utoipa::ToSchema)]
pub struct TimeplanItem {
    /// The timeplan entry's id.
    pub id: i64,
    pub status: TimeplanItemStatus,
    #[serde(with = "time::serde::iso8601")]
    pub predicted_start: time::OffsetDateTime,
    #[serde(with = "time::serde::iso8601")]
    pub predicted_end: time::OffsetDateTime,
    #[serde(with = "time::serde::iso8601")]
    pub planned_start: time::OffsetDateTime,
    #[serde(with = "time::serde::iso8601")]
    pub planned_end: time::OffsetDateTime,
    pub planned_duration: i64,
    #[serde(with = "time::serde::iso8601::option")]
    pub started_at: Option<time::OffsetDateTime>,
    #[serde(with = "time::serde::iso8601::option")]
    pub ended_at: Option<time::OffsetDateTime>,
    pub timeplan_entry: TimeplanEntry,
}

#[derive(Debug, serde::Serialize, utoipa::ToSchema)]
pub struct Timeplan {
    pub offset: i64,
    pub items: Vec<TimeplanItem>,
}

#[derive(Debug, serde::Deserialize, utoipa::IntoParams)]
pub struct PredictTimeplanQuery {
    /// Leave out the internal entries even for the organizer team, e.g. for
    /// the info board.
    #[serde(default)]
    pub(crate) public: bool,
}

/// Predicts when each timeplan entry, act and break starts and ends. Before
/// an admin published the timeplan only the organizer team gets it.
#[utoipa::path(
    get,
    tags=["query", "timeplan"],
    path="/predict_timeplan",
    params(PredictTimeplanQuery),
    responses(
        (status=200, content_type="application/json", body=Timeplan),
        (status=403, content_type="application/json", body=ClientError),
        (status=404, content_type="application/json", body=ClientError),
        (status=500, content_type="application/json", body=ClientError),
    ),
)]
#[instrument(skip(db))]
pub async fn predict_timeplan(
    _: StartlistAccess,
    Extension(db): Extension<ReloadableSqlite>,
    internal: Option<Granted<permit::ViewInternalEntries>>,
    Query(query): Query<PredictTimeplanQuery>,
) -> Result<Json<Timeplan>, HttpError> {
    let db = db.get().await.clone();
    let audience = if internal.is_some() && !query.public {
        Audience::OrganizerTeam
    } else {
        Audience::Public
    };
    Ok(Json(predict(&db, audience).await?))
}

/// The prediction behind `predict_timeplan`, also used by the startlist CSV,
/// the player hub and the metrics.
pub async fn predict(db: &sqlx::SqlitePool, audience: Audience) -> Result<Timeplan, HttpError> {
    // One read transaction, so the blocks and acts are read consistently.
    let mut tx = db.begin().await?;
    let loaded = timeplan::load_for(&mut tx, audience).await?;
    tx.commit().await?;
    predict_from(loaded, time::OffsetDateTime::now_utc())
}

/// The name and description of a start block, joined with those of the blocks
/// merged into it.
fn block_names(loaded: &timeplan::Timeplan, block: &timeplan::Entry) -> (String, String) {
    let (names, descriptions): (Vec<_>, Vec<_>) = loaded
        .parts_of(block)
        .into_iter()
        .map(|part| {
            let home = part
                .category_id
                .and_then(|id| loaded.categories.get(&id))
                .or_else(|| part.final_id.and_then(|id| loaded.finals.get(&id)));
            let label = part.label.as_deref().filter(|l| !l.trim().is_empty());
            let name = label
                .or(part.category.as_deref())
                .or(part.final_name.as_deref())
                .unwrap_or("Startblock");
            let description = label
                .or(home.map(|h| h.description.as_str()))
                .unwrap_or(name);
            (name, description)
        })
        .unzip();
    (names.join(" + "), descriptions.join(" + "))
}

/// The prediction for a loaded timeplan at `now`.
pub fn predict_from(
    loaded: timeplan::Timeplan,
    now: time::OffsetDateTime,
) -> Result<Timeplan, HttpError> {
    // A merged block doesn't show, so it needs no start.
    let Some(first_entry) = loaded.entries.iter().find(|e| e.merged_into.is_none()) else {
        return Ok(Timeplan {
            offset: 0,
            items: vec![],
        });
    };
    let mut next_planned_start_time =
        first_entry
            .earliest_start_time
            .ok_or(HttpError::ErrorMessages(
                "Der erste Zeitplaneintrag braucht eine früheste Startzeit.".to_string(),
            ))?;

    let mut next_predicted_start_time = now.max(next_planned_start_time);

    let mut timeplan = Timeplan {
        offset: 0,
        items: vec![],
    };

    // The offset is the predicted delay of the next step that hasn't started
    // (an act, a break, or an entry's start). Once everything has started,
    // it's the delay of the last start. It doesn't jump between acts or at
    // the end.
    let mut next_offset = None;
    let mut last_offset = None;

    let names: Vec<(String, String)> = loaded
        .entries
        .iter()
        .map(|entry| block_names(&loaded, entry))
        .collect();
    for (entry, (name, description)) in loaded.entries.into_iter().zip(names) {
        if let Some(earliest_start_time) = entry.earliest_start_time {
            next_planned_start_time = earliest_start_time.max(next_planned_start_time);
            next_predicted_start_time = entry
                .started_at
                .unwrap_or(earliest_start_time.max(next_predicted_start_time));
        }

        let item_planned_start_time = next_planned_start_time;
        let item_predicted_start_time = next_predicted_start_time;
        if let Some(started_at) = entry.started_at {
            last_offset = Some((started_at - item_planned_start_time).whole_seconds());
        } else if next_offset.is_none() {
            next_offset =
                Some((item_predicted_start_time - item_planned_start_time).whole_seconds());
        }

        let timeplan_entry = match entry.kind {
            EntryKind::Acts => {
                let empty = entry.is_empty();
                let block_start = next_planned_start_time;
                next_predicted_start_time += time::Duration::seconds(entry.warmup_seconds);
                next_planned_start_time += time::Duration::seconds(entry.warmup_seconds);
                let mut planned = BlockClock::new(next_planned_start_time);
                let mut predicted = BlockClock::new(next_predicted_start_time);

                let mut categories: Vec<String> = vec![];
                let mut slots = vec![];
                for slot in &entry.slots {
                    // An empty block is skipped, its breaks too: they take no
                    // time.
                    if empty {
                        if let Slot::Break(pause) = slot {
                            slots.push(TimeplanSlot::Break(TimeplanBreak {
                                status: TimeplanItemStatus::of(pause.started_at, pause.ended_at)?,
                                id: pause.id,
                                info_board: pause.info_board.clone(),
                                label: pause.label.clone(),
                                duration_seconds: pause.duration_seconds,
                                started_at: pause.started_at,
                                ended_at: pause.ended_at,
                                predicted_start: item_predicted_start_time,
                                predicted_end: item_predicted_start_time,
                                planned_start: block_start,
                                planned_end: block_start,
                            }));
                        }
                        continue;
                    }

                    // A rerun runs like its start; only its progress is its own.
                    let (run, rerun) = slot.run();
                    let direct_final = run
                        .act()
                        .and_then(|act| loaded.direct_acts.get(&act.id).copied());
                    let jury = match run {
                        Slot::Act(act) => Some(act_jury(&loaded.categories, act, direct_final)),
                        Slot::Finalist(finalist) => Some(JuryKey::Final(finalist.final_id)),
                        Slot::Break(_) | Slot::Rerun { .. } => None,
                    };
                    let planned_start = planned.free_for(jury);
                    let predicted_start = slot
                        .started_at()
                        .unwrap_or_else(|| now.max(predicted.free_for(jury)));
                    if let Some(started_at) = slot.started_at() {
                        last_offset = Some((started_at - planned_start).whole_seconds());
                    } else if next_offset.is_none() {
                        next_offset = Some((predicted_start - planned_start).whole_seconds());
                    }

                    match run {
                        Slot::Act(act) => {
                            let category = loaded.categories.get(&act.category_id);
                            let act_duration = time::Duration::seconds(
                                category.map_or(0, |c| c.act_duration_seconds),
                            );
                            let judge_duration = time::Duration::seconds(
                                category.map_or(0, |c| c.judge_duration_seconds),
                            );
                            if !categories.contains(&act.category) {
                                categories.push(act.category.clone());
                            }
                            slots.push(TimeplanSlot::Act(TimeplanAct {
                                status: TimeplanItemStatus::of(act.started_at, act.ended_at)?,
                                id: act.id,
                                rerun,
                                name: act.name.clone(),
                                start_number: loaded
                                    .start_numbers
                                    .get(&Start::Act(act.id))
                                    .copied(),
                                final_id: direct_final,
                                category_id: act.category_id,
                                category: act.category.clone(),
                                category_description: category.map_or_else(
                                    || act.category.clone(),
                                    |c| c.description.clone(),
                                ),
                                min_age: category.and_then(|c| c.min_age),
                                under_age: category.and_then(|c| c.under_age),
                                act_duration_seconds: act_duration.whole_seconds(),
                                judge_duration_seconds: judge_duration.whole_seconds(),
                                started_at: act.started_at,
                                ended_at: act.ended_at,
                                music_started_at: act.music_started_at,
                                act_format: act.act_format,
                                hall_video: act.hall_video,
                                video_version: act.video_version.clone(),
                                predicted_start,
                                predicted_end: act
                                    .ended_at
                                    .unwrap_or(predicted_start + act_duration),
                                planned_start,
                                planned_end: planned_start + act_duration,
                            }));
                            let jury = act_jury(&loaded.categories, act, direct_final);
                            planned.ride(jury, planned_start, act_duration, judge_duration);
                            predicted.ride(jury, predicted_start, act_duration, judge_duration);
                        }
                        Slot::Break(pause) => {
                            let duration = time::Duration::seconds(pause.duration_seconds);
                            slots.push(TimeplanSlot::Break(TimeplanBreak {
                                status: TimeplanItemStatus::of(pause.started_at, pause.ended_at)?,
                                id: pause.id,
                                info_board: pause.info_board.clone(),
                                label: pause.label.clone(),
                                duration_seconds: pause.duration_seconds,
                                started_at: pause.started_at,
                                ended_at: pause.ended_at,
                                predicted_start,
                                predicted_end: pause.ended_at.unwrap_or(predicted_start + duration),
                                planned_start,
                                planned_end: planned_start + duration,
                            }));
                            // Ending a break starts the next slot right away.
                            planned.pause_until(planned_start + duration);
                            predicted
                                .pause_until(pause.ended_at.unwrap_or(predicted_start + duration));
                        }
                        Slot::Finalist(finalist) => {
                            let info = loaded.finals.get(&finalist.final_id);
                            let act_duration =
                                time::Duration::seconds(info.map_or(0, |f| f.act_duration_seconds));
                            let judge_duration = time::Duration::seconds(
                                info.map_or(0, |f| f.judge_duration_seconds),
                            );
                            slots.push(TimeplanSlot::Finalist(TimeplanFinalist {
                                status: TimeplanItemStatus::of(
                                    finalist.started_at,
                                    finalist.ended_at,
                                )?,
                                id: finalist.id,
                                rerun,
                                start_number: loaded
                                    .start_numbers
                                    .get(&Start::Finalist(finalist.heat_id, finalist.number))
                                    .copied(),
                                label: finalist.label(),
                                final_id: finalist.final_id,
                                final_name: finalist.final_name.clone(),
                                final_description: info.map_or_else(
                                    || finalist.final_name.clone(),
                                    |f| f.description.clone(),
                                ),
                                heat_id: finalist.heat_id,
                                group_label: finalist.group_label.clone(),
                                number: finalist.number,
                                act: finalist.act.as_ref().map(|act| TimeplanFinalistAct {
                                    id: act.id,
                                    name: act.name.clone(),
                                    category_id: act.category_id,
                                    category: act.category.clone(),
                                    category_description: loaded
                                        .categories
                                        .get(&act.category_id)
                                        .map_or_else(
                                            || act.category.clone(),
                                            |c| c.description.clone(),
                                        ),
                                    min_age: loaded
                                        .categories
                                        .get(&act.category_id)
                                        .and_then(|c| c.min_age),
                                    under_age: loaded
                                        .categories
                                        .get(&act.category_id)
                                        .and_then(|c| c.under_age),
                                    act_format: act.act_format,
                                    hall_video: act.hall_video,
                                    video_version: act.video_version.clone(),
                                }),
                                act_duration_seconds: act_duration.whole_seconds(),
                                judge_duration_seconds: judge_duration.whole_seconds(),
                                started_at: finalist.started_at,
                                ended_at: finalist.ended_at,
                                music_started_at: finalist.music_started_at,
                                predicted_start,
                                predicted_end: finalist
                                    .ended_at
                                    .unwrap_or(predicted_start + act_duration),
                                planned_start,
                                planned_end: planned_start + act_duration,
                            }));
                            let jury = JuryKey::Final(finalist.final_id);
                            planned.ride(jury, planned_start, act_duration, judge_duration);
                            predicted.ride(jury, predicted_start, act_duration, judge_duration);
                        }
                        Slot::Rerun { .. } => unreachable!("a rerun runs an act or a finalist"),
                    }
                }

                // The next entry waits for the floor and every jury.
                next_planned_start_time = planned.all_free();
                next_predicted_start_time = predicted.all_free();

                TimeplanEntry::Acts {
                    name,
                    description,
                    merged_into: entry.merged_into,
                    home_category_id: entry.category_id,
                    home_category: entry.category,
                    final_id: entry.final_id,
                    final_name: entry.final_name,
                    categories,
                    duration_seconds: (next_planned_start_time - block_start).whole_seconds(),
                    einfahrzeit_seconds: entry.einfahrzeit_seconds,
                    warmup_seconds: entry.warmup_seconds,
                    manually_ordered: entry.manually_ordered,
                    preliminary_skipped: entry.preliminary_skipped,
                    slots,
                }
            }
            EntryKind::Custom => match (entry.duration_seconds, entry.label, entry.info_board) {
                (Some(duration), Some(label), Some(info_board)) => {
                    next_predicted_start_time += time::Duration::seconds(duration);
                    next_planned_start_time += time::Duration::seconds(duration);
                    TimeplanEntry::Custom {
                        label,
                        duration_seconds: duration,
                        info_board,
                        internal: entry.internal,
                    }
                }
                _ => {
                    return Err(HttpError::ErrorMessages(
                        "Ungültiger Zeitplaneintrag".to_string(),
                    ));
                }
            },
        };

        let item = TimeplanItem {
            id: entry.id,
            status: TimeplanItemStatus::of(entry.started_at, entry.ended_at)?,
            predicted_start: entry.started_at.unwrap_or(item_predicted_start_time),
            predicted_end: entry
                .ended_at
                .unwrap_or(item_predicted_start_time + timeplan_entry.duration()),
            planned_start: item_planned_start_time,
            planned_end: item_planned_start_time + timeplan_entry.duration(),
            planned_duration: timeplan_entry.duration().whole_seconds(),
            started_at: entry.started_at,
            ended_at: entry.ended_at,
            timeplan_entry,
        };

        timeplan.items.push(item);
    }

    timeplan.offset = next_offset.or(last_offset).unwrap_or(0);

    Ok(timeplan)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::InfoBoardStateId;
    use crate::info_board::{BoardBlock, BoardMode};
    use crate::timeplan::{ActSlot, BreakSlot, CategoryInfo, Entry, FinalistSlot, planned_starts};
    use time::macros::datetime;
    use time::{Duration, OffsetDateTime};

    const START: OffsetDateTime = datetime!(2026-05-01 10:00 UTC);
    const WARMUP: i64 = 10;

    fn at(minutes: i64) -> OffsetDateTime {
        START + Duration::minutes(minutes)
    }

    fn info(act_minutes: i64, judge_minutes: i64, heat_id: Option<HeatId>) -> CategoryInfo {
        CategoryInfo {
            description: "Kategorie".into(),
            heat_id,
            min_age: None,
            under_age: None,
            einfahrzeit_seconds: WARMUP * 60,
            act_duration_seconds: act_minutes * 60,
            judge_duration_seconds: judge_minutes * 60,
        }
    }

    fn act(category_id: CategoryId) -> Slot {
        Slot::Act(ActSlot {
            id: ActId::new(),
            name: "Max Müller".into(),
            category_id,
            category: "EWU11".into(),
            started_at: None,
            ended_at: None,
            music_started_at: None,
            act_format: ActFormat::Live,
            hall_video: HallVideo::Missing,
            video_version: None,
            stored: true,
        })
    }

    /// Minutes after the start, for acts that already ride (or rode).
    fn ridden(slot: Slot, started: i64, ended: Option<i64>) -> Slot {
        let Slot::Act(mut act) = slot else {
            panic!("not an act")
        };
        act.started_at = Some(at(started));
        act.ended_at = ended.map(at);
        Slot::Act(act)
    }

    fn finalist(final_id: FinalId) -> Slot {
        Slot::Finalist(FinalistSlot {
            id: FinalSlotId::new(),
            final_id,
            final_name: "E EW".into(),
            heat_id: HeatId::new(),
            group_label: "E EW".into(),
            number: 1,
            act: None,
            started_at: None,
            ended_at: None,
            music_started_at: None,
        })
    }

    fn pause(minutes: i64) -> Slot {
        Slot::Break(BreakSlot {
            id: 1,
            info_board: BoardState {
                id: InfoBoardStateId::new(),
                mode: BoardMode::Together,
                rotation_seconds: None,
                blocks: vec![BoardBlock::Countdown],
                show_name: true,
                show_sidebar: true,
            },
            label: "Pause".into(),
            duration_seconds: minutes * 60,
            started_at: None,
            ended_at: None,
        })
    }

    #[test]
    fn planned_starts_are_the_acts_and_finalists_in_order_without_breaks() {
        let category_id = CategoryId::new();
        let entries = vec![
            block(
                1,
                None,
                vec![act(category_id), pause(5), finalist(FinalId::new())],
            ),
            block(2, None, vec![act(category_id)]),
        ];
        let expected: Vec<Start> = [(0, 0), (0, 2), (1, 0)]
            .iter()
            .filter_map(|&(entry, slot): &(usize, usize)| entries[entry].slots[slot].start())
            .collect();
        assert_eq!(expected.len(), 3);
        assert_eq!(planned_starts(&entries).collect::<Vec<_>>(), expected);
    }

    fn block(id: i64, earliest: Option<OffsetDateTime>, slots: Vec<Slot>) -> Entry {
        Entry {
            id,
            kind: EntryKind::Acts,
            earliest_start_time: earliest,
            duration_seconds: None,
            label: Some("Block".into()),
            category_id: None,
            category: None,
            final_id: None,
            final_name: None,
            einfahrzeit_override: None,
            info_board: None,
            internal: false,
            started_at: None,
            ended_at: None,
            slots,
            manually_ordered: true,
            preliminary_skipped: false,
            merged_into: None,
            einfahrzeit_seconds: WARMUP * 60,
            warmup_seconds: WARMUP * 60,
        }
    }

    fn started(mut entry: Entry, minutes: i64) -> Entry {
        entry.started_at = Some(at(minutes));
        entry
    }

    fn plan(
        categories: &[(CategoryId, CategoryInfo)],
        finals: &[(FinalId, CategoryInfo)],
        entries: Vec<Entry>,
    ) -> timeplan::Timeplan {
        timeplan::Timeplan {
            entries,
            categories: categories.iter().cloned().collect(),
            finals: finals.iter().cloned().collect(),
            acts: HashMap::new(),
            block_of_act: HashMap::new(),
            direct_acts: HashMap::new(),
            start_numbers: HashMap::new(),
        }
    }

    /// The (planned, predicted) start of every slot of a block, in minutes.
    fn starts(item: &TimeplanItem) -> Vec<(i64, i64)> {
        let TimeplanEntry::Acts { slots, .. } = &item.timeplan_entry else {
            panic!("not a block")
        };
        let minutes = |time: OffsetDateTime| (time - START).whole_minutes();
        slots
            .iter()
            .map(|slot| match slot {
                TimeplanSlot::Act(a) => (minutes(a.planned_start), minutes(a.predicted_start)),
                TimeplanSlot::Break(b) => (minutes(b.planned_start), minutes(b.predicted_start)),
                TimeplanSlot::Finalist(f) => (minutes(f.planned_start), minutes(f.predicted_start)),
            })
            .collect()
    }

    fn same(minutes: &[i64]) -> Vec<(i64, i64)> {
        minutes.iter().map(|m| (*m, *m)).collect()
    }

    /// Long before the block: nothing started, nothing late.
    fn early() -> OffsetDateTime {
        at(-60)
    }

    // Heat one: 3 min on the floor, 6 min judging. Heat two: 5 and 2.
    fn two_heats() -> (CategoryId, CategoryId, Vec<(CategoryId, CategoryInfo)>) {
        let (a, b) = (CategoryId::new(), CategoryId::new());
        let categories = vec![
            (a, info(3, 6, Some(HeatId::new()))),
            (b, info(5, 2, Some(HeatId::new()))),
        ];
        (a, b, categories)
    }

    #[test]
    fn one_heat_runs_act_after_act_with_judging_between() {
        let a = CategoryId::new();
        let loaded = plan(
            &[(a, info(3, 6, Some(HeatId::new())))],
            &[],
            vec![block(1, Some(START), vec![act(a), act(a), act(a)])],
        );
        let result = predict_from(loaded, early()).unwrap();
        // Warm-up 10, then 9 minutes per act; the last judging ends the block.
        assert_eq!(starts(&result.items[0]), same(&[10, 19, 28]));
        assert_eq!(result.items[0].planned_duration, (10 + 27) * 60);
    }

    #[test]
    fn two_categories_of_one_heat_share_their_jury() {
        let heat = HeatId::new();
        let (a, b) = (CategoryId::new(), CategoryId::new());
        let loaded = plan(
            &[(a, info(3, 6, Some(heat))), (b, info(3, 6, Some(heat)))],
            &[],
            vec![block(1, Some(START), vec![act(a), act(b), act(a)])],
        );
        let result = predict_from(loaded, early()).unwrap();
        assert_eq!(starts(&result.items[0]), same(&[10, 19, 28]));
    }

    #[test]
    fn a_break_waits_for_every_jury_and_the_next_act_follows_it() {
        let a = CategoryId::new();
        let loaded = plan(
            &[(a, info(3, 4, Some(HeatId::new())))],
            &[],
            vec![block(1, Some(START), vec![act(a), pause(5), act(a)])],
        );
        let result = predict_from(loaded, early()).unwrap();
        assert_eq!(starts(&result.items[0]), same(&[10, 17, 22]));
        assert_eq!(result.items[0].planned_duration, (10 + 7 + 5 + 7) * 60);
    }

    #[test]
    fn a_break_in_an_interleaved_block_waits_for_all_juries() {
        let (a, b, categories) = two_heats();
        let loaded = plan(
            &[categories[0].clone(), categories[1].clone()],
            &[],
            vec![block(
                1,
                Some(START),
                vec![act(a), act(b), pause(5), act(a), act(b)],
            )],
        );
        let result = predict_from(loaded, early()).unwrap();
        // Heat one is judged until 19, heat two until 20: the break starts at
        // 20, then the riders follow one after the other.
        assert_eq!(starts(&result.items[0]), same(&[10, 13, 20, 25, 28]));
    }

    #[test]
    fn interleaved_heats_judge_while_the_other_heat_rides() {
        let (a, b, categories) = two_heats();
        let loaded = plan(
            &categories,
            &[],
            vec![block(1, Some(START), vec![act(a), act(b), act(a), act(b)])],
        );
        let result = predict_from(loaded, early()).unwrap();
        // A1 10-13 (judged until 19), B1 13-18 (until 20), A2 waits for its
        // jury until 19, B2 for the floor (22) and its jury (20).
        assert_eq!(starts(&result.items[0]), same(&[10, 13, 19, 22]));
        // The block ends with the last judging: B2 22-27, judged until 29.
        assert_eq!(result.items[0].planned_duration, (10 + 19) * 60);
    }

    #[test]
    fn the_next_block_waits_for_the_last_judging() {
        let (a, b, categories) = two_heats();
        let loaded = plan(
            &categories,
            &[],
            vec![
                block(1, Some(START), vec![act(a), act(b)]),
                block(2, None, vec![act(b)]),
            ],
        );
        let result = predict_from(loaded, early()).unwrap();
        // The floor is free at 18, heat one is judged until 19, heat two until
        // 20: the second block starts at 20 and warms up for 10 minutes.
        assert_eq!(starts(&result.items[1]), same(&[30]));
        assert_eq!((result.items[1].planned_start - START).whole_minutes(), 20);
    }

    #[test]
    fn the_finalists_of_a_final_share_its_jury() {
        let a = CategoryId::new();
        let final_id = FinalId::new();
        let loaded = plan(
            &[(a, info(1, 6, Some(HeatId::new())))],
            &[(final_id, info(5, 2, None))],
            vec![block(
                1,
                Some(START),
                vec![finalist(final_id), act(a), finalist(final_id)],
            )],
        );
        let result = predict_from(loaded, early()).unwrap();
        // F1 10-15 (judged until 17), A1 15-16, F2 waits for the final's jury.
        assert_eq!(starts(&result.items[0]), same(&[10, 15, 17]));
    }

    #[test]
    fn the_direct_acts_of_a_final_share_its_jury() {
        let (a, b) = (CategoryId::new(), CategoryId::new());
        let final_id = FinalId::new();
        let (anna, berta) = (act(a), act(b));
        let mut loaded = plan(
            &[
                (a, info(3, 2, Some(HeatId::new()))),
                (b, info(3, 2, Some(HeatId::new()))),
            ],
            &[(final_id, info(5, 2, None))],
            vec![block(
                1,
                Some(START),
                vec![anna.clone(), berta.clone(), finalist(final_id)],
            )],
        );
        loaded.direct_acts = [&anna, &berta]
            .map(|slot| (slot.act().unwrap().id, final_id))
            .into();
        let result = predict_from(loaded, early()).unwrap();
        // Two skipped heats, one final: one jury. 10-13 (15), 15-18 (20), 20.
        assert_eq!(starts(&result.items[0]), same(&[10, 15, 20]));
    }

    #[test]
    fn started_acts_keep_their_time_and_their_jury_judges_on() {
        let (a, b, categories) = two_heats();
        // A1 rode 10-13 and is judged until 19; B1 rides since 13 (heat two
        // is free at 20); now it's 14.
        let loaded = plan(
            &categories,
            &[],
            vec![started(
                block(
                    1,
                    Some(START),
                    vec![
                        ridden(act(a), 10, Some(13)),
                        ridden(act(b), 13, None),
                        act(a),
                        act(b),
                    ],
                ),
                0,
            )],
        );
        let result = predict_from(loaded, at(14)).unwrap();
        // A2: planned 19 (its jury), floor 18. B2: planned 22 (floor), 20.
        assert_eq!(
            starts(&result.items[0]),
            [(10, 10), (13, 13), (19, 19), (22, 22)]
        );
        let TimeplanEntry::Acts { slots, .. } = &result.items[0].timeplan_entry else {
            panic!("not a block")
        };
        let TimeplanSlot::Act(first) = &slots[0] else {
            panic!("not an act")
        };
        assert_eq!(first.predicted_end, at(13));
    }

    #[test]
    fn late_riders_delay_the_acts_after_them_and_the_offset() {
        let (a, b, categories) = two_heats();
        // A1 started 2 minutes late, at 12. Now it's 14.
        let loaded = plan(
            &categories,
            &[],
            vec![started(
                block(
                    1,
                    Some(START),
                    vec![ridden(act(a), 12, None), act(b), act(a), act(b)],
                ),
                2,
            )],
        );
        let result = predict_from(loaded, at(14)).unwrap();
        // Planned 10, 13, 19, 22. Predicted: A1 12; B1 after the floor at 15
        // (the floor is free at 15); A2 after its jury at 21; B2 after the
        // floor at 24, its own jury is free at 22.
        assert_eq!(
            starts(&result.items[0]),
            [(10, 12), (13, 15), (19, 21), (22, 24)]
        );
        // The offset is B1's delay: 15 instead of 13.
        assert_eq!(result.offset, 2 * 60);
    }

    #[test]
    fn once_everything_started_the_offset_is_the_last_start_s() {
        let (a, b, categories) = two_heats();
        let loaded = plan(
            &categories,
            &[],
            vec![started(
                block(
                    1,
                    Some(START),
                    vec![ridden(act(a), 10, Some(13)), ridden(act(b), 14, None)],
                ),
                0,
            )],
        );
        let result = predict_from(loaded, at(15)).unwrap();
        assert_eq!(result.offset, 60);
    }
}
