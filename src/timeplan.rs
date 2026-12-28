//! Rules of the live timeplan, shared by the prediction, the forward and
//! backward commands and re-planning (`set_block_order`).
//!
//! The timeplan is a list of entries, ordered by `position`: start blocks
//! (`kind = 'acts'`) and custom entries (breaks, award ceremonies, …). What
//! runs in a start block is decided in one place, [`load`]:
//!
//! 1. The block's stored slots (`timeplan_slots`): acts of any category and
//!    breaks, in their order. Acts without a category at the moment
//!    (withdrawn, incomplete groups) are left out, but keep their place.
//! 2. Then the acts of its home category that sit in no block's slots, in
//!    category order (`acts."order"`). Only one block of a category is its
//!    home block (see [`home_blocks`]). So a block without stored slots runs
//!    its category as before, and acts registered later are never lost.
//! 3. A rerun (a second run of a start, ADR 0037) is a stored slot with its
//!    own progress. Reruns stored last stay behind everything of 1. and 2.
//! 4. Slots that have started come first (keeping their order), so "Weiter"
//!    and "Zurück" always see the done part of a block as a prefix.
//!
//! A block's home is a category or a final (`timeplan.final_id`). A final's
//! starts are its reserved slots ("1. Finalist (JE EM)", see
//! `crate::finals`). They run and are judged like acts, with the final's
//! durations. Once the final's placement is published, each slot carries its
//! placed act, whose song plays in it; the act's own progress (in its heat)
//! stays untouched.
//!
//! A heat whose Vorlauf is skipped (`heats.skip`, #344) starts directly in
//! its final, if that is planned: its acts run there as acts (*direct
//! acts*, with their own progress and their category's durations), its
//! finalist slots go unused, and its categories' blocks run none of its
//! acts ("Vorlauf entfällt"), so they take no time unless other acts or
//! breaks sit in them.
//!
//! Like acts, a final's starts can be stored in any block, by act or by heat
//! and number; those not stored follow in the final's own block: first the
//! finalist slots, then the direct acts in category order. A stored act
//! counts only for the start it was placed for (`timeplan_slots.in_final`),
//! so running the Vorlauf again puts everything back where it was. A final
//! without an own block isn't planned: none of its starts run.
//!
//! An empty home block whose starts all run in one other block is *merged*
//! into it ([`Entry::merged_into`]): that block carries the names of both
//! ([`Timeplan::parts_of`]) and only it shows. An own earliest start keeps an
//! empty block visible, as it still shifts what follows.
//!
//! A start block is *empty* when it has no acts (or finalist slots) at the
//! moment of reading. Empty blocks are skipped: they take no time, and
//! "Weiter" never stops on them. A skipped block is marked as started and
//! ended at the same time, so "ended and empty" means "skipped".

use crate::act_format::ActFormat;
use crate::competition::{Competition, Features};
use crate::ids::{ActId, CategoryId, FinalId, FinalSlotId, HeatId, InfoBoardStateId};
use crate::info_board::{BoardBlock, BoardMode, BoardState};
use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use sqlx::SqliteConnection;
use time::OffsetDateTime;

/// The kind of a timeplan entry, stored as text in `timeplan.kind`.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type, utoipa::ToSchema,
)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "TEXT", rename_all = "snake_case")]
pub enum EntryKind {
    /// A start block: acts and breaks.
    Acts,
    /// A break, an award ceremony, …: a label and a duration.
    Custom,
}

impl EntryKind {
    /// Only custom entries can be internal timeplan entries: a start block's
    /// acts are on the public startlist.
    pub fn can_be_internal(self) -> bool {
        self == Self::Custom
    }

    /// The kind of an entry sent without one: entries with a category (or a
    /// final) are start blocks, as before there were kinds.
    pub fn derive(kind: Option<Self>, has_category_or_final: bool) -> Self {
        kind.unwrap_or(if has_category_or_final {
            Self::Acts
        } else {
            Self::Custom
        })
    }
}

/// The fields of a timeplan entry as stored, checked for its kind.
#[derive(Debug, PartialEq, Eq)]
pub struct EntryFields {
    pub kind: EntryKind,
    /// The home category, by id.
    pub category_id: Option<CategoryId>,
    /// The final the block runs, by id.
    pub final_id: Option<FinalId>,
    pub label: Option<String>,
    pub duration_seconds: Option<i64>,
    pub einfahrzeit_seconds: Option<i64>,
    /// Custom entries: only the organizer team sees it (Interner
    /// Zeitplaneintrag).
    pub internal: bool,
}

impl EntryFields {
    /// Checks the fields sent for an entry. Start blocks need a category, a
    /// final or a label (e.g. "Nachstarter"); custom entries a label and a
    /// duration. Fields that don't belong to the kind are dropped.
    pub fn new(
        kind: Option<EntryKind>,
        category_id: Option<CategoryId>,
        final_id: Option<FinalId>,
        label: Option<String>,
        duration_seconds: Option<i64>,
        einfahrzeit_seconds: Option<i64>,
    ) -> Result<Self, &'static str> {
        let label = label
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty());
        let kind = EntryKind::derive(kind, category_id.is_some() || final_id.is_some());
        match kind {
            EntryKind::Acts => {
                if category_id.is_some() && final_id.is_some() {
                    return Err("Ein Startblock hat eine Kategorie oder ein Finale, nicht beides.");
                }
                if category_id.is_none() && final_id.is_none() && label.is_none() {
                    return Err(
                        "Ein Startblock braucht eine Kategorie, ein Finale oder eine Bezeichnung.",
                    );
                }
                if einfahrzeit_seconds.is_some_and(|s| s < 0) {
                    return Err("Die Einfahrzeit kann nicht negativ sein.");
                }
                Ok(Self {
                    kind,
                    category_id,
                    final_id,
                    label,
                    duration_seconds: None,
                    einfahrzeit_seconds,
                    internal: false,
                })
            }
            EntryKind::Custom => {
                if category_id.is_some() || final_id.is_some() {
                    return Err("Eigene Einträge haben keine Kategorie und kein Finale.");
                }
                if label.is_none() || !duration_seconds.is_some_and(|d| d > 0) {
                    return Err("Eigene Einträge brauchen eine Bezeichnung und eine Dauer.");
                }
                Ok(Self {
                    kind,
                    category_id,
                    final_id,
                    label,
                    duration_seconds,
                    einfahrzeit_seconds: None,
                    internal: false,
                })
            }
        }
    }

    /// Custom entries: internal or public (see [`EntryKind::can_be_internal`]).
    pub fn with_internal(self, internal: bool) -> Result<Self, &'static str> {
        if internal && !self.kind.can_be_internal() {
            return Err("Nur eigene Einträge können intern sein, keine Startblöcke.");
        }
        Ok(Self { internal, ..self })
    }
}

/// A timeplan entry, as far as the warm-up rules care.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Block {
    Acts {
        einfahrzeit_seconds: i64,
        empty: bool,
    },
    Custom,
}

/// The warm-up each entry really gets.
///
/// - An empty block gets none.
/// - A block with Einfahrzeit 0 shares the warm-up of the category before
///   it. If that category is empty, its warm-up moves on to the next
///   non-empty category sharing it, so its riders still warm up.
/// - Nobody warms up across a custom entry (a break or an award ceremony).
pub fn effective_warmups(blocks: &[Block]) -> Vec<i64> {
    // The warm-up of an empty block, waiting for the next block sharing it.
    let mut pending = 0;
    blocks
        .iter()
        .map(|block| match *block {
            Block::Custom => {
                pending = 0;
                0
            }
            Block::Acts {
                einfahrzeit_seconds,
                empty: true,
            } => {
                if einfahrzeit_seconds > 0 {
                    pending = einfahrzeit_seconds;
                }
                0
            }
            Block::Acts {
                einfahrzeit_seconds,
                empty: false,
            } => {
                let warmup = if einfahrzeit_seconds > 0 {
                    einfahrzeit_seconds
                } else {
                    pending
                };
                pending = 0;
                warmup
            }
        })
        .collect()
}

/// A category (or a final) as the timeplan needs it.
#[derive(Debug, Clone)]
pub struct CategoryInfo {
    pub description: String,
    pub heat_id: Option<HeatId>,
    /// The age limits of a category (none for a final).
    pub min_age: Option<f64>,
    pub under_age: Option<f64>,
    pub einfahrzeit_seconds: i64,
    pub act_duration_seconds: i64,
    pub judge_duration_seconds: i64,
}

/// Whether an act's video can play in the hall.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum HallVideo {
    /// The server has a downloaded copy.
    Ready,
    Missing,
    /// The competition plays no videos in the hall.
    Off,
}

/// An act in a start block.
#[derive(Debug, Clone)]
pub struct ActSlot {
    pub id: ActId,
    pub name: String,
    /// The act's own category, which may differ from the block's.
    pub category_id: CategoryId,
    /// Its name, for messages.
    pub category: String,
    pub started_at: Option<OffsetDateTime>,
    pub ended_at: Option<OffsetDateTime>,
    pub music_started_at: Option<OffsetDateTime>,
    pub act_format: ActFormat,
    pub hall_video: HallVideo,
    /// Changes with the act's video on the server; `None` without one.
    pub video_version: Option<String>,
    /// Whether it sits in its block's stored slots, rather than coming from
    /// the block's home category.
    pub stored: bool,
}

/// A break in a start block, e.g. an extra warm-up.
#[derive(Debug, Clone)]
pub struct BreakSlot {
    pub id: i64,
    /// What the info board shows while it runs.
    pub info_board: BoardState,
    pub label: String,
    pub duration_seconds: i64,
    pub started_at: Option<OffsetDateTime>,
    pub ended_at: Option<OffsetDateTime>,
}

/// A reserved slot of a final, e.g. "3. Finalist (E EM 1)".
#[derive(Debug, Clone)]
pub struct FinalistSlot {
    pub id: FinalSlotId,
    pub final_id: FinalId,
    pub final_name: String,
    pub heat_id: HeatId,
    /// The heat's short code.
    pub group_label: String,
    /// Counts within the group.
    pub number: i64,
    /// The act placed in the slot, once the placement is published. Its
    /// times are its heat's; the slot's are in the fields here.
    pub act: Option<ActSlot>,
    pub started_at: Option<OffsetDateTime>,
    pub ended_at: Option<OffsetDateTime>,
    /// When the placed act's music first started while the slot ran.
    pub music_started_at: Option<OffsetDateTime>,
}

impl FinalistSlot {
    /// "3. Finalist (E EM 1)".
    pub fn label(&self) -> String {
        crate::finals::finalist_label(self.number, &self.group_label)
    }
}

#[derive(Debug, Clone)]
pub enum Slot {
    Act(ActSlot),
    Break(BreakSlot),
    Finalist(FinalistSlot),
    /// A rerun (Wiederholung): a start runs again. `run` is the act or
    /// finalist slot of that start, with the rerun's progress instead of the
    /// first run's; `id` is the rerun's own `timeplan_slots` row.
    Rerun {
        id: i64,
        run: Box<Slot>,
    },
}

impl Slot {
    /// What runs in the slot, and the rerun's id if it is one.
    pub fn run(&self) -> (&Slot, Option<i64>) {
        match self {
            Slot::Rerun { id, run } => (run, Some(*id)),
            slot => (slot, None),
        }
    }

    /// The act of an act slot, in its first run.
    pub fn act(&self) -> Option<&ActSlot> {
        match self {
            Slot::Act(act) => Some(act),
            Slot::Break(_) | Slot::Finalist(_) | Slot::Rerun { .. } => None,
        }
    }

    /// Whether something is performed and judged in it: an act or a
    /// finalist (also in a rerun), not a break.
    pub fn is_start(&self) -> bool {
        !matches!(self, Slot::Break(_))
    }

    pub fn started_at(&self) -> Option<OffsetDateTime> {
        match self {
            Slot::Act(act) => act.started_at,
            Slot::Break(pause) => pause.started_at,
            Slot::Finalist(finalist) => finalist.started_at,
            Slot::Rerun { run, .. } => run.started_at(),
        }
    }

    pub fn ended_at(&self) -> Option<OffsetDateTime> {
        match self {
            Slot::Act(act) => act.ended_at,
            Slot::Break(pause) => pause.ended_at,
            Slot::Finalist(finalist) => finalist.ended_at,
            Slot::Rerun { run, .. } => run.ended_at(),
        }
    }

    pub fn is_started(&self) -> bool {
        self.started_at().is_some()
    }

    pub fn is_running(&self) -> bool {
        self.started_at().is_some() && self.ended_at().is_none()
    }

    pub fn is_ended(&self) -> bool {
        self.ended_at().is_some()
    }
}

/// What has a start number (ADR 0040): an act in its own run (its Vorlauf,
/// or the final it starts in directly), or a reserved place of a final, by
/// heat and number, as its `final_slots` row is replaced on every edit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Start {
    Act(ActId),
    Finalist(HeatId, i64),
}

impl Slot {
    /// `None` for breaks, and for reruns: they have no number of their own.
    pub fn start(&self) -> Option<Start> {
        match self {
            Slot::Act(act) => Some(Start::Act(act.id)),
            Slot::Finalist(finalist) => Some(Start::Finalist(finalist.heat_id, finalist.number)),
            Slot::Break(_) | Slot::Rerun { .. } => None,
        }
    }
}

/// The planned starts in order; unsealed start numbers count them from 1.
pub fn planned_starts(entries: &[Entry]) -> impl Iterator<Item = Start> {
    entries
        .iter()
        .flat_map(|entry| &entry.slots)
        .filter_map(Slot::start)
}

/// A timeplan entry with its content and live state.
#[derive(Debug)]
pub struct Entry {
    pub id: i64,
    pub kind: EntryKind,
    pub earliest_start_time: Option<OffsetDateTime>,
    /// Custom entries only.
    pub duration_seconds: Option<i64>,
    /// Custom entries: their name. Start blocks: an own name instead of the
    /// home category's, e.g. "Nachstarter".
    pub label: Option<String>,
    /// Start blocks: the home category, if any, by id and name.
    pub category_id: Option<CategoryId>,
    pub category: Option<String>,
    /// Start blocks: the final running here instead of a category, by id
    /// and name.
    pub final_id: Option<FinalId>,
    pub final_name: Option<String>,
    /// Start blocks: overrides the home category's Einfahrzeit.
    pub einfahrzeit_override: Option<i64>,
    /// Custom entries only: what the info board shows.
    pub info_board: Option<BoardState>,
    /// Custom entries: only the organizer team sees it.
    pub internal: bool,
    pub started_at: Option<OffsetDateTime>,
    pub ended_at: Option<OffsetDateTime>,
    /// Start blocks: what runs in them, in order (see the module docs).
    pub slots: Vec<Slot>,
    /// Start blocks: whether the order was edited by hand (stored slots).
    pub manually_ordered: bool,
    /// Category blocks of a heat whose Vorlauf is skipped (see the module
    /// docs): they run none of its acts.
    pub preliminary_skipped: bool,
    /// Start blocks: the block that runs all of this one's starts and shows
    /// in its place (see the module docs).
    pub merged_into: Option<i64>,
    /// The configured warm-up: the override or the home category's (or
    /// final's).
    pub einfahrzeit_seconds: i64,
    /// The warm-up this entry really gets (see [`effective_warmups`]).
    pub warmup_seconds: i64,
}

impl Entry {
    /// A start block without acts (or finalists); "Weiter" skips it.
    pub fn is_empty(&self) -> bool {
        self.kind == EntryKind::Acts && !self.slots.iter().any(Slot::is_start)
    }

    /// An empty start block that "Weiter" skipped.
    pub fn is_skipped(&self) -> bool {
        self.is_empty() && self.started_at.is_some() && self.ended_at.is_some()
    }

    pub fn is_running(&self) -> bool {
        self.started_at.is_some() && self.ended_at.is_none()
    }
}

/// The timeplan with every block's content.
#[derive(Debug)]
pub struct Timeplan {
    pub entries: Vec<Entry>,
    pub categories: HashMap<CategoryId, CategoryInfo>,
    /// The finals by id, with their durations.
    pub finals: HashMap<FinalId, CategoryInfo>,
    /// The acts that have a category, by id.
    pub acts: HashMap<ActId, ActSlot>,
    /// Which block each act sits in.
    pub block_of_act: HashMap<ActId, i64>,
    /// The acts of skipped heats, with the final they start in directly.
    pub direct_acts: HashMap<ActId, FinalId>,
    /// Event-wide: the stored ones once sealed, else 1.. over
    /// [`planned_starts`], so unplanned starts have none.
    pub start_numbers: HashMap<Start, i64>,
}

/// The home block of each category, from `(id, category, started)` of the
/// start blocks in order: the first block of the category that has started,
/// otherwise the first one. So moving or inserting entries never takes
/// started acts away from their block.
pub fn home_blocks(
    blocks: impl IntoIterator<Item = (i64, CategoryId, bool)>,
) -> HashMap<CategoryId, i64> {
    let mut homes: HashMap<CategoryId, (i64, bool)> = HashMap::new();
    for (id, category, started) in blocks {
        match homes.get(&category) {
            None => {
                homes.insert(category, (id, started));
            }
            Some(&(_, false)) if started => {
                homes.insert(category, (id, true));
            }
            Some(_) => {}
        }
    }
    homes
        .into_iter()
        .map(|(category, (id, _))| (category, id))
        .collect()
}

impl Timeplan {
    /// The block an act without a stored slot runs in (see [`home_blocks`]),
    /// leaving out the block `without` (about to be deleted or changed).
    pub fn home_block(&self, category_id: CategoryId, without: Option<i64>) -> Option<&Entry> {
        let homes = home_blocks(self.entries.iter().filter_map(|e| {
            (e.kind == EntryKind::Acts && Some(e.id) != without).then_some((
                e.id,
                e.category_id?,
                e.started_at.is_some(),
            ))
        }));
        let id = homes.get(&category_id)?;
        self.entries.iter().find(|e| e.id == *id)
    }

    /// The block that runs the starts of a final that aren't stored in
    /// another one, leaving out `without` as in [`Self::home_block`].
    fn final_block(&self, final_id: FinalId, without: Option<i64>) -> Option<&Entry> {
        self.entries
            .iter()
            .find(|e| e.final_id == Some(final_id) && Some(e.id) != without)
    }

    /// The home block of a start; `None` for breaks and reruns.
    fn home_of(&self, slot: &Slot) -> Option<&Entry> {
        match slot {
            Slot::Act(act) => match self.direct_acts.get(&act.id) {
                Some(final_id) => self.final_block(*final_id, None),
                None => self.home_block(act.category_id, None),
            },
            Slot::Finalist(finalist) => self.final_block(finalist.final_id, None),
            Slot::Break(_) | Slot::Rerun { .. } => None,
        }
    }

    /// Which empty blocks are merged into which (see the module docs).
    fn merged_blocks(&self) -> HashMap<i64, i64> {
        let mut runs_in: HashMap<i64, HashSet<i64>> = HashMap::new();
        for entry in &self.entries {
            for home in entry.slots.iter().filter_map(|slot| self.home_of(slot)) {
                if home.is_empty() && home.earliest_start_time.is_none() {
                    runs_in.entry(home.id).or_default().insert(entry.id);
                }
            }
        }
        runs_in
            .into_iter()
            .filter_map(|(home, blocks)| match Vec::from_iter(blocks)[..] {
                [block] => Some((home, block)),
                _ => None,
            })
            .collect()
    }

    /// The blocks a start block stands for: itself and those merged into it,
    /// in the order of their first starts.
    pub fn parts_of(&self, block: &Entry) -> Vec<&Entry> {
        let mut parts: Vec<&Entry> = self
            .entries
            .iter()
            .filter(|e| e.id == block.id || e.merged_into == Some(block.id))
            .collect();
        parts.sort_by_key(|part| {
            block
                .slots
                .iter()
                .position(|slot| self.home_of(slot).is_some_and(|home| home.id == part.id))
        });
        parts
    }

    /// Checks that `block` can stop being its final's own block: without one
    /// the final isn't planned, so its starts in other blocks would vanish.
    pub fn check_final_can_leave(&self, block: &Entry) -> Result<(), String> {
        let Some(final_id) = block.final_id else {
            return Ok(());
        };
        let elsewhere = self
            .entries
            .iter()
            .filter(|e| e.id != block.id)
            .flat_map(|e| &e.slots)
            .any(|slot| match slot.run().0 {
                Slot::Act(act) => self.direct_acts.get(&act.id) == Some(&final_id),
                Slot::Finalist(finalist) => finalist.final_id == final_id,
                Slot::Break(_) | Slot::Rerun { .. } => false,
            });
        if !elsewhere {
            return Ok(());
        }
        Err(format!(
            "Starts des Finales „{}“ laufen in anderen Blöcken und würden ohne diesen Block aus dem Zeitplan fallen. Er kann leer stehen bleiben, dann wird er übersprungen.",
            block.final_name.as_deref().unwrap_or_default()
        ))
    }

    /// Checks that starts leaving their slots can go back to their home
    /// block: one that has ended would never run them. `without` as in
    /// [`Self::home_block`]. A planned rerun has no home to go to.
    pub fn check_way_home<'a>(
        &self,
        slots: impl IntoIterator<Item = &'a Slot>,
        without: Option<i64>,
    ) -> Result<(), String> {
        let slots: Vec<&Slot> = slots.into_iter().collect();
        if slots
            .iter()
            .any(|slot| slot.run().1.is_some() && !slot.is_started())
        {
            return Err(
                "Hier ist eine Wiederholung eingeplant. Bitte erst entfernen oder in einen anderen Block verschieben."
                    .to_string(),
            );
        }
        let stranded: Vec<String> = slots
            .into_iter()
            .filter(|slot| !slot.is_started())
            .filter_map(|slot| {
                let (home, name) = match slot {
                    Slot::Act(act) => {
                        let home = match self.direct_acts.get(&act.id) {
                            Some(final_id) => self.final_block(*final_id, without),
                            None => self.home_block(act.category_id, without),
                        };
                        let name = match act.name.trim() {
                            "" => "ohne Titel",
                            name => name,
                        };
                        (home, format!("„{name}“ ({})", act.category))
                    }
                    Slot::Finalist(finalist) => (
                        self.final_block(finalist.final_id, without),
                        format!("„{}“", finalist.label()),
                    ),
                    Slot::Break(_) | Slot::Rerun { .. } => return None,
                };
                home?.ended_at.map(|_| name)
            })
            .collect();
        if stranded.is_empty() {
            return Ok(());
        }
        Err(format!(
            "Der Startblock ihrer Kategorie oder ihres Finales ist schon beendet, dort würden sie nie aufgerufen: {}. Bitte erst in einen anderen Block verschieben.",
            stranded.join(", ")
        ))
    }
}

/// Who a loaded timeplan is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Audience {
    /// Everything, internal timeplan entries included.
    OrganizerTeam,
    /// Internal timeplan entries become a "Pause" of the same length, so
    /// every other entry keeps its time.
    Public,
}

/// The label an internal timeplan entry has for the public.
pub const INTERNAL_PUBLIC_LABEL: &str = "Pause";

/// Loads the whole timeplan for the organizer team (see [`load_for`]).
pub async fn load(db: &mut SqliteConnection) -> sqlx::Result<Timeplan> {
    load_for(db, Audience::OrganizerTeam).await
}

/// Loads the timeplan in order, with every block's slots, emptiness and
/// effective warm-ups, as `audience` may see it.
pub async fn load_for(db: &mut SqliteConnection, audience: Audience) -> sqlx::Result<Timeplan> {
    let public = audience == Audience::Public;
    let hall_video = Features::current(&mut *db).await?.hall_video;
    let mut states: HashMap<InfoBoardStateId, BoardState> = HashMap::new();
    for row in sqlx::query!(
        r#"
        SELECT
            s.id as "id!: InfoBoardStateId",
            s.mode as "mode!: BoardMode",
            s.rotation_seconds,
            s.show_name as "show_name!: bool",
            s.show_sidebar as "show_sidebar!: bool",
            b.block as "block?: BoardBlock"
        FROM info_board_states s
        LEFT JOIN info_board_state_blocks b ON b.state_id = s.id
        ORDER BY s.id, b.position
        "#
    )
    .fetch_all(&mut *db)
    .await?
    {
        let state = states.entry(row.id).or_insert_with(|| BoardState {
            id: row.id,
            mode: row.mode,
            rotation_seconds: row.rotation_seconds,
            blocks: Vec::new(),
            show_name: row.show_name,
            show_sidebar: row.show_sidebar,
        });
        state.blocks.extend(row.block);
    }
    let mut category_order: HashMap<CategoryId, i64> = HashMap::new();
    let categories: HashMap<CategoryId, CategoryInfo> = sqlx::query!(
        r#"
        SELECT
            id as "id!: CategoryId",
            name as "name!",
            description,
            min_age,
            under_age,
            "order",
            heat_id as "heat_id: HeatId",
            einfahrzeit_seconds,
            act_duration_seconds,
            judge_duration_seconds
        FROM categories
        "#
    )
    .fetch_all(&mut *db)
    .await?
    .into_iter()
    .map(|row| {
        category_order.insert(row.id, row.order.unwrap_or(i64::MAX));
        (
            row.id,
            CategoryInfo {
                description: row.description.unwrap_or_else(|| row.name.clone()),
                heat_id: row.heat_id,
                min_age: row.min_age,
                under_age: row.under_age,
                einfahrzeit_seconds: row.einfahrzeit_seconds,
                act_duration_seconds: row.act_duration_seconds,
                judge_duration_seconds: row.judge_duration_seconds,
            },
        )
    })
    .collect();

    let finals: HashMap<FinalId, CategoryInfo> = sqlx::query!(
        r#"
        SELECT
            id as "id!: FinalId",
            name as "name!",
            einfahrzeit_seconds,
            act_duration_seconds,
            judge_duration_seconds
        FROM finals
        "#
    )
    .fetch_all(&mut *db)
    .await?
    .into_iter()
    .map(|row| {
        (
            row.id,
            CategoryInfo {
                // A final shows its readable name.
                description: row.name,
                heat_id: None,
                min_age: None,
                under_age: None,
                einfahrzeit_seconds: row.einfahrzeit_seconds,
                act_duration_seconds: row.act_duration_seconds,
                judge_duration_seconds: row.judge_duration_seconds,
            },
        )
    })
    .collect();
    let acts_in_order: Vec<ActSlot> = sqlx::query!(
        r#"
        SELECT
            id as "id!: ActId",
            name,
            category_id as "category_id!: CategoryId",
            category as "category!",
            started_at as "started_at: OffsetDateTime",
            ended_at as "ended_at: OffsetDateTime",
            music_started_at as "music_started_at: OffsetDateTime",
            act_format as "act_format!: ActFormat",
            (SELECT file FROM view_act_video WHERE act_id = view_act.id)
                as "video_version: String"
        FROM view_act
        WHERE category_id IS NOT NULL AND withdrawn_at IS NULL
        ORDER BY "order"
        "#
    )
    .fetch_all(&mut *db)
    .await?
    .into_iter()
    .map(|row| ActSlot {
        id: row.id,
        name: row.name,
        category_id: row.category_id,
        category: row.category,
        started_at: row.started_at,
        ended_at: row.ended_at,
        music_started_at: row.music_started_at,
        act_format: row.act_format,
        hall_video: match (hall_video, row.video_version.is_some()) {
            (false, _) => HallVideo::Off,
            (true, true) => HallVideo::Ready,
            (true, false) => HallVideo::Missing,
        },
        video_version: row.video_version,
        stored: false,
    })
    .collect();
    let acts: HashMap<ActId, ActSlot> = acts_in_order
        .iter()
        .map(|act| (act.id, act.clone()))
        .collect();

    let rows = sqlx::query!(
        r#"
        SELECT
            id as "id!",
            kind as "kind: EntryKind",
            earliest_start_time as "earliest_start_time: OffsetDateTime",
            duration_seconds,
            CASE WHEN internal AND ?1 THEN ?2 ELSE label END as "label: String",
            category_id as "category_id: CategoryId",
            (SELECT name FROM categories WHERE categories.id = timeplan.category_id) as category,
            final_id as "final_id: FinalId",
            (SELECT name FROM finals WHERE finals.id = timeplan.final_id) as final_name,
            einfahrzeit_seconds,
            info_board_state_id as "info_board_state_id: InfoBoardStateId",
            internal AND NOT ?1 as "internal!: bool",
            started_at as "started_at: OffsetDateTime",
            ended_at as "ended_at: OffsetDateTime"
        FROM timeplan
        ORDER BY position, id
        "#,
        public,
        INTERNAL_PUBLIC_LABEL,
    )
    .fetch_all(&mut *db)
    .await?;

    // Skipped heats whose final is planned: their acts start directly in
    // it, by category. A heat fills at most one final; should old data have
    // more, the first in final order counts.
    let planned_finals: HashSet<FinalId> = rows
        .iter()
        .filter(|row| row.kind == EntryKind::Acts)
        .filter_map(|row| row.final_id)
        .collect();
    let mut direct_final: HashMap<CategoryId, FinalId> = HashMap::new();
    let mut skipped_heats: HashSet<HeatId> = HashSet::new();
    for row in sqlx::query!(
        r#"
        SELECT
            heats.id as "heat_id!: HeatId",
            categories.id as "category_id?: CategoryId",
            (
                SELECT final_slots.final_id
                FROM final_slots JOIN finals ON finals.id = final_slots.final_id
                WHERE final_slots.heat_id = heats.id
                ORDER BY finals."order", finals.name
                LIMIT 1
            ) as "final_id?: FinalId"
        FROM heats LEFT JOIN categories ON categories.heat_id = heats.id
        WHERE heats.skip
        "#
    )
    .fetch_all(&mut *db)
    .await?
    {
        let Some(final_id) = row.final_id.filter(|id| planned_finals.contains(id)) else {
            continue;
        };
        skipped_heats.insert(row.heat_id);
        if let Some(category_id) = row.category_id {
            direct_final.insert(category_id, final_id);
        }
    }
    let direct_acts: HashMap<ActId, FinalId> = acts_in_order
        .iter()
        .filter_map(|act| Some((act.id, *direct_final.get(&act.category_id)?)))
        .collect();

    // The finalist slots of each final, without those of skipped heats.
    let mut finalists: HashMap<FinalId, Vec<FinalistSlot>> = HashMap::new();
    for row in sqlx::query!(
        r#"
        SELECT
            final_slots.id as "id!: FinalSlotId",
            final_slots.final_id as "final_id!: FinalId",
            finals.name as "final_name!",
            final_slots.heat_id as "heat_id!: HeatId",
            heats.code as "heat!",
            number,
            act_id as "act_id: ActId",
            finals.placement_published,
            final_slots.started_at as "started_at: OffsetDateTime",
            final_slots.ended_at as "ended_at: OffsetDateTime",
            final_slots.music_started_at as "music_started_at: OffsetDateTime"
        FROM final_slots
        JOIN finals ON finals.id = final_slots.final_id
        JOIN heats ON heats.id = final_slots.heat_id
        ORDER BY finals.name, position
        "#
    )
    .fetch_all(&mut *db)
    .await?
    {
        if skipped_heats.contains(&row.heat_id) || !planned_finals.contains(&row.final_id) {
            continue;
        }
        // A withdrawn act has no category at the moment: the slot shows as
        // open.
        let act = row
            .act_id
            .filter(|_| row.placement_published)
            .and_then(|id| acts.get(&id))
            .cloned();
        finalists
            .entry(row.final_id)
            .or_default()
            .push(FinalistSlot {
                id: row.id,
                final_id: row.final_id,
                final_name: row.final_name,
                heat_id: row.heat_id,
                group_label: row.heat,
                number: row.number,
                act,
                started_at: row.started_at,
                ended_at: row.ended_at,
                music_started_at: row.music_started_at,
            });
    }

    let mut stored: HashMap<i64, Vec<Slot>> = HashMap::new();
    // Acts and finalist slots in a block's slots: they don't show up in their
    // home block on top.
    let mut placed: HashSet<ActId> = HashSet::new();
    let mut placed_finalists: HashSet<FinalSlotId> = HashSet::new();
    // The blocks with a stored order, which reruns alone don't make.
    let mut ordered: HashSet<i64> = HashSet::new();
    // The start blocks, with the final running in them.
    let act_blocks: HashMap<i64, Option<FinalId>> = rows
        .iter()
        .filter(|row| row.kind == EntryKind::Acts)
        .map(|row| (row.id, row.final_id))
        .collect();
    for row in sqlx::query!(
        r#"
        SELECT
            id as "id!",
            timeplan_id,
            act_id as "act_id: ActId",
            in_final,
            label,
            duration_seconds,
            started_at as "started_at: OffsetDateTime",
            ended_at as "ended_at: OffsetDateTime",
            heat_id as "heat_id: HeatId",
            number,
            rerun,
            music_started_at as "music_started_at: OffsetDateTime",
            info_board_state_id as "info_board_state_id: InfoBoardStateId"
        FROM timeplan_slots
        ORDER BY timeplan_id, position, id
        "#
    )
    .fetch_all(&mut *db)
    .await?
    {
        let Some(&final_id) = act_blocks.get(&row.timeplan_id) else {
            continue;
        };
        let slots = stored.entry(row.timeplan_id).or_default();
        // A final's slot, by heat and number; gone or unused ones are left
        // out. The block's own final first, should old data have a heat in
        // two.
        let finalist_at = |heat_id, number| {
            final_id
                .and_then(|id| finalists.get(&id))
                .into_iter()
                .chain(finalists.values())
                .flatten()
                .find(|slot| slot.heat_id == heat_id && slot.number == number)
        };
        if row.rerun {
            let run = match (row.act_id, row.heat_id, row.number) {
                (Some(act_id), _, _) => acts.get(&act_id).map(|act| {
                    Slot::Act(ActSlot {
                        started_at: row.started_at,
                        ended_at: row.ended_at,
                        music_started_at: row.music_started_at,
                        stored: true,
                        ..act.clone()
                    })
                }),
                (None, Some(heat_id), Some(number)) => finalist_at(heat_id, number).map(|slot| {
                    Slot::Finalist(FinalistSlot {
                        started_at: row.started_at,
                        ended_at: row.ended_at,
                        music_started_at: row.music_started_at,
                        ..slot.clone()
                    })
                }),
                _ => None,
            };
            if let Some(run) = run {
                slots.push(Slot::Rerun {
                    id: row.id,
                    run: Box::new(run),
                });
            }
            continue;
        }
        ordered.insert(row.timeplan_id);
        match (row.act_id, row.heat_id, row.number) {
            // Placed for its other start (Vorlauf or final): doesn't count.
            (Some(act_id), _, _) => {
                if row.in_final == direct_acts.contains_key(&act_id)
                    && let Some(act) = acts.get(&act_id)
                {
                    placed.insert(act_id);
                    slots.push(Slot::Act(ActSlot {
                        stored: true,
                        ..act.clone()
                    }));
                }
            }
            (None, Some(heat_id), Some(number)) => {
                let finalist =
                    finalist_at(heat_id, number).filter(|slot| placed_finalists.insert(slot.id));
                if let Some(finalist) = finalist {
                    slots.push(Slot::Finalist(finalist.clone()));
                }
            }
            // Only break slots are left, and the database gives each a state.
            _ => {
                if let Some(state) = row.info_board_state_id {
                    slots.push(Slot::Break(BreakSlot {
                        id: row.id,
                        label: row.label.unwrap_or_default(),
                        duration_seconds: row.duration_seconds.unwrap_or(0),
                        info_board: states[&state].clone(),
                        started_at: row.started_at,
                        ended_at: row.ended_at,
                    }));
                }
            }
        }
    }

    let homes = home_blocks(rows.iter().filter_map(|row| {
        (row.kind == EntryKind::Acts).then_some((
            row.id,
            row.category_id?,
            row.started_at.is_some(),
        ))
    }));
    let mut entries: Vec<Entry> = Vec::with_capacity(rows.len());
    for row in &rows {
        let manually_ordered = ordered.contains(&row.id);
        let mut slots = stored.remove(&row.id).unwrap_or_default();
        let trailing = slots
            .iter()
            .rposition(|slot| slot.run().1.is_none())
            .map_or(0, |last| last + 1);
        let reruns = slots.split_off(trailing);
        let mut einfahrzeit_seconds = 0;
        let mut preliminary_skipped = false;
        if row.kind == EntryKind::Acts {
            // After its stored slots, a final's block runs the final's other
            // finalist slots, then the other acts of its skipped heats, by
            // category.
            if let Some(final_id) = row.final_id {
                slots.extend(
                    finalists
                        .remove(&final_id)
                        .unwrap_or_default()
                        .into_iter()
                        .filter(|slot| !placed_finalists.contains(&slot.id))
                        .map(Slot::Finalist),
                );
                let mut direct: Vec<&ActSlot> = acts_in_order
                    .iter()
                    .filter(|act| {
                        direct_acts.get(&act.id) == Some(&final_id) && !placed.contains(&act.id)
                    })
                    .collect();
                direct.sort_by_key(|act| category_order.get(&act.category_id));
                slots.extend(direct.into_iter().cloned().map(Slot::Act));
                einfahrzeit_seconds = finals.get(&final_id).map_or(0, |f| f.einfahrzeit_seconds);
            }
            if let Some(home) = row.category_id {
                preliminary_skipped = direct_final.contains_key(&home);
                if homes.get(&home) == Some(&row.id) {
                    slots.extend(
                        acts_in_order
                            .iter()
                            .filter(|act| {
                                act.category_id == home
                                    && !placed.contains(&act.id)
                                    && !direct_acts.contains_key(&act.id)
                            })
                            .cloned()
                            .map(Slot::Act),
                    );
                }
                einfahrzeit_seconds = categories.get(&home).map_or(0, |c| c.einfahrzeit_seconds);
            }
            einfahrzeit_seconds = row.einfahrzeit_seconds.unwrap_or(einfahrzeit_seconds);
            slots.extend(reruns);
            // Stable: started slots first, then the others, each in their
            // planned order. Not by start time: that would trust the clock
            // (and imported data) more than the plan.
            slots.sort_by_key(|slot| !slot.is_started());
        }
        entries.push(Entry {
            id: row.id,
            kind: row.kind,
            earliest_start_time: row.earliest_start_time,
            duration_seconds: row.duration_seconds,
            label: row.label.clone(),
            category_id: row.category_id,
            category: row.category.clone(),
            final_id: row.final_id,
            final_name: row.final_name.clone(),
            einfahrzeit_override: row.einfahrzeit_seconds,
            info_board: row.info_board_state_id.map(|id| states[&id].clone()),
            internal: row.internal,
            started_at: row.started_at,
            ended_at: row.ended_at,
            slots,
            manually_ordered,
            preliminary_skipped,
            merged_into: None,
            einfahrzeit_seconds,
            warmup_seconds: 0,
        });
    }

    let blocks: Vec<Block> = entries
        .iter()
        .map(|entry| match entry.kind {
            // A block without a category (e.g. "Nachstarter") warms up only
            // if it has an own Einfahrzeit; a shared warm-up waiting for the
            // next category passes it by.
            EntryKind::Acts
                if entry.category_id.is_none()
                    && entry.final_id.is_none()
                    && entry.einfahrzeit_override.is_none() =>
            {
                Block::Acts {
                    einfahrzeit_seconds: 0,
                    empty: true,
                }
            }
            EntryKind::Acts => Block::Acts {
                einfahrzeit_seconds: entry.einfahrzeit_seconds,
                empty: entry.is_empty(),
            },
            EntryKind::Custom => Block::Custom,
        })
        .collect();
    for (entry, warmup) in entries.iter_mut().zip(effective_warmups(&blocks)) {
        entry.warmup_seconds = warmup;
    }

    let start_numbers = if Competition::start_numbers_sealed(&mut *db).await? {
        sqlx::query!(
            r#"
            SELECT
                number as "number!",
                act_id as "act_id: ActId",
                heat_id as "heat_id: HeatId",
                finalist_number
            FROM start_numbers
            "#
        )
        .fetch_all(&mut *db)
        .await?
        .into_iter()
        .filter_map(|row| {
            let start = match (row.act_id, row.heat_id, row.finalist_number) {
                (Some(act_id), _, _) => Start::Act(act_id),
                (None, Some(heat_id), Some(number)) => Start::Finalist(heat_id, number),
                // Its act or heat is gone; the number stays taken.
                _ => return None,
            };
            Some((start, row.number))
        })
        .collect()
    } else {
        planned_starts(&entries).zip(1..).collect()
    };

    let block_of_act = entries
        .iter()
        .flat_map(|entry| {
            entry
                .slots
                .iter()
                .filter_map(move |slot| slot.act().map(|act| (act.id, entry.id)))
        })
        .collect();

    let mut timeplan = Timeplan {
        entries,
        categories,
        finals,
        acts,
        block_of_act,
        direct_acts,
        start_numbers,
    };
    let merged = timeplan.merged_blocks();
    for entry in &mut timeplan.entries {
        entry.merged_into = merged.get(&entry.id).copied();
    }
    Ok(timeplan)
}

/// The ids of the timeplan entries in order.
pub async fn entry_ids(db: &mut SqliteConnection) -> sqlx::Result<Vec<i64>> {
    sqlx::query_scalar!(r#"SELECT id as "id!" FROM timeplan ORDER BY position, id"#)
        .fetch_all(db)
        .await
}

/// Numbers the entries `1..` in the given order.
pub async fn set_entry_order(db: &mut SqliteConnection, ids: &[i64]) -> sqlx::Result<()> {
    for (position, id) in (1_i64..).zip(ids) {
        sqlx::query!(
            "UPDATE timeplan SET position = ? WHERE id = ?",
            position,
            id
        )
        .execute(&mut *db)
        .await?;
    }
    Ok(())
}

/// Swaps an entry with the one that shows before it (`up`) or after it.
/// Blocks merged into another follow right behind that one. Returns whether
/// there was one to swap with.
pub async fn swap_with_neighbour(
    db: &mut SqliteConnection,
    id: i64,
    up: bool,
) -> sqlx::Result<bool> {
    let entries = load(&mut *db).await?.entries;
    let mut ids: Vec<i64> = entries
        .iter()
        .filter(|e| e.merged_into.is_none())
        .map(|e| e.id)
        .collect();
    let Some(index) = ids.iter().position(|&e| e == id) else {
        return Ok(false);
    };
    let other = if up {
        index.checked_sub(1)
    } else {
        Some(index + 1).filter(|&i| i < ids.len())
    };
    let Some(other) = other else {
        return Ok(false);
    };
    ids.swap(index, other);
    let order: Vec<i64> = ids
        .into_iter()
        .flat_map(|id| {
            let merged = entries.iter().filter(move |e| e.merged_into == Some(id));
            std::iter::once(id).chain(merged.map(|e| e.id))
        })
        .collect();
    set_entry_order(db, &order).await?;
    Ok(true)
}

/// The database's current time, like `datetime('now')` but with
/// milliseconds. One step of the live timeplan writes the same time
/// everywhere, so "ended in the same step" can be told from the times; two
/// steps (separate write transactions) don't share a millisecond.
pub async fn now(db: &mut SqliteConnection) -> sqlx::Result<String> {
    sqlx::query_scalar!(r#"SELECT strftime('%Y-%m-%d %H:%M:%f', 'now') as "now!: String""#)
        .fetch_one(db)
        .await
}

/// Starts a slot at `now` (see [`now`]).
pub async fn start_slot(db: &mut SqliteConnection, slot: &Slot, now: &str) -> sqlx::Result<()> {
    match slot {
        Slot::Act(act) => {
            sqlx::query!("UPDATE acts SET started_at = ? WHERE id = ?", now, act.id)
                .execute(db)
                .await?;
        }
        Slot::Break(BreakSlot { id, .. }) | Slot::Rerun { id, .. } => {
            sqlx::query!(
                "UPDATE timeplan_slots SET started_at = ? WHERE id = ?",
                now,
                id
            )
            .execute(db)
            .await?;
        }
        Slot::Finalist(finalist) => {
            sqlx::query!(
                "UPDATE final_slots SET started_at = ? WHERE id = ?",
                now,
                finalist.id
            )
            .execute(db)
            .await?;
        }
    }
    Ok(())
}

/// Ends a running slot at `now` (see [`now`]).
pub async fn end_slot(db: &mut SqliteConnection, slot: &Slot, now: &str) -> sqlx::Result<()> {
    match slot {
        Slot::Act(act) => {
            sqlx::query!("UPDATE acts SET ended_at = ? WHERE id = ?", now, act.id)
                .execute(db)
                .await?;
        }
        Slot::Break(BreakSlot { id, .. }) | Slot::Rerun { id, .. } => {
            sqlx::query!(
                "UPDATE timeplan_slots SET ended_at = ? WHERE id = ?",
                now,
                id
            )
            .execute(db)
            .await?;
        }
        Slot::Finalist(finalist) => {
            sqlx::query!(
                "UPDATE final_slots SET ended_at = ? WHERE id = ?",
                now,
                finalist.id
            )
            .execute(db)
            .await?;
        }
    }
    Ok(())
}

/// Puts a running slot back to planned. An act (or finalist) forgets its
/// music start.
pub async fn unstart_slot(db: &mut SqliteConnection, slot: &Slot) -> sqlx::Result<()> {
    match slot {
        Slot::Act(act) => {
            sqlx::query!(
                "UPDATE acts SET started_at = NULL, music_started_at = NULL WHERE id = ?",
                act.id
            )
            .execute(db)
            .await?;
        }
        Slot::Break(BreakSlot { id, .. }) | Slot::Rerun { id, .. } => {
            sqlx::query!(
                "UPDATE timeplan_slots SET started_at = NULL, music_started_at = NULL WHERE id = ?",
                id
            )
            .execute(db)
            .await?;
        }
        Slot::Finalist(finalist) => {
            sqlx::query!(
                "UPDATE final_slots SET started_at = NULL, music_started_at = NULL WHERE id = ?",
                finalist.id
            )
            .execute(db)
            .await?;
        }
    }
    Ok(())
}

/// Makes an ended slot run again.
pub async fn reopen_slot(db: &mut SqliteConnection, slot: &Slot) -> sqlx::Result<()> {
    match slot {
        Slot::Act(act) => {
            sqlx::query!("UPDATE acts SET ended_at = NULL WHERE id = ?", act.id)
                .execute(db)
                .await?;
        }
        Slot::Break(BreakSlot { id, .. }) | Slot::Rerun { id, .. } => {
            sqlx::query!("UPDATE timeplan_slots SET ended_at = NULL WHERE id = ?", id)
                .execute(db)
                .await?;
        }
        Slot::Finalist(finalist) => {
            sqlx::query!(
                "UPDATE final_slots SET ended_at = NULL WHERE id = ?",
                finalist.id
            )
            .execute(db)
            .await?;
        }
    }
    Ok(())
}

/// Records that the music of a running act started `seconds_ago`, unless it
/// did before: the act timer counts from the first start, not from pressing
/// "Weiter". The act may also run in a final's slot, placed there and
/// published, or in a rerun of either. Returns whether it was recorded.
pub async fn mark_music_started(
    db: &sqlx::SqlitePool,
    act_id: ActId,
    seconds_ago: f64,
) -> sqlx::Result<bool> {
    let mut tx = crate::reloadable_sqlite::begin_write(db).await?;
    let act = sqlx::query!(
        r#"
        UPDATE acts SET music_started_at = datetime(julianday('now') - ? / 86400.0)
        WHERE id = ? AND started_at IS NOT NULL AND ended_at IS NULL AND music_started_at IS NULL
        "#,
        seconds_ago,
        act_id
    )
    .execute(&mut *tx)
    .await?;
    let finalist = sqlx::query!(
        r#"
        UPDATE final_slots SET music_started_at = datetime(julianday('now') - ? / 86400.0)
        WHERE act_id = ? AND started_at IS NOT NULL AND ended_at IS NULL AND music_started_at IS NULL
            AND final_id IN (SELECT id FROM finals WHERE placement_published)
        "#,
        seconds_ago,
        act_id
    )
    .execute(&mut *tx)
    .await?;
    let rerun = sqlx::query!(
        r#"
        UPDATE timeplan_slots SET music_started_at = datetime(julianday('now') - ?1 / 86400.0)
        WHERE rerun AND started_at IS NOT NULL AND ended_at IS NULL AND music_started_at IS NULL
            AND (act_id = ?2 OR EXISTS (
                SELECT 1 FROM final_slots JOIN finals ON finals.id = final_slots.final_id
                WHERE final_slots.heat_id = timeplan_slots.heat_id
                    AND final_slots.number = timeplan_slots.number
                    AND final_slots.act_id = ?2 AND finals.placement_published
            ))
        "#,
        seconds_ago,
        act_id
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(act.rows_affected() + finalist.rows_affected() + rerun.rows_affected() > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn acts(einfahrzeit_seconds: i64, empty: bool) -> Block {
        Block::Acts {
            einfahrzeit_seconds,
            empty,
        }
    }

    #[test]
    fn blocks_keep_their_own_warmup() {
        assert_eq!(
            effective_warmups(&[acts(600, false), acts(300, false)]),
            [600, 300]
        );
    }

    #[test]
    fn empty_blocks_get_no_warmup() {
        assert_eq!(
            effective_warmups(&[acts(600, true), acts(300, false)]),
            [0, 300]
        );
    }

    #[test]
    fn shared_warmup_stays_with_the_first_category() {
        assert_eq!(
            effective_warmups(&[acts(600, false), acts(0, false), acts(0, false)]),
            [600, 0, 0]
        );
    }

    #[test]
    fn shared_warmup_of_an_empty_category_moves_on() {
        assert_eq!(
            effective_warmups(&[
                acts(600, true),
                acts(0, true),
                acts(0, false),
                acts(0, false)
            ]),
            [0, 0, 600, 0]
        );
    }

    #[test]
    fn nobody_warms_up_across_a_break() {
        assert_eq!(
            effective_warmups(&[acts(600, true), Block::Custom, acts(0, false)]),
            [0, 0, 0]
        );
    }

    #[test]
    fn a_new_warmup_replaces_a_pending_one() {
        assert_eq!(
            effective_warmups(&[acts(600, true), acts(300, true), acts(0, false)]),
            [0, 0, 300]
        );
    }

    #[test]
    fn a_started_block_stays_the_home_of_its_category() {
        let (a, b) = (CategoryId::new(), CategoryId::new());
        let homes = home_blocks([(1, a, false), (2, b, false), (3, a, false)]);
        assert_eq!((homes[&a], homes[&b]), (1, 2));
        // Block 3 started before block 1 moved in front of it.
        let homes = home_blocks([(1, a, false), (3, a, true), (4, a, true)]);
        assert_eq!(homes[&a], 3);
    }

    #[test]
    fn entry_fields_are_checked_for_their_kind() {
        let emu11 = CategoryId::new();
        let block = EntryFields::new(None, Some(emu11), None, None, Some(60), Some(300));
        assert_eq!(
            block,
            Ok(EntryFields {
                kind: EntryKind::Acts,
                category_id: Some(emu11),
                final_id: None,
                label: None,
                duration_seconds: None,
                einfahrzeit_seconds: Some(300),
                internal: false,
            })
        );
        let late = EntryFields::new(
            Some(EntryKind::Acts),
            None,
            None,
            Some(" Nachstarter ".into()),
            None,
            None,
        );
        assert_eq!(late.unwrap().label.as_deref(), Some("Nachstarter"));
        assert!(
            EntryFields::new(
                Some(EntryKind::Acts),
                None,
                None,
                Some(" ".into()),
                None,
                None
            )
            .is_err()
        );
        assert!(EntryFields::new(None, None, None, Some("Pause".into()), None, None).is_err());
        assert!(EntryFields::new(None, None, None, Some("Pause".into()), Some(0), None).is_err());
        assert!(
            EntryFields::new(
                Some(EntryKind::Custom),
                Some(emu11),
                None,
                Some("Pause".into()),
                Some(60),
                None
            )
            .is_err()
        );
        let pause = EntryFields::new(None, None, None, Some("Pause".into()), Some(60), Some(5));
        assert_eq!(pause.unwrap().einfahrzeit_seconds, None);

        // A final's block, without kind: a start block.
        let id = FinalId::new();
        let final_block = EntryFields::new(None, None, Some(id), None, None, None);
        assert_eq!(final_block.as_ref().unwrap().kind, EntryKind::Acts);
        assert_eq!(final_block.unwrap().final_id, Some(id));
        assert!(EntryFields::new(None, Some(emu11), Some(id), None, None, None).is_err());
        assert!(
            EntryFields::new(
                Some(EntryKind::Custom),
                None,
                Some(id),
                Some("Pause".into()),
                Some(60),
                None
            )
            .is_err()
        );
    }

    #[test]
    fn kinds_are_derived_from_the_category() {
        assert_eq!(EntryKind::derive(None, true), EntryKind::Acts);
        assert_eq!(EntryKind::derive(None, false), EntryKind::Custom);
        assert_eq!(
            EntryKind::derive(Some(EntryKind::Acts), false),
            EntryKind::Acts
        );
    }
}
