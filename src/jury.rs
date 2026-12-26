//! The jury registration (#225): clubs register their judges (JurorInnen)
//! for the heats' Vorlaufs and the finals (jury units), admins check each club's jury
//! obligation and plan the jury. Everything is behind the
//! `jury_registration` feature of the competition (see `Features`).

use crate::ids::{
    CategoryId, ClubId, FinalId, HeatId, JudgeId, JuryAssignmentId, JurySessionId, JuryUnitId,
    RiderId,
};
use axum::{
    extract::FromRequestParts,
    http::{StatusCode, request::Parts},
};
use time::{Date, OffsetDateTime};

use crate::{
    act_type::ActType,
    competition::{Competition, Features, JuryRules},
    groups::ensure_club_access,
    http_server::{
        HttpError,
        extractor::auth::Auth,
        routes::query::predict_timeplan::{self, TimeplanEntry, TimeplanSlot},
    },
    jury_sessions::{self, UnitCategory},
    people::{self, Person},
    reloadable_sqlite::ReloadableSqlite,
    timeplan::Audience,
};

time::serde::format_description!(pub(crate) iso_date, Date, "[year]-[month]-[day]");

/// Guard for every jury endpoint: they don't exist (404) while the feature
/// is off. Read per request, so turning it on or off applies immediately.
#[derive(Debug)]
pub struct JuryEnabled;

impl<S: Send + Sync> FromRequestParts<S> for JuryEnabled {
    type Rejection = HttpError;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        let Some(db) = parts.extensions.get::<ReloadableSqlite>() else {
            return Err(HttpError::NotFound);
        };
        let db = db.get().await.clone();
        if Features::current(&db).await?.jury_registration {
            Ok(JuryEnabled)
        } else {
            Err(HttpError::NotFound)
        }
    }
}

/// Which kind of jury unit: a heat's Vorlauf or a final.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    serde::Serialize,
    serde::Deserialize,
    sqlx::Type,
    utoipa::ToSchema,
)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "TEXT", rename_all = "snake_case")]
pub enum JuryUnitKind {
    /// The Vorlauf of a heat.
    Heat,
    /// A final.
    Final,
}

impl JuryUnitKind {
    /// How the unmapped list names the kind.
    fn label(self) -> &'static str {
        match self {
            JuryUnitKind::Heat => "heat",
            JuryUnitKind::Final => "final",
        }
    }
}

/// How the unmapped list names the jury unit a registration had: `heat: E EW`
/// or `final: Finale EW`.
pub fn unit_label(kind: JuryUnitKind, name: &str) -> String {
    format!("{}: {name}", kind.label())
}

/// What judges register for and get assigned to: the Vorlauf of a heat or a
/// final (ADR 0016). Its settings live on the heat or the final.
#[derive(Debug, Clone, serde::Serialize, utoipa::ToSchema)]
pub struct JuryUnit {
    /// The heat's or the final's id.
    pub id: JuryUnitId,
    pub kind: JuryUnitKind,
    /// The heat's or the final's readable name; renaming it keeps the
    /// registrations. Judges and the jury lead read this one.
    pub name: String,
    /// The heat's or the final's short code.
    pub code: String,
    pub description: Option<String>,
    /// Judges can register for it: its setting, and never for a skipped
    /// Vorlauf.
    pub registrable: bool,
    /// The jury lead's setting alone, which a skipped Vorlauf overrides.
    pub registrable_setting: bool,
    /// The heat's Vorlauf is skipped ("Vorlauf entfällt"). Registrations it
    /// already has are flagged for the jury lead to move.
    pub skipped: bool,
    /// Jury deployments (Einsätze) it counts for.
    pub deployments: i64,
    /// Judges it needs per task.
    pub needed_technical: i64,
    pub needed_performance: i64,
    pub needed_dismounts: i64,
    /// Reserve judges it plans per task (ADR 0029).
    pub reserve_technical: i64,
    pub reserve_performance: i64,
    pub reserve_dismounts: i64,
    /// The discipline: the act type of a heat's categories (the first one's
    /// if they differ, else the final it feeds) or of a final. `None` for a
    /// heat without categories that feeds no final.
    pub act_type: Option<ActType>,
    /// The final a heat feeds (one at most); `None` for a final and for a
    /// heat that feeds none.
    pub final_id: Option<FinalId>,
    /// The day it runs, derived from the timeplan; `None` while it isn't
    /// planned in it.
    #[serde(with = "iso_date::option")]
    #[schema(value_type = Option<String>, format = Date)]
    pub day: Option<Date>,
    /// The Durchgänge of the unit (ADR 0019), in their order; at least one.
    /// An unsplit unit has one holding all its categories.
    pub sessions: Vec<crate::jury_sessions::JurySession>,
}

/// A heat's Vorlauf counts 2 jury deployments (Konzept: "Vorlauf entspricht
/// 2 Wertungseinsätzen").
pub const HEAT_DEPLOYMENTS: i64 = 2;
/// A final counts 1.
pub const FINAL_DEPLOYMENTS: i64 = 1;
/// 5 judges per task allow dropping the highest and lowest score (Konzept
/// Gemeinsame Wettkämpfe 4.1).
pub const NEEDED_JUDGES: i64 = 5;
pub const NEEDED_DISMOUNT_COUNTERS: i64 = 3;
/// One reserve judge per task (#497, ADR 0029); 0 plans none.
pub const RESERVE_JUDGES: i64 = 1;

/// The settings of a jury unit as a heat or final stores them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnitSettings {
    pub registrable: bool,
    pub deployments: i64,
    pub needed_technical: i64,
    pub needed_performance: i64,
    pub needed_dismounts: i64,
    pub reserve_technical: i64,
    pub reserve_performance: i64,
    pub reserve_dismounts: i64,
}

impl UnitSettings {
    /// What a heat or final gets without settings (JURY-2): built into the
    /// binary.
    pub fn default_for(kind: JuryUnitKind) -> Self {
        Self {
            registrable: true,
            deployments: match kind {
                JuryUnitKind::Heat => HEAT_DEPLOYMENTS,
                JuryUnitKind::Final => FINAL_DEPLOYMENTS,
            },
            needed_technical: NEEDED_JUDGES,
            needed_performance: NEEDED_JUDGES,
            needed_dismounts: NEEDED_DISMOUNT_COUNTERS,
            reserve_technical: RESERVE_JUDGES,
            reserve_performance: RESERVE_JUDGES,
            reserve_dismounts: RESERVE_JUDGES,
        }
    }

    /// The default with what a competition file sets; fails with an English
    /// message on a negative number. `needed` and `reserve` are the counts
    /// for technical, performance and dismounts.
    pub fn resolve(
        kind: JuryUnitKind,
        registrable: Option<bool>,
        deployments: Option<i64>,
        needed: [Option<i64>; 3],
        reserve: [Option<i64>; 3],
    ) -> Result<Self, String> {
        let default = Self::default_for(kind);
        let settings = Self {
            registrable: registrable.unwrap_or(default.registrable),
            deployments: deployments.unwrap_or(default.deployments),
            needed_technical: needed[0].unwrap_or(default.needed_technical),
            needed_performance: needed[1].unwrap_or(default.needed_performance),
            needed_dismounts: needed[2].unwrap_or(default.needed_dismounts),
            reserve_technical: reserve[0].unwrap_or(default.reserve_technical),
            reserve_performance: reserve[1].unwrap_or(default.reserve_performance),
            reserve_dismounts: reserve[2].unwrap_or(default.reserve_dismounts),
        };
        if [
            settings.deployments,
            settings.needed_technical,
            settings.needed_performance,
            settings.needed_dismounts,
            settings.reserve_technical,
            settings.reserve_performance,
            settings.reserve_dismounts,
        ]
        .iter()
        .any(|n| *n < 0)
        {
            return Err("the jury deployments and needed judges can't be negative".to_string());
        }
        Ok(settings)
    }

    /// The settings as fields of the file: `None` where they are the default.
    pub fn for_file(self, kind: JuryUnitKind) -> [Option<i64>; 8] {
        let default = Self::default_for(kind);
        let differs = |value: i64, default: i64| (value != default).then_some(value);
        [
            (self.registrable != default.registrable).then_some(i64::from(self.registrable)),
            differs(self.deployments, default.deployments),
            differs(self.needed_technical, default.needed_technical),
            differs(self.needed_performance, default.needed_performance),
            differs(self.needed_dismounts, default.needed_dismounts),
            differs(self.reserve_technical, default.reserve_technical),
            differs(self.reserve_performance, default.reserve_performance),
            differs(self.reserve_dismounts, default.reserve_dismounts),
        ]
    }
}

/// What the jury lead sets for a jury unit (JURY-2, D2).
#[derive(Debug, Clone, serde::Deserialize, utoipa::ToSchema)]
pub struct JuryUnitFields {
    pub kind: JuryUnitKind,
    pub id: JuryUnitId,
    pub registrable: bool,
    pub deployments: i64,
    pub needed_technical: i64,
    pub needed_performance: i64,
    pub needed_dismounts: i64,
    /// Reserve judges per task (#497); absent: unchanged.
    #[serde(default)]
    pub reserve_technical: Option<i64>,
    #[serde(default)]
    pub reserve_performance: Option<i64>,
    #[serde(default)]
    pub reserve_dismounts: Option<i64>,
}

impl JuryUnitFields {
    /// Checks the numbers. The message is German.
    pub fn validate(&self) -> Result<(), String> {
        if [
            Some(self.deployments),
            Some(self.needed_technical),
            Some(self.needed_performance),
            Some(self.needed_dismounts),
            self.reserve_technical,
            self.reserve_performance,
            self.reserve_dismounts,
        ]
        .iter()
        .flatten()
        .any(|n| *n < 0)
        {
            return Err("Einsätze und benötigte JurorInnen dürfen nicht negativ sein.".to_string());
        }
        Ok(())
    }
}

/// Loads the jury units in the order of the timeplan: by the first block of
/// the heat's categories or of the final; units the timeplan doesn't run
/// last, by name. The day is the planned day of that block.
pub async fn list_units(db: &sqlx::SqlitePool) -> Result<Vec<JuryUnit>, HttpError> {
    let blocks = predicted_blocks(db).await;
    list_units_in(db, &blocks).await
}

/// The blocks of the predicted timeplan; none while it can't be predicted
/// (logged), so the jury pages still work without a timeplan.
pub(crate) async fn predicted_blocks(db: &sqlx::SqlitePool) -> Vec<predict_timeplan::TimeplanItem> {
    match predict_timeplan::predict(db, Audience::OrganizerTeam).await {
        Ok(plan) => plan.items,
        Err(e) => {
            tracing::warn!("No days for the jury units, the timeplan can't be predicted: {e:?}");
            vec![]
        }
    }
}

/// The position of the first block that runs a category the predicate
/// accepts: where its acts really start, whichever block's home they are in
/// (acts of several categories can interleave in one block). A category
/// without acts in the timeplan keeps its place: it runs in its home block,
/// so its unit still has a day. Acts that start directly in a final count for
/// that, not for their category; a skipped Vorlauf's home block runs none.
fn category_block(
    blocks: &[predict_timeplan::TimeplanItem],
    wanted: &dyn Fn(CategoryId) -> bool,
) -> Option<usize> {
    let has_act = |entry: &TimeplanEntry| {
        match entry {
        TimeplanEntry::Acts { slots, .. } => slots.iter().any(|slot| {
            matches!(slot, TimeplanSlot::Act(act) if act.final_id.is_none() && wanted(act.category_id))
        }),
        TimeplanEntry::Custom { .. } => false,
    }
    };
    let is_home = |entry: &TimeplanEntry| {
        matches!(
            entry,
            TimeplanEntry::Acts {
                home_category_id: Some(id),
                preliminary_skipped: false,
                ..
            } if wanted(*id)
        )
    };
    blocks
        .iter()
        .position(|item| has_act(&item.timeplan_entry))
        .or_else(|| blocks.iter().position(|item| is_home(&item.timeplan_entry)))
}

/// The position of the first block that runs a start of the final, whichever
/// block's home it is in; without starts, the final's own block.
fn final_block(blocks: &[predict_timeplan::TimeplanItem], wanted: FinalId) -> Option<usize> {
    let has_start = |entry: &TimeplanEntry| match entry {
        TimeplanEntry::Acts { slots, .. } => slots.iter().any(|slot| match slot {
            TimeplanSlot::Act(act) => act.final_id == Some(wanted),
            TimeplanSlot::Finalist(finalist) => finalist.final_id == wanted,
            TimeplanSlot::Break(_) => false,
        }),
        TimeplanEntry::Custom { .. } => false,
    };
    let is_home = |entry: &TimeplanEntry| matches!(entry, TimeplanEntry::Acts { final_id: Some(id), .. } if *id == wanted);
    blocks
        .iter()
        .position(|item| has_start(&item.timeplan_entry))
        .or_else(|| blocks.iter().position(|item| is_home(&item.timeplan_entry)))
}

/// [`list_units`] with the predicted timeplan blocks at hand.
pub(crate) async fn list_units_in(
    db: &sqlx::SqlitePool,
    blocks: &[predict_timeplan::TimeplanItem],
) -> Result<Vec<JuryUnit>, HttpError> {
    let mut conn = db.acquire().await?;
    let rows = sqlx::query!(
        r#"
        SELECT
            id as "id!: JuryUnitId",
            kind as "kind!: JuryUnitKind",
            name as "name!",
            code as "code!",
            description,
            registrable as "registrable!: bool",
            registrable_setting as "registrable_setting!: bool",
            skipped as "skipped!: bool",
            deployments as "deployments!: i64",
            needed_technical as "needed_technical!: i64",
            needed_performance as "needed_performance!: i64",
            needed_dismounts as "needed_dismounts!: i64",
            reserve_technical as "reserve_technical!: i64",
            reserve_performance as "reserve_performance!: i64",
            reserve_dismounts as "reserve_dismounts!: i64"
        FROM view_jury_unit
        "#
    )
    .fetch_all(&mut *conn)
    .await?;
    let categories = sqlx::query!(
        r#"SELECT id as "id!: CategoryId", name as "name!", "order", heat_id as "heat_id: HeatId",
            act_type as "act_type!: ActType"
            FROM categories ORDER BY "order", name"#
    )
    .fetch_all(&mut *conn)
    .await?;
    let slots = sqlx::query!(
        r#"SELECT DISTINCT final_id as "final_id!: FinalId", heat_id as "heat_id!: HeatId"
        FROM final_slots WHERE heat_id IS NOT NULL"#
    )
    .fetch_all(&mut *conn)
    .await?;
    let session_rows = jury_sessions::load_session_rows(&mut conn).await?;
    let memberships = jury_sessions::load_memberships(&mut conn).await?;
    let feeds = sqlx::query!(
        r#"SELECT heat_id as "heat_id!: HeatId", MIN(final_id) as "final_id!: FinalId"
        FROM final_slots WHERE heat_id IS NOT NULL GROUP BY heat_id"#
    )
    .fetch_all(&mut *conn)
    .await?;
    let final_types = sqlx::query!(
        r#"SELECT id as "id!: FinalId", act_type as "act_type!: ActType" FROM finals"#
    )
    .fetch_all(&mut *conn)
    .await?;
    drop(conn);

    // Where each unit first runs: the position and planned day of its block.
    // Without a timeplan (or without a start time for its first block) there
    // are no days.
    let first_block = |position: Option<usize>| {
        position.map(|position| (position, blocks[position].planned_start.date()))
    };
    let mut units: Vec<(Option<(usize, Date)>, JuryUnit)> = rows
        .into_iter()
        .map(|row| {
            let block = match row.kind {
                JuryUnitKind::Heat => first_block(category_block(blocks, &|category| {
                    categories
                        .iter()
                        .any(|c| c.id == category && c.heat_id == Some(row.id.as_heat()))
                })),
                JuryUnitKind::Final => first_block(final_block(blocks, row.id.as_final())),
            };
            let final_id = match row.kind {
                JuryUnitKind::Heat => feeds
                    .iter()
                    .find(|f| f.heat_id == row.id.as_heat())
                    .map(|f| f.final_id),
                JuryUnitKind::Final => None,
            };
            let own_type =
                |id: FinalId| final_types.iter().find(|f| f.id == id).map(|f| f.act_type);
            let act_type = match row.kind {
                JuryUnitKind::Heat => categories
                    .iter()
                    .find(|c| c.heat_id == Some(row.id.as_heat()))
                    .map(|c| c.act_type)
                    .or_else(|| final_id.and_then(own_type)),
                JuryUnitKind::Final => own_type(row.id.as_final()),
            };
            let unit_categories: Vec<UnitCategory> = categories
                .iter()
                .filter(|c| match row.kind {
                    JuryUnitKind::Heat => c.heat_id == Some(row.id.as_heat()),
                    JuryUnitKind::Final => slots.iter().any(|slot| {
                        slot.final_id == row.id.as_final() && Some(slot.heat_id) == c.heat_id
                    }),
                })
                .map(|c| UnitCategory {
                    id: c.id,
                    name: c.name.clone(),
                    order: c.order,
                })
                .collect();
            // A heat's Durchgänge follow the timeplan; a final's block has no
            // per-category position.
            let position = |category: &UnitCategory| {
                if row.kind == JuryUnitKind::Final {
                    return usize::MAX;
                }
                category_block(blocks, &|id| id == category.id).unwrap_or(usize::MAX)
            };
            let own_sessions: Vec<_> = session_rows
                .iter()
                .filter(|s| s.unit_id == row.id)
                .copied()
                .collect();
            let mut sessions = jury_sessions::assemble(
                row.id,
                &unit_categories,
                &position,
                &own_sessions,
                &memberships,
                (
                    row.needed_technical,
                    row.needed_performance,
                    row.needed_dismounts,
                ),
                (
                    row.reserve_technical,
                    row.reserve_performance,
                    row.reserve_dismounts,
                ),
            );
            for session in &mut sessions {
                session.day = session_position(blocks, row.kind, row.id, session)
                    .map(|position| blocks[position].planned_start.date());
            }
            let unit = JuryUnit {
                sessions,
                act_type,
                final_id,
                id: row.id,
                kind: row.kind,
                name: row.name,
                code: row.code,
                description: row.description.filter(|d| !d.trim().is_empty()),
                registrable: row.registrable,
                registrable_setting: row.registrable_setting,
                skipped: row.skipped,
                deployments: row.deployments,
                needed_technical: row.needed_technical,
                needed_performance: row.needed_performance,
                needed_dismounts: row.needed_dismounts,
                reserve_technical: row.reserve_technical,
                reserve_performance: row.reserve_performance,
                reserve_dismounts: row.reserve_dismounts,
                day: block.map(|(_, day)| day),
            };
            (block, unit)
        })
        .collect();
    units.sort_by(|(a_block, a), (b_block, b)| {
        let key = |block: &Option<(usize, Date)>, unit: &JuryUnit| {
            (
                block.map_or(usize::MAX, |(position, _)| position),
                unit.kind == JuryUnitKind::Final,
                unit.name.clone(),
            )
        };
        key(a_block, a).cmp(&key(b_block, b))
    });
    Ok(units.into_iter().map(|(_, unit)| unit).collect())
}

/// The jury unit a heat or final has, by its id, or `None`: whether judges
/// can register for it now.
pub async fn unit_is_registrable(
    conn: &mut sqlx::SqliteConnection,
    kind: JuryUnitKind,
    id: JuryUnitId,
) -> sqlx::Result<Option<bool>> {
    sqlx::query_scalar!(
        r#"SELECT registrable as "registrable!: bool" FROM view_jury_unit WHERE kind = ? AND id = ?"#,
        kind,
        id
    )
    .fetch_optional(conn)
    .await
}

/// A linked judge's rider has an act in a category of a heat (#405).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, utoipa::ToSchema)]
pub struct RideConflict {
    /// The category the rider rides in.
    pub category: String,
    /// The rider is only a replacement (Ersatzfahrer) there.
    pub replacement: bool,
}

/// One heat a rider rides in: the category, and whether only as replacement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct HeatRide {
    pub rider_id: RiderId,
    pub heat_id: HeatId,
    pub category: String,
    pub replacement: bool,
}

/// The heats riders ride in (#405), one row per rider and heat. A rider rides
/// in a heat when they take part (also as replacement) in a not withdrawn act
/// whose category belongs to it; an act without a category rides nowhere. The
/// regular ride is preferred over a replacement ride, then the first category.
/// Each of `club_id`, `rider_id` and `heat_id` narrows the rows when given.
pub(crate) async fn heat_rides(
    conn: &mut sqlx::SqliteConnection,
    club_id: Option<ClubId>,
    rider_id: Option<RiderId>,
    heat_id: Option<HeatId>,
) -> sqlx::Result<Vec<HeatRide>> {
    let rows = sqlx::query!(
        r#"
        SELECT
            p.rider_id as "rider_id!: RiderId",
            c.heat_id as "heat_id!: HeatId",
            c.name as "category!",
            c."order" as "order: i64",
            p.is_replacement as "replacement!: bool"
        FROM act_participants p
        JOIN view_act a ON a.id = p.act_id
        JOIN categories c ON c.id = a.category_id
        JOIN rider r ON r.id = p.rider_id
        WHERE a.withdrawn_at IS NULL
            AND c.heat_id IS NOT NULL
            AND (?1 IS NULL OR r.club_id = ?1)
            AND (?2 IS NULL OR p.rider_id = ?2)
            AND (?3 IS NULL OR c.heat_id = ?3)
        "#,
        club_id,
        rider_id,
        heat_id
    )
    .fetch_all(conn)
    .await?;
    let mut rides: Vec<(bool, Option<i64>, HeatRide)> = rows
        .into_iter()
        .map(|row| {
            (
                row.replacement,
                row.order,
                HeatRide {
                    rider_id: row.rider_id,
                    heat_id: row.heat_id,
                    category: row.category,
                    replacement: row.replacement,
                },
            )
        })
        .collect();
    rides.sort_by(|(a_replacement, a_order, a), (b_replacement, b_order, b)| {
        (a_replacement, a_order.is_none(), a_order, &a.category).cmp(&(
            b_replacement,
            b_order.is_none(),
            b_order,
            &b.category,
        ))
    });
    let mut seen = std::collections::HashSet::new();
    Ok(rides
        .into_iter()
        .map(|(_, _, ride)| ride)
        .filter(|ride| seen.insert((ride.rider_id, ride.heat_id)))
        .collect())
}

/// How `rider_id` rides in the heat `heat_id`, or `None` when they don't.
pub async fn ride_conflict(
    conn: &mut sqlx::SqliteConnection,
    rider_id: RiderId,
    heat_id: HeatId,
) -> sqlx::Result<Option<RideConflict>> {
    Ok(heat_rides(conn, None, Some(rider_id), Some(heat_id))
        .await?
        .into_iter()
        .next()
        .map(|ride| RideConflict {
            category: ride.category,
            replacement: ride.replacement,
        }))
}

/// A rider of a club and a heat they ride in, for the club's jury dialog: it
/// shows the heat as unavailable for a judge made from this rider (#405).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, utoipa::ToSchema)]
pub struct RiderRideConflict {
    pub rider_id: RiderId,
    /// The heat's jury unit.
    pub unit_id: JuryUnitId,
    /// The category the rider rides in.
    pub category: String,
    /// The rider is only a replacement (Ersatzfahrer) there.
    pub replacement: bool,
}

/// Every heat the riders of `club_id` ride in, and every final such a heat
/// feeds (#408): also as members of another club's group.
pub async fn list_ride_conflicts(
    conn: &mut sqlx::SqliteConnection,
    club_id: ClubId,
) -> sqlx::Result<Vec<RiderRideConflict>> {
    let heats = heat_rides(conn, Some(club_id), None, None).await?;
    let finals = final_rides(conn, Some(club_id), None, None).await?;
    Ok(heats
        .into_iter()
        .map(|ride| (ride.rider_id, JuryUnitId(ride.heat_id.0), ride))
        .chain(
            finals
                .into_iter()
                .map(|(final_id, ride)| (ride.rider_id, JuryUnitId(final_id.0), ride)),
        )
        .map(|(rider_id, unit_id, ride)| RiderRideConflict {
            rider_id,
            unit_id,
            category: ride.category,
            replacement: ride.replacement,
        })
        .collect())
}

/// The finals riders could ride in (#408), one row per rider and final: the
/// riders with a not withdrawn act in a category of a heat that fills slots of
/// the final. Before the slots are filled that is all anybody knows, and a
/// skipped Vorlauf puts its acts into the final for sure. The category shown
/// is picked like in [`heat_rides`]. Each of `club_id`, `rider_id` and
/// `final_id` narrows the rows when given.
async fn final_rides(
    conn: &mut sqlx::SqliteConnection,
    club_id: Option<ClubId>,
    rider_id: Option<RiderId>,
    final_id: Option<FinalId>,
) -> sqlx::Result<Vec<(FinalId, HeatRide)>> {
    Ok(sqlx::query!(
        r#"
        SELECT rider_id as "rider_id!: RiderId", final_id as "final_id!: FinalId",
            heat_id as "heat_id!: HeatId", category as "category!",
            replacement as "replacement!: bool"
        FROM (
            SELECT
                p.rider_id, fs.final_id, c.heat_id, c.name as category,
                p.is_replacement as replacement,
                ROW_NUMBER() OVER (
                    PARTITION BY p.rider_id, fs.final_id
                    ORDER BY p.is_replacement, c."order" IS NULL, c."order", c.name
                ) as pick
            FROM act_participants p
            JOIN view_act a ON a.id = p.act_id
            JOIN categories c ON c.id = a.category_id
            JOIN rider r ON r.id = p.rider_id
            JOIN (SELECT DISTINCT final_id, heat_id FROM final_slots WHERE heat_id IS NOT NULL) fs
                ON fs.heat_id = c.heat_id
            WHERE a.withdrawn_at IS NULL
                AND (?1 IS NULL OR r.club_id = ?1)
                AND (?2 IS NULL OR p.rider_id = ?2)
                AND (?3 IS NULL OR fs.final_id = ?3)
        )
        WHERE pick = 1
        "#,
        club_id,
        rider_id,
        final_id
    )
    .fetch_all(conn)
    .await?
    .into_iter()
    .map(|row| {
        (
            row.final_id,
            HeatRide {
                rider_id: row.rider_id,
                heat_id: row.heat_id,
                category: row.category,
                replacement: row.replacement,
            },
        )
    })
    .collect())
}

/// How `rider_id` could ride in the final `final_id` (#408): they ride in a
/// heat feeding it.
pub async fn final_ride_conflict(
    conn: &mut sqlx::SqliteConnection,
    rider_id: RiderId,
    final_id: FinalId,
) -> sqlx::Result<Option<RideConflict>> {
    Ok(final_rides(conn, None, Some(rider_id), Some(final_id))
        .await?
        .into_iter()
        .next()
        .map(|(_, ride)| RideConflict {
            category: ride.category,
            replacement: ride.replacement,
        }))
}

/// Refuses (German message) to register the judge for the unit when they are
/// linked to a rider who rides in it (#405): for the Jury lead moving or
/// resolving a registration. Unlinked judges pass.
pub async fn ensure_no_ride_conflict(
    conn: &mut sqlx::SqliteConnection,
    judge_id: JudgeId,
    kind: JuryUnitKind,
    unit_id: JuryUnitId,
) -> Result<(), HttpError> {
    let judge = sqlx::query!(
        r#"
        SELECT rider_id as "rider_id: RiderId", firstname as "firstname!: String",
            lastname as "lastname!: String"
        FROM view_judge WHERE id = ?
        "#,
        judge_id
    )
    .fetch_optional(&mut *conn)
    .await?;
    let Some((judge, rider_id)) = judge.and_then(|j| j.rider_id.map(|r| (j, r))) else {
        return Ok(());
    };
    match unit_ride_conflict(conn, rider_id, kind, unit_id).await? {
        Some(conflict) => Err(HttpError::ErrorMessages(ride_conflict_message(
            &format!("{} {}", judge.firstname, judge.lastname),
            &conflict,
            kind,
        ))),
        None => Ok(()),
    }
}

/// How the rider rides (a heat) or could ride (a final) in the unit.
async fn unit_ride_conflict(
    conn: &mut sqlx::SqliteConnection,
    rider_id: RiderId,
    kind: JuryUnitKind,
    unit_id: JuryUnitId,
) -> sqlx::Result<Option<RideConflict>> {
    match kind {
        JuryUnitKind::Heat => ride_conflict(conn, rider_id, HeatId(unit_id.0)).await,
        JuryUnitKind::Final => final_ride_conflict(conn, rider_id, FinalId(unit_id.0)).await,
    }
}

/// The refusal for a new registration of a rider who rides in the heat or
/// could ride in the final (German).
pub fn ride_conflict_message(name: &str, conflict: &RideConflict, kind: JuryUnitKind) -> String {
    let (verb, unit) = match kind {
        JuryUnitKind::Heat => ("fährt", "diesen Vorlauf"),
        JuryUnitKind::Final => ("kann fahren", "dieses Finale"),
    };
    format!(
        "{name} {verb} in {}{} und kann deshalb nicht für {unit} gemeldet werden.",
        conflict.category,
        if conflict.replacement {
            " als Ersatzfahrer"
        } else {
            ""
        }
    )
}

/// The refusal for a unit that takes no registrations (D6, German message).
pub fn not_registrable() -> HttpError {
    HttpError::ErrorMessages(
        "Für diesen Vorlauf oder dieses Finale kann niemand mehr gemeldet werden. Bitte einen anderen wählen."
            .to_string(),
    )
}

/// Refuses (409, German message) to delete the heat or final `id` while
/// judges are registered or assigned to its jury unit (D4).
pub async fn ensure_unit_unused(
    conn: &mut sqlx::SqliteConnection,
    kind: JuryUnitKind,
    id: JuryUnitId,
) -> Result<(), HttpError> {
    let used = sqlx::query_scalar!(
        r#"
        SELECT (
            (SELECT COUNT(*) FROM judge_registration r JOIN view_jury_unit u ON u.id = r.unit_id
                WHERE u.kind = ?1 AND u.id = ?2)
            + (SELECT COUNT(*) FROM jury_assignments a JOIN view_jury_unit u ON u.id = a.unit_id
                WHERE u.kind = ?1 AND u.id = ?2)
        ) as "count!: i64"
        "#,
        kind,
        id
    )
    .fetch_one(conn)
    .await?;
    if used > 0 {
        return Err(HttpError::Conflict(
            "Für die Jury dieser Vorlaufklasse oder dieses Finales sind JurorInnen gemeldet oder eingeteilt. Erst das ändern, dann löschen."
                .to_string(),
        ));
    }
    Ok(())
}

pub(crate) use crate::people::is_unique_violation;

/// What a judge does in a jury unit.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    serde::Serialize,
    serde::Deserialize,
    sqlx::Type,
    utoipa::ToSchema,
)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "TEXT", rename_all = "snake_case")]
pub enum JudgeTask {
    /// Technik.
    Technical,
    /// Performance (Präsentation).
    Performance,
    /// Abstiege: counting dismounts, also open to untrained people.
    Dismounts,
}

/// A judge's task in a jury unit, as a club registers it.
#[derive(
    Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize, utoipa::ToSchema,
)]
pub struct JudgeRegistration {
    pub unit_kind: JuryUnitKind,
    /// The heat's or the final's id.
    pub unit_id: JuryUnitId,
    pub task: JudgeTask,
}

/// A registration as listed: with whether the jury lead has to move it.
#[derive(Debug, Clone, serde::Serialize, utoipa::ToSchema)]
pub struct ListedRegistration {
    pub unit_kind: JuryUnitKind,
    pub unit_id: JuryUnitId,
    pub task: JudgeTask,
    /// Its unit takes no registrations (a skipped Vorlauf, or switched off):
    /// it still counts, but the jury lead should move it (D7).
    pub flagged: bool,
    /// The judge is linked to a rider who rides in this heat (#405): it
    /// still counts, but the jury lead should move it. Computed on every
    /// listing, so it comes and goes with the acts and categories.
    pub conflict: Option<RideConflict>,
}

/// A registration of a migrated jury category that matched no heat or final
/// (JURY-5), for the jury lead to move to one. It counts for nothing meanwhile.
#[derive(Debug, Clone, serde::Serialize, utoipa::ToSchema)]
pub struct UnmappedRegistration {
    pub id: i64,
    /// The name of the old jury category.
    pub old_unit: String,
    pub task: JudgeTask,
}

/// A club's judge with what they registered for.
#[derive(Debug, Clone, serde::Serialize, utoipa::ToSchema)]
pub struct ClubJudge {
    pub id: JudgeId,
    pub club_id: ClubId,
    pub club_name: String,
    /// The rider this judge was created from: their name and birthdate are
    /// the rider's, live. `None` for a judge typed by hand.
    pub rider_id: Option<RiderId>,
    pub firstname: String,
    pub lastname: String,
    #[serde(with = "time::serde::iso8601")]
    pub birthdate: OffsetDateTime,
    pub is_trained: bool,
    pub max_deployments: Option<i64>,
    pub note: Option<String>,
    pub registrations: Vec<ListedRegistration>,
    pub unmapped_registrations: Vec<UnmappedRegistration>,
    /// What the jury units they registered for are worth (each once).
    pub registered_deployments: i64,
    /// What of it counts for the club: see [`counted_deployments`].
    pub counted_deployments: i64,
}

/// What clubs set for a judge.
#[derive(Debug, Clone, serde::Deserialize, utoipa::ToSchema)]
pub struct JudgeFields {
    /// Name and birthdate are required for a judge typed by hand, and
    /// ignored for a linked judge (the rider's count).
    #[serde(default)]
    pub firstname: Option<String>,
    #[serde(default)]
    pub lastname: Option<String>,
    #[serde(default, with = "time::serde::iso8601::option")]
    pub birthdate: Option<OffsetDateTime>,
    pub is_trained: bool,
    #[serde(default)]
    pub max_deployments: Option<i64>,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub registrations: Vec<JudgeRegistration>,
}

/// Age in whole years on `day`.
///
/// ```
/// use einrad_server::jury::age_on;
/// use time::macros::date;
///
/// assert_eq!(age_on(date!(2012 - 06 - 05), date!(2027 - 06 - 05)), 15);
/// assert_eq!(age_on(date!(2012 - 06 - 06), date!(2027 - 06 - 05)), 14);
/// assert_eq!(age_on(date!(2008 - 02 - 29), date!(2027 - 02 - 28)), 18);
/// ```
pub fn age_on(birthday: Date, day: Date) -> i64 {
    let mut age = i64::from(day.year() - birthday.year());
    if (day.month() as u8, day.day()) < (birthday.month() as u8, birthday.day()) {
        age -= 1;
    }
    age
}

/// Names end up in CSV exports, so they must not start like a formula.
fn is_safe_name(name: &str) -> bool {
    !name.is_empty() && !name.starts_with(['=', '+', '-', '@'])
}

/// The name and birthdate the jury rules run on: the rider's for a linked
/// judge, the typed ones otherwise.
#[derive(Debug, Clone)]
pub struct ResolvedIdentity {
    pub firstname: String,
    pub lastname: String,
    pub birthdate: OffsetDateTime,
}

fn already_linked(firstname: &str, lastname: &str) -> HttpError {
    HttpError::ErrorMessages(format!(
        "{firstname} {lastname} ist bereits als JurorIn gemeldet."
    ))
}

/// The rider a judge is linked to, or `None` for a judge typed by hand (or an
/// unknown judge).
pub async fn linked_rider(
    conn: &mut sqlx::SqliteConnection,
    judge_id: JudgeId,
) -> Result<Option<RiderId>, HttpError> {
    Ok(sqlx::query_scalar!(
        r#"SELECT rider_id as "rider_id: RiderId" FROM judge WHERE id = ?"#,
        judge_id
    )
    .fetch_optional(&mut *conn)
    .await?
    .flatten())
}

/// The name and birthdate of a judge of `club_id`: the rider's when
/// `rider_id` is given, else the ones typed in `fields`. A rider must belong
/// to the club and must not be linked to another judge than `judge_id` (the
/// one being edited); an unknown rider is a 404. The messages are German.
pub async fn resolve_identity(
    conn: &mut sqlx::SqliteConnection,
    judge_id: Option<JudgeId>,
    club_id: ClubId,
    rider_id: Option<RiderId>,
    fields: &JudgeFields,
) -> Result<ResolvedIdentity, HttpError> {
    let Some(rider_id) = rider_id else {
        let mut firstname = fields.firstname.clone().unwrap_or_default();
        let mut lastname = fields.lastname.clone().unwrap_or_default();
        people::trim_name(&mut firstname);
        people::trim_name(&mut lastname);
        if !is_safe_name(&firstname) || !is_safe_name(&lastname) {
            return Err(HttpError::ErrorMessages(
                "Bitte Vor- und Nachnamen angeben (nicht mit =, +, - oder @ beginnend)."
                    .to_string(),
            ));
        }
        let birthdate = fields.birthdate.ok_or_else(|| {
            HttpError::ErrorMessages("Bitte das Geburtsdatum angeben.".to_string())
        })?;
        return Ok(ResolvedIdentity {
            firstname,
            lastname,
            birthdate,
        });
    };
    let rider = sqlx::query!(
        r#"
        SELECT
            club_id as "club_id!: ClubId",
            firstname as "firstname!",
            lastname as "lastname!",
            birthdate as "birthdate!: OffsetDateTime"
        FROM rider WHERE id = ?
        "#,
        rider_id
    )
    .fetch_optional(&mut *conn)
    .await?
    .ok_or(HttpError::StatusCode(StatusCode::NOT_FOUND))?;
    if rider.club_id != club_id {
        return Err(HttpError::ErrorMessages(
            "Nur FahrerInnen des eigenen Vereins können als JurorIn gemeldet werden.".to_string(),
        ));
    }
    let taken = sqlx::query_scalar!(
        r#"SELECT COUNT(*) as "count!: i64" FROM judge WHERE rider_id = ? AND id IS NOT ?"#,
        rider_id,
        judge_id
    )
    .fetch_one(&mut *conn)
    .await?;
    if taken > 0 {
        return Err(already_linked(&rider.firstname, &rider.lastname));
    }
    Ok(ResolvedIdentity {
        firstname: rider.firstname,
        lastname: rider.lastname,
        birthdate: rider.birthdate,
    })
}

impl JudgeFields {
    /// Trims the note, removes duplicate registrations and checks the rules
    /// of the Jury-Konzept: trained judges are at least `min_age` on the first
    /// competition day (by the `identity`'s birthdate); untrained people only
    /// count dismounts. The message is German.
    pub fn normalize(
        mut self,
        competition: Option<&Competition>,
        identity: &ResolvedIdentity,
    ) -> Result<Self, String> {
        self.note = self
            .note
            .map(|note| note.trim().to_string())
            .filter(|note| !note.is_empty());
        if self.max_deployments.is_some_and(|max| max < 1) {
            return Err("Die maximalen Einsätze müssen mindestens 1 sein.".to_string());
        }
        let mut seen = std::collections::HashSet::new();
        self.registrations.retain(|r| seen.insert(r.clone()));
        if !self.is_trained
            && self
                .registrations
                .iter()
                .any(|r| r.task != JudgeTask::Dismounts)
        {
            return Err(
                "Nicht geschulte Personen können nur als AbstiegszählerIn gemeldet werden."
                    .to_string(),
            );
        }
        if self.is_trained
            && let Some(competition) = competition
            && let Some(rules) = &competition.jury
        {
            let age = age_on(identity.birthdate.date(), competition.start_date);
            if age < rules.min_age {
                return Err(format!(
                    "Geschulte JurorInnen müssen am ersten Wettkampftag mindestens {} Jahre alt sein.",
                    rules.min_age
                ));
            }
        }
        Ok(self)
    }
}

/// Loads the club of a judge and checks that the user may manage it (see
/// [`ensure_club_access`]). Fails with 404 for an unknown judge.
pub async fn ensure_judge_access(
    conn: &mut sqlx::SqliteConnection,
    auth: &Auth,
    judge_id: JudgeId,
) -> Result<ClubId, HttpError> {
    let club_id = sqlx::query_scalar!(
        r#"SELECT club_id as "club_id!: ClubId" FROM judge WHERE id = ?"#,
        judge_id
    )
    .fetch_optional(&mut *conn)
    .await?
    .ok_or(HttpError::StatusCode(StatusCode::NOT_FOUND))?;
    ensure_club_access(conn, auth, club_id).await?;
    Ok(club_id)
}

/// Writes a judge's fields and replaces their registrations; an untrained
/// judge also loses their Technik and Performance assignments. Unknown jury
/// units, new registrations for a unit that takes none (D6; the judge's
/// existing ones may stay) and duplicate names are refused with a German
/// message. `identity` comes from [`resolve_identity`] for the same
/// `rider_id`: a linked judge stores no name or birthdate of their own, their
/// rider's count (the names of a linked judge are only checked when the link
/// is made).
pub async fn save_judge(
    conn: &mut sqlx::SqliteConnection,
    judge_id: JudgeId,
    club_id: ClubId,
    rider_id: Option<RiderId>,
    identity: &ResolvedIdentity,
    fields: &JudgeFields,
) -> Result<(), HttpError> {
    if rider_id.is_none() || linked_rider(conn, judge_id).await? != rider_id {
        people::ensure_name_is_free(
            conn,
            Person::Judge,
            club_id,
            &identity.firstname,
            &identity.lastname,
            Some(judge_id.0),
        )
        .await?;
    }
    let (firstname, lastname, birthdate) = match rider_id {
        Some(_) => (None, None, None),
        None => (
            Some(&identity.firstname),
            Some(&identity.lastname),
            Some(identity.birthdate),
        ),
    };
    let result = sqlx::query!(
        r#"
        INSERT INTO judge (
            id, club_id, rider_id, firstname, lastname, birthdate, is_trained, max_deployments, note
        ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
        -- rider_id is left out on purpose: the link never changes on edit.
        ON CONFLICT (id) DO UPDATE SET
            firstname = excluded.firstname,
            lastname = excluded.lastname,
            birthdate = excluded.birthdate,
            is_trained = excluded.is_trained,
            max_deployments = excluded.max_deployments,
            note = excluded.note
        "#,
        judge_id,
        club_id,
        rider_id,
        firstname,
        lastname,
        birthdate,
        fields.is_trained,
        fields.max_deployments,
        fields.note,
    )
    .execute(&mut *conn)
    .await;
    if let Err(e) = result {
        return Err(if rider_id.is_some() && people::is_unique_violation(&e) {
            already_linked(&identity.firstname, &identity.lastname)
        } else {
            people::map_duplicate(e, &identity.firstname, &identity.lastname)
        });
    }
    let existing: std::collections::HashSet<(JuryUnitKind, JuryUnitId, JudgeTask)> = sqlx::query!(
        r#"
        SELECT
            CASE WHEN heat_id IS NULL THEN 'final' ELSE 'heat' END as "kind!: JuryUnitKind",
            unit_id as "unit_id!: JuryUnitId",
            task as "task!: JudgeTask"
        FROM judge_registration WHERE judge_id = ?
        "#,
        judge_id
    )
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .map(|row| (row.kind, row.unit_id, row.task))
    .collect();
    sqlx::query!(
        "DELETE FROM judge_registration WHERE judge_id = ?",
        judge_id
    )
    .execute(&mut *conn)
    .await?;
    if !fields.is_trained {
        // Untrained people only count dismounts, also in the Juryplan.
        sqlx::query!(
            "DELETE FROM jury_assignments WHERE judge_id = ? AND task != 'dismounts'",
            judge_id
        )
        .execute(&mut *conn)
        .await?;
    }
    for registration in &fields.registrations {
        let registrable =
            unit_is_registrable(conn, registration.unit_kind, registration.unit_id).await?;
        match registrable {
            None => {
                return Err(HttpError::ErrorMessages(
                    "Eine gewählte Vorlaufklasse oder ein gewähltes Finale gibt es nicht mehr. Bitte neu laden."
                        .to_string(),
                ));
            }
            // Only what the judge already has there may stay, per task.
            Some(false)
                if !existing.contains(&(
                    registration.unit_kind,
                    registration.unit_id,
                    registration.task,
                )) =>
            {
                return Err(not_registrable());
            }
            Some(_) => {}
        }
        // A rider can't judge the Vorlauf they ride in (#405) or a final they
        // could ride in (#408). Only new registrations: what the judge
        // already has stays, like for a closed unit.
        if let Some(rider_id) = rider_id
            && !existing.contains(&(
                registration.unit_kind,
                registration.unit_id,
                registration.task,
            ))
            && let Some(conflict) =
                unit_ride_conflict(conn, rider_id, registration.unit_kind, registration.unit_id)
                    .await?
        {
            return Err(HttpError::ErrorMessages(ride_conflict_message(
                &format!("{} {}", identity.firstname, identity.lastname),
                &conflict,
                registration.unit_kind,
            )));
        }
        let (heat_id, final_id) = unit_columns(registration.unit_kind, registration.unit_id);
        sqlx::query!(
            "INSERT INTO judge_registration (judge_id, heat_id, final_id, task) VALUES (?, ?, ?, ?)",
            judge_id,
            heat_id,
            final_id,
            registration.task,
        )
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

/// The `heat_id` and `final_id` columns for a unit: exactly one is set.
pub fn unit_columns(kind: JuryUnitKind, id: JuryUnitId) -> (Option<HeatId>, Option<FinalId>) {
    match kind {
        JuryUnitKind::Heat => (Some(HeatId(id.0)), None),
        JuryUnitKind::Final => (None, Some(FinalId(id.0))),
    }
}

/// Loads judges with their registrations: of one club, or of all clubs.
pub async fn list_judges(
    conn: &mut sqlx::SqliteConnection,
    club_id: Option<ClubId>,
) -> sqlx::Result<Vec<ClubJudge>> {
    let rides: std::collections::HashMap<(RiderId, HeatId), RideConflict> =
        heat_rides(conn, club_id, None, None)
            .await?
            .into_iter()
            .map(|ride| {
                (
                    (ride.rider_id, ride.heat_id),
                    RideConflict {
                        category: ride.category,
                        replacement: ride.replacement,
                    },
                )
            })
            .collect();
    let mut registrations: std::collections::HashMap<JudgeId, Vec<ListedRegistration>> =
        std::collections::HashMap::new();
    for row in sqlx::query!(
        r#"
        SELECT
            judge_registration.judge_id as "judge_id!: JudgeId",
            judge_registration.unit_id as "unit_id!: JuryUnitId",
            view_jury_unit.kind as "unit_kind!: JuryUnitKind",
            judge_registration.task as "task!: JudgeTask",
            judge.rider_id as "rider_id: RiderId",
            NOT view_jury_unit.registrable as "flagged!: bool"
        FROM judge_registration
        JOIN judge ON judge.id = judge_registration.judge_id
        JOIN view_jury_unit ON view_jury_unit.id = judge_registration.unit_id
        WHERE ?1 IS NULL OR judge.club_id = ?1
        ORDER BY view_jury_unit.kind DESC, view_jury_unit.name, judge_registration.task
        "#,
        club_id
    )
    .fetch_all(&mut *conn)
    .await?
    {
        let conflict = match (row.unit_kind, row.rider_id) {
            (JuryUnitKind::Heat, Some(rider_id)) => {
                rides.get(&(rider_id, HeatId(row.unit_id.0))).cloned()
            }
            _ => None,
        };
        registrations
            .entry(row.judge_id)
            .or_default()
            .push(ListedRegistration {
                unit_kind: row.unit_kind,
                unit_id: row.unit_id,
                task: row.task,
                flagged: row.flagged,
                conflict,
            });
    }
    let mut unmapped: std::collections::HashMap<JudgeId, Vec<UnmappedRegistration>> =
        std::collections::HashMap::new();
    for row in sqlx::query!(
        r#"
        SELECT
            judge_registration_unmapped.id as "id!: i64",
            judge_registration_unmapped.judge_id as "judge_id!: JudgeId",
            judge_registration_unmapped.old_unit as "old_unit!",
            judge_registration_unmapped.task as "task!: JudgeTask"
        FROM judge_registration_unmapped
        JOIN judge ON judge.id = judge_registration_unmapped.judge_id
        WHERE ?1 IS NULL OR judge.club_id = ?1
        ORDER BY judge_registration_unmapped.id
        "#,
        club_id
    )
    .fetch_all(&mut *conn)
    .await?
    {
        unmapped
            .entry(row.judge_id)
            .or_default()
            .push(UnmappedRegistration {
                id: row.id,
                old_unit: row.old_unit,
                task: row.task,
            });
    }
    let judges = sqlx::query!(
        r#"
        SELECT
            judge.id as "id!: JudgeId",
            judge.club_id as "club_id!: ClubId",
            clubs.name as club_name,
            judge.rider_id as "rider_id: RiderId",
            judge.firstname as "firstname!: String",
            judge.lastname as "lastname!: String",
            judge.birthdate as "birthdate!: OffsetDateTime",
            judge.is_trained,
            judge.max_deployments,
            judge.note,
            (
                SELECT COALESCE(SUM(c.deployments), 0) FROM view_jury_unit c
                WHERE c.id IN (
                    SELECT unit_id FROM judge_registration
                    WHERE judge_id = judge.id
                )
            ) as "registered_deployments!: i64",
            (
                SELECT COALESCE(SUM(c.deployments), 0) FROM view_jury_unit c
                WHERE c.id IN (
                    SELECT unit_id FROM judge_registration
                    WHERE judge_id = judge.id AND task != 'dismounts'
                )
            ) as "countable_deployments!: i64"
        FROM view_judge judge
        JOIN clubs ON clubs.id = judge.club_id
        WHERE ?1 IS NULL OR judge.club_id = ?1
        ORDER BY clubs.name, judge.lastname, judge.firstname
        "#,
        club_id
    )
    .fetch_all(&mut *conn)
    .await?;
    Ok(judges
        .into_iter()
        .map(|row| ClubJudge {
            registrations: registrations.remove(&row.id).unwrap_or_default(),
            unmapped_registrations: unmapped.remove(&row.id).unwrap_or_default(),
            id: row.id,
            club_id: row.club_id,
            club_name: row.club_name,
            rider_id: row.rider_id,
            firstname: row.firstname,
            lastname: row.lastname,
            birthdate: row.birthdate,
            is_trained: row.is_trained,
            max_deployments: row.max_deployments,
            note: row.note,
            registered_deployments: row.registered_deployments,
            counted_deployments: counted_deployments(
                row.is_trained,
                row.countable_deployments,
                row.max_deployments,
            ),
        })
        .collect())
}

/// The deployments a judge counts for their club: jury units with a
/// technical or performance registration, at most their maximum; untrained
/// people count none.
///
/// ```
/// use einrad_server::jury::counted_deployments;
///
/// assert_eq!(counted_deployments(true, 6, None), 6);
/// assert_eq!(counted_deployments(true, 6, Some(2)), 2);
/// assert_eq!(counted_deployments(false, 6, None), 0);
/// ```
pub fn counted_deployments(is_trained: bool, registered: i64, max: Option<i64>) -> i64 {
    if !is_trained {
        return 0;
    }
    max.map_or(registered, |max| registered.min(max))
}

/// Jury deployments (Einsätze) a club must provide: `per_two_acts` for every
/// started two Küren (Jury-Konzept, Tabelle 1).
///
/// ```
/// use einrad_server::jury::required_deployments;
///
/// assert_eq!(required_deployments(0, 4), 0);
/// assert_eq!(required_deployments(1, 4), 4);
/// assert_eq!(required_deployments(2, 4), 4);
/// assert_eq!(required_deployments(3, 4), 8);
/// assert_eq!(required_deployments(32, 4), 64);
/// ```
pub fn required_deployments(acts: i64, per_two_acts: i64) -> i64 {
    (acts + 1) / 2 * per_two_acts
}

/// A club's jury obligation.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, utoipa::ToSchema)]
pub struct JuryObligation {
    /// Küren that count: those charged a start fee, for the owner club.
    pub acts: i64,
    pub required: i64,
    /// What the club's trained judges registered for as technical or
    /// performance judges.
    pub registered: i64,
    /// What an admin credits instead, e.g. after a late cancellation.
    pub credited_override: Option<i64>,
    /// `credited_override`, or `registered` without one.
    pub credited: i64,
    pub missing: i64,
    /// For the missing deployments, in €.
    pub fee: f64,
}

/// The jury obligation of every club, or only of `club_id`.
///
/// An act counts when it starts: it has a category, it's a
/// group with regular riders (also an incomplete one), or it was withdrawn
/// without the fee being waived. Fee waivers of starting acts, riders and
/// clubs don't lower it. It counts for its owner club: the
/// group's creator, or the club of a single's or pair's riders. A trained
/// judge counts the deployments of every jury unit they registered for
/// as a technical or performance judge (once per unit), at most
/// `max_deployments`. Dismount-only registrations do not count.
pub async fn obligations(
    conn: &mut sqlx::SqliteConnection,
    rules: &JuryRules,
    club_id: Option<ClubId>,
) -> sqlx::Result<std::collections::HashMap<ClubId, JuryObligation>> {
    let clubs = sqlx::query!(
        r#"
        SELECT
            clubs.id as "id!: ClubId",
            clubs.jury_deployments_override,
            (
                SELECT COUNT(*) FROM view_act AS a
                WHERE NOT (a.withdrawn_at IS NOT NULL AND a.fee_waiver IS NOT NULL)
                    AND (
                        a.category IS NOT NULL
                        OR a.withdrawn_at IS NOT NULL
                        -- Incomplete groups pay start fees, too.
                        OR (a.act_type IN ('group_small', 'group_large') AND a.regular_count > 0)
                    )
                    AND COALESCE(
                        a.owner_club_id,
                        (
                            -- A pair across clubs (only admins link those)
                            -- counts for one of them.
                            SELECT MIN(s.club_id) FROM act_participants p
                            JOIN rider s ON s.id = p.rider_id
                            WHERE p.act_id = a.id AND NOT p.is_replacement
                        )
                    ) = clubs.id
            ) as "acts!: i64"
        FROM clubs
        WHERE ?1 IS NULL OR clubs.id = ?1
        "#,
        club_id
    )
    .fetch_all(&mut *conn)
    .await?;
    let judges = sqlx::query!(
        r#"
        SELECT
            judge.club_id as "club_id!: ClubId",
            judge.max_deployments,
            (
                SELECT COALESCE(SUM(c.deployments), 0) FROM view_jury_unit c
                WHERE c.id IN (
                    SELECT unit_id FROM judge_registration
                    WHERE judge_id = judge.id AND task != 'dismounts'
                )
            ) as "deployments!: i64"
        FROM judge
        WHERE judge.is_trained AND (?1 IS NULL OR judge.club_id = ?1)
        "#,
        club_id
    )
    .fetch_all(&mut *conn)
    .await?;
    let mut registered: std::collections::HashMap<ClubId, i64> = std::collections::HashMap::new();
    for judge in judges {
        let deployments = counted_deployments(true, judge.deployments, judge.max_deployments);
        *registered.entry(judge.club_id).or_default() += deployments;
    }
    Ok(clubs
        .into_iter()
        .map(|club| {
            let required = required_deployments(club.acts, rules.deployments_per_two_acts);
            let registered = registered.get(&club.id).copied().unwrap_or(0);
            let credited = club.jury_deployments_override.unwrap_or(registered);
            let missing = (required - credited).max(0);
            let obligation = JuryObligation {
                acts: club.acts,
                required,
                registered,
                credited_override: club.jury_deployments_override,
                credited,
                missing,
                fee: missing as f64 * rules.missing_deployment_fee,
            };
            (club.id, obligation)
        })
        .collect())
}

/// A judge's task in a Durchgang (jury session) of a jury unit of the
/// Juryplan.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, utoipa::ToSchema)]
pub struct JuryAssignment {
    pub id: JuryAssignmentId,
    pub judge_id: JudgeId,
    /// The Durchgang; its unit is `unit_id`.
    pub session_id: JurySessionId,
    pub unit_kind: JuryUnitKind,
    /// The heat's or the final's id.
    pub unit_id: JuryUnitId,
    pub task: JudgeTask,
    /// The seat number within the Durchgang and task (1-based, ADR 0020).
    pub seat: i64,
    /// A reserve seat (Ersatzplatz): `seat` counts the task's reserve seats
    /// apart from the regular ones (ADR 0029).
    pub reserve: bool,
    /// The judge is marked absent: history only, the seat is free again.
    /// Only the jury lead's plan lists such rows.
    pub absent: bool,
    /// The seat's name: T, P or A (by task), then the number, e.g. "T3";
    /// "Ersatz T1" for a reserve seat. In a Double jury a regular seat shows
    /// `seat` plus the session's offset, e.g. "T6".
    pub seat_label: String,
    /// The heat's or the final's readable name.
    pub unit_name: String,
    /// The Durchgang's category names joined by ", "; empty for an unsplit
    /// unit.
    pub session_label: String,
    /// The planned day of the Durchgang's first block; `None` while it isn't
    /// in the timeplan (or the timeplan can't be predicted).
    #[serde(with = "iso_date::option")]
    #[schema(value_type = Option<String>, format = Date)]
    pub day: Option<Date>,
    /// The title of that block (a block is named "<title> (HH:MM)").
    pub block_title: Option<String>,
    /// The planned start of that block.
    #[serde(with = "time::serde::rfc3339::option")]
    pub starts_at: Option<OffsetDateTime>,
}

/// When the Juryplan was published; `None` while only the jury lead sees it.
pub async fn plan_published_at(
    conn: &mut sqlx::SqliteConnection,
) -> sqlx::Result<Option<OffsetDateTime>> {
    Ok(sqlx::query_scalar!(
        r#"SELECT jury_plan_published_at as "published_at: OffsetDateTime" FROM competition ORDER BY start_date DESC LIMIT 1"#
    )
    .fetch_optional(conn)
    .await?
    .flatten())
}

/// The block of the timeplan that runs a Durchgang (jury session) of a unit.
pub(crate) fn session_block<'a>(
    blocks: &'a [predict_timeplan::TimeplanItem],
    unit: &JuryUnit,
    session: &jury_sessions::JurySession,
) -> Option<&'a predict_timeplan::TimeplanItem> {
    session_position(blocks, unit.kind, unit.id, session).map(|position| &blocks[position])
}

fn session_position(
    blocks: &[predict_timeplan::TimeplanItem],
    kind: JuryUnitKind,
    unit: JuryUnitId,
    session: &jury_sessions::JurySession,
) -> Option<usize> {
    match kind {
        JuryUnitKind::Heat => category_block(blocks, &|category| {
            session.categories.iter().any(|c| c.id == category)
        }),
        JuryUnitKind::Final => final_block(blocks, unit.as_final()),
    }
}

/// The Juryplan: one entry per assignment (so per seat) of all judges or of a
/// club's, with the Durchgang's label, day, block and time, sorted by time
/// (entries without one last), then unit, Durchgang, task, regular before
/// reserve seats, and seat. Absent assignments are only listed with
/// `include_absent` (the jury lead's view); the published plan leaves them
/// out. A
/// Durchgang's block is the first one running its categories (a final's: its
/// starts), as the timeplan predicts it.
pub async fn plan_assignments(
    db: &sqlx::SqlitePool,
    club: Option<ClubId>,
    include_absent: bool,
) -> Result<Vec<JuryAssignment>, HttpError> {
    let rows = sqlx::query!(
        r#"
        SELECT
            jury_assignments.id as "id!: JuryAssignmentId",
            jury_assignments.session_id as "session_id!: JurySessionId",
            jury_assignments.judge_id as "judge_id!: JudgeId",
            view_jury_unit.kind as "unit_kind!: JuryUnitKind",
            jury_assignments.unit_id as "unit_id!: JuryUnitId",
            jury_assignments.task as "task!: JudgeTask",
            jury_assignments.seat as "seat!: i64",
            jury_assignments.reserve as "reserve!: bool",
            jury_assignments.absent as "absent!: bool"
        FROM jury_assignments
        JOIN view_judge judge ON judge.id = jury_assignments.judge_id
        JOIN view_jury_unit ON view_jury_unit.id = jury_assignments.unit_id
        WHERE (?1 IS NULL OR judge.club_id = ?1) AND (?2 OR NOT jury_assignments.absent)
        "#,
        club,
        include_absent
    )
    .fetch_all(db)
    .await?;
    if rows.is_empty() {
        return Ok(vec![]);
    }
    let blocks = predicted_blocks(db).await;
    let units = list_units_in(db, &blocks).await?;
    let mut entries: Vec<(usize, JuryAssignment)> = rows
        .into_iter()
        .map(|row| {
            let unit = units.iter().find(|u| u.id == row.unit_id);
            let session = unit.and_then(|u| u.sessions.iter().find(|s| s.id == row.session_id));
            let block = unit
                .zip(session)
                .and_then(|(unit, session)| session_block(&blocks, unit, session));
            let title = block.and_then(|item| match &item.timeplan_entry {
                TimeplanEntry::Acts { description, .. } => Some(description.clone()),
                _ => None,
            });
            let session_label = match (unit, session) {
                (Some(unit), Some(session)) if unit.sessions.len() > 1 => session
                    .categories
                    .iter()
                    .map(|c| c.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", "),
                _ => String::new(),
            };
            (
                session.map_or(0, |s| s.number as usize),
                JuryAssignment {
                    id: row.id,
                    judge_id: row.judge_id,
                    session_id: row.session_id,
                    unit_kind: row.unit_kind,
                    unit_id: row.unit_id,
                    task: row.task,
                    seat: row.seat,
                    reserve: row.reserve,
                    absent: row.absent,
                    seat_label: jury_sessions::seat_name(
                        row.task,
                        row.seat
                            + session
                                .and_then(|s| s.double_jury)
                                .filter(|_| !row.reserve)
                                .map_or(0, |link| link.offset(row.task)),
                        row.reserve,
                    ),
                    unit_name: unit.map(|u| u.name.clone()).unwrap_or_default(),
                    session_label,
                    day: block.map(|item| item.planned_start.date()),
                    block_title: title,
                    starts_at: block.map(|item| item.planned_start),
                },
            )
        })
        .collect();
    entries.sort_by(|(a_number, a), (b_number, b)| {
        let key = |number: &usize, a: &JuryAssignment| {
            (
                a.starts_at.is_none(),
                a.starts_at,
                a.unit_name.clone(),
                *number,
                a.task as u8,
                a.reserve,
                a.seat,
                a.id,
            )
        };
        key(a_number, a).cmp(&key(b_number, b))
    });
    Ok(entries.into_iter().map(|(_, a)| a).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::ActId;
    use predict_timeplan::{TimeplanAct, TimeplanItem, TimeplanItemStatus};
    use time::macros::datetime;

    fn act(category_id: CategoryId) -> TimeplanSlot {
        start(category_id, None)
    }

    /// An act in its Vorlauf, or directly in the final `final_id`.
    fn start(category_id: CategoryId, final_id: Option<FinalId>) -> TimeplanSlot {
        let at = datetime!(2027-05-08 10:00 UTC);
        TimeplanSlot::Act(TimeplanAct {
            status: TimeplanItemStatus::Planned,
            id: ActId::new(),
            rerun: None,
            name: "Max Müller".into(),
            start_number: None,
            final_id,
            category_id,
            category: String::new(),
            category_description: String::new(),
            min_age: None,
            under_age: None,
            act_duration_seconds: 0,
            judge_duration_seconds: 0,
            started_at: None,
            ended_at: None,
            music_started_at: None,
            act_format: crate::act_format::ActFormat::Live,
            hall_video: crate::timeplan::HallVideo::Missing,
            video_version: None,
            predicted_start: at,
            predicted_end: at,
            planned_start: at,
            planned_end: at,
        })
    }

    fn block(
        home: Option<CategoryId>,
        final_id: Option<FinalId>,
        preliminary_skipped: bool,
        slots: Vec<TimeplanSlot>,
    ) -> TimeplanItem {
        let at = datetime!(2027-05-08 10:00 UTC);
        TimeplanItem {
            id: 0,
            status: TimeplanItemStatus::Planned,
            predicted_start: at,
            predicted_end: at,
            planned_start: at,
            planned_end: at,
            planned_duration: 0,
            started_at: None,
            ended_at: None,
            timeplan_entry: TimeplanEntry::Acts {
                name: String::new(),
                description: String::new(),
                merged_into: None,
                home_category_id: home,
                home_category: None,
                final_id,
                final_name: None,
                categories: vec![],
                duration_seconds: 0,
                einfahrzeit_seconds: 0,
                warmup_seconds: 0,
                manually_ordered: false,
                preliminary_skipped,
                slots,
            },
        }
    }

    #[test]
    fn a_category_without_acts_runs_in_its_home_block() {
        let (a, b) = (CategoryId::new(), CategoryId::new());
        let blocks = [
            block(Some(a), None, false, vec![]),
            block(Some(b), None, false, vec![]),
        ];
        assert_eq!(category_block(&blocks, &|id| id == b), Some(1));
    }

    #[test]
    fn a_category_runs_where_its_first_act_is() {
        let (a, b) = (CategoryId::new(), CategoryId::new());
        let blocks = [
            block(Some(a), None, false, vec![act(a)]),
            block(Some(b), None, false, vec![act(b), act(a)]),
            block(Some(a), None, false, vec![act(a)]),
        ];
        assert_eq!(category_block(&blocks, &|id| id == b), Some(1));
        assert_eq!(category_block(&blocks, &|id| id == a), Some(0));
    }

    #[test]
    fn direct_acts_count_for_their_final_not_their_category() {
        let (a, b, f) = (CategoryId::new(), CategoryId::new(), FinalId::new());
        let blocks = [
            block(Some(b), None, false, vec![act(b), start(a, Some(f))]),
            block(None, Some(f), false, vec![act(a)]),
        ];
        assert_eq!(category_block(&blocks, &|id| id == a), Some(1));
        assert_eq!(final_block(&blocks, f), Some(0));
        // Without starts it keeps the place of its own block.
        let empty = [
            block(Some(b), None, false, vec![act(b)]),
            block(None, Some(f), false, vec![]),
        ];
        assert_eq!(final_block(&empty, f), Some(1));
    }

    #[test]
    fn a_skipped_category_has_no_block() {
        let a = CategoryId::new();
        let skipped_only = [block(Some(a), None, true, vec![])];
        assert_eq!(category_block(&skipped_only, &|id| id == a), None);
    }
}
