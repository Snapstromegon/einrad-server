//! Demo data for development and tests.
//!
//! A demo file (see `demo-data.toml`) describes a complete event: the
//! competition, categories and timeplan in the same format as the competition
//! file, plus users, clubs, riders, groups and act details. [`DemoData::apply`]
//! writes it into an empty, migrated database; the `seed_demo` binary
//! recreates the database before doing so.

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
};

use crate::ids::{
    ActId, BookingId, ClubId, DoubleJuryId, FinalSlotId, HeatId, JudgeId, JuryUnitId, RiderId,
};
use password_auth::generate_hash;
use serde::Deserialize;
use time::{Date, OffsetDateTime, UtcOffset};
use tracing::{info, warn};
use uuid::Uuid;

use crate::{
    act_type::ActType,
    config::{
        CategoryConfig, CompetitionConfig, CompetitionFile, FinalConfig, HeatConfig,
        InfoBoardStateConfig, TimeplanEntryConfig, toml_date, toml_date_option,
        toml_datetime_option,
    },
    email_verification::EmailVerification,
    gender::Gender,
    groups,
    rider_registration::{self, Pair, PartnerClubs},
    seed,
};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DemoData {
    pub competition: CompetitionConfig,
    #[serde(default)]
    pub categories: Vec<CategoryConfig>,
    #[serde(default)]
    pub heats: Vec<HeatConfig>,
    #[serde(default)]
    pub finals: Vec<FinalConfig>,
    #[serde(default)]
    pub info_board_states: Vec<InfoBoardStateConfig>,
    #[serde(default)]
    pub timeplan: Vec<DemoTimeplanEntry>,
    #[serde(default)]
    pub users: Vec<DemoUser>,
    #[serde(default)]
    pub clubs: Vec<DemoClub>,
    #[serde(default)]
    pub groups: Vec<DemoGroup>,
    #[serde(default)]
    pub acts: Vec<DemoAct>,
    #[serde(default)]
    pub double_juries: Vec<DemoDoubleJury>,
    #[serde(default)]
    pub representative_groups: Vec<DemoRepresentativeGroup>,
    /// Directory that relative `song_source` paths are resolved against.
    #[serde(skip)]
    pub base_dir: PathBuf,
}

/// A timeplan entry as in the config, plus its live state.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DemoTimeplanEntry {
    pub category: Option<String>,
    #[serde(rename = "final")]
    pub final_name: Option<String>,
    pub label: Option<String>,
    pub duration_minutes: Option<f64>,
    pub info_board_state: Option<String>,
    #[serde(default)]
    pub internal: bool,
    #[serde(default, deserialize_with = "toml_datetime_option")]
    pub earliest_start: Option<OffsetDateTime>,
    #[serde(default, deserialize_with = "toml_datetime_option")]
    pub started_at: Option<OffsetDateTime>,
    #[serde(default, deserialize_with = "toml_datetime_option")]
    pub ended_at: Option<OffsetDateTime>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DemoUser {
    pub name: String,
    pub email: String,
    pub password: String,
    #[serde(default, deserialize_with = "demo_roles")]
    pub roles: Vec<crate::roles::Role>,
    #[serde(default = "crate::utils::default_true")]
    pub email_verified: bool,
    /// Pending email verification, usable at `/verify_email?token=…`.
    pub verification_token: Option<Uuid>,
    /// Pending password reset, usable at `/reset_password?token=…`.
    pub password_reset_token: Option<Uuid>,
}

/// The roles of a demo user. `admin` was split into `organizer` and
/// `system_admin` (#523) and is not accepted any more, without an alias.
fn demo_roles<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<crate::roles::Role>, D::Error> {
    use serde::de::{Error, IntoDeserializer};
    Vec::<String>::deserialize(d)?
        .into_iter()
        .map(|name| {
            if name == "admin" {
                return Err(D::Error::custom(
                    "the role `admin` doesn't exist any more; use `organizer` (the host club's \
                     role) or `system_admin`",
                ));
            }
            crate::roles::Role::deserialize(name.into_deserializer())
        })
        .collect()
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DemoClub {
    pub name: String,
    /// Name of the owning user.
    pub owner: String,
    /// Amount in € the club has paid, as one payment.
    pub payment: Option<f64>,
    /// Waiver reason: all the club's fees are waived.
    pub fee_waiver: Option<String>,
    #[serde(default)]
    pub riders: Vec<DemoRider>,
    #[serde(default)]
    pub judges: Vec<DemoJudge>,
}

/// A judge of a demo club (jury registration).
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DemoJudge {
    /// A rider of the same club ("Firstname Lastname") to create the judge
    /// from; then the judge has no name or birthdate of their own.
    pub rider: Option<String>,
    pub firstname: Option<String>,
    pub lastname: Option<String>,
    #[serde(default, deserialize_with = "toml_date_option")]
    pub birthdate: Option<Date>,
    #[serde(default = "crate::utils::default_true")]
    pub trained: bool,
    pub max_deployments: Option<i64>,
    pub note: Option<String>,
    /// Jury units (`heat: <name>` or `final: <name>`) and tasks.
    #[serde(default)]
    pub registrations: Vec<DemoJudgeRegistration>,
    /// Seats in the Juryplan: the judge sits in the unit's first Durchgang
    /// with this task, like after `assign_judge`. Independent of the
    /// registrations.
    #[serde(default)]
    pub assignments: Vec<DemoJudgeAssignment>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DemoJudgeRegistration {
    pub unit: String,
    pub task: crate::jury::JudgeTask,
}

/// A seat in the Juryplan.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DemoJudgeAssignment {
    /// `heat: <name>` or `final: <name>`.
    pub unit: String,
    pub task: crate::jury::JudgeTask,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Single {
    Male,
    Female,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DemoRider {
    pub firstname: String,
    pub lastname: String,
    #[serde(deserialize_with = "toml_date")]
    pub birthdate: Date,
    pub single: Option<Single>,
    /// Defaults to the single's.
    pub gender: Option<Single>,
    #[serde(default)]
    pub pair: bool,
    /// Full name of a registered pair partner, in any club. The partner is
    /// linked back automatically.
    pub partner: Option<String>,
    /// Name of a pair partner that isn't registered (yet).
    pub partner_name: Option<String>,
    /// When the rider checked in on competition day.
    #[serde(default, deserialize_with = "toml_datetime_option")]
    pub checked_in_at: Option<OffsetDateTime>,
    /// Waiver reason: all the rider's starts are free.
    pub fee_waiver: Option<String>,
}

impl DemoRider {
    fn full_name(&self) -> String {
        format!("{} {}", self.firstname, self.lastname)
    }
}

/// A group act (Kleingruppe / Großgruppe) with riders from any club. Like in
/// the app, its type follows from the number of regular riders and a rider can
/// be in only one group of each type.
/// A group of federation representatives (Verbandsvertreter) for the video
/// qualification; a person (by address) can be in several.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DemoRepresentativeGroup {
    pub name: String,
    pub members: Vec<DemoRepresentative>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DemoRepresentative {
    pub name: String,
    pub email: String,
    #[serde(default)]
    pub label: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DemoGroup {
    /// The group's name, unique across the competition.
    pub name: String,
    /// Name of the club that created the group.
    pub owner: String,
    /// `group_small` (Kleingruppe) or `group_large` (Großgruppe), as the
    /// owner club chose it.
    pub act_type: ActType,
    /// Full names of the regular riders.
    #[serde(default)]
    pub members: Vec<String>,
    /// Full names of the replacement riders (Ersatzfahrer).
    #[serde(default)]
    pub replacements: Vec<String>,
}

/// Details of an act. Acts themselves are created for every single rider,
/// linked pair and group; this selects one, either by a participant and the
/// act type or by the group name, and sets its fields.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DemoAct {
    /// Full name of a participant, together with `act_type`.
    pub rider: Option<String>,
    pub act_type: Option<ActType>,
    /// Name of a group, instead of `rider` and `act_type`.
    pub group: Option<String>,
    pub name: Option<String>,
    pub description: Option<String>,
    /// File name of the song as shown in the UI. Without `song_source`, a short
    /// generated tone is stored.
    pub song: Option<String>,
    /// Audio file to store as the song, relative to the demo file.
    pub song_source: Option<PathBuf>,
    /// Where to download the song from, if there is no `song_source` (see
    /// [`DemoData::fetch_songs`]). Without the download, the tone is stored.
    pub song_url: Option<String>,
    #[serde(default)]
    pub song_checked: bool,
    pub order: Option<i64>,
    /// Waiver reason: the act's start is free for every rider.
    pub fee_waiver: Option<String>,
    #[serde(default, deserialize_with = "toml_datetime_option")]
    pub started_at: Option<OffsetDateTime>,
    #[serde(default, deserialize_with = "toml_datetime_option")]
    pub ended_at: Option<OffsetDateTime>,
    /// Places the act in a slot of a final, as `set_final_placement` does.
    pub final_slot: Option<DemoFinalSlot>,
    /// Places the act in a start block, instead of its category's own.
    pub block: Option<DemoBlockSlot>,
}

/// A place in the start block of a category, also of another one than the
/// act's own, like after `combine_blocks`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DemoBlockSlot {
    pub category: String,
    pub position: i64,
}

/// A Double jury (Doppeljury): links the first Durchgang of each jury unit
/// (`heat: <name>` or `final: <name>`), in seat order.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DemoDoubleJury {
    pub units: Vec<String>,
}

/// A slot of a final, named by the final's code and the slot's number in
/// the heat of the act ("2. Finalist (E EW 2)" is number 2 for an act of
/// that heat).
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DemoFinalSlot {
    #[serde(rename = "final")]
    pub final_code: String,
    pub number: i64,
}

impl DemoData {
    pub fn parse(content: &str) -> Result<Self, String> {
        toml::from_str(content).map_err(|e| e.to_string())
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let content = std::fs::read_to_string(path)
            .map_err(|e| format!("Couldn't read demo file {}: {e}", path.display()))?;
        let mut data = Self::parse(&content)
            .map_err(|e| format!("Invalid demo file {}: {e}", path.display()))?;
        data.base_dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
        Ok(data)
    }

    /// Downloads the songs with a `song_url` into `cache`, unless they are
    /// there already, and uses them as `song_source`. Songs that can't be
    /// downloaded (e.g. offline or without curl) stay generated tones.
    pub fn fetch_songs(&mut self, cache: &Path) -> Result<(), String> {
        std::fs::create_dir_all(cache)
            .map_err(|e| format!("Couldn't create song cache {}: {e}", cache.display()))?;
        // `apply` resolves relative sources against the demo file's directory.
        let cache = std::path::absolute(cache)
            .map_err(|e| format!("Couldn't resolve song cache {}: {e}", cache.display()))?;
        for act in &mut self.acts {
            let Some(url) = act.song_url.as_deref() else {
                continue;
            };
            if act.song_source.is_some() {
                continue;
            }
            let file = url::Url::parse(url)
                .ok()
                .and_then(|url| Some(url.path_segments()?.next_back()?.to_string()))
                .filter(|file| !file.is_empty())
                .ok_or_else(|| format!("song_url {url} has no file name"))?;
            let path = cache.join(file);
            if !path.exists() {
                info!("Downloading {url}");
                if let Err(e) = download(url, &path) {
                    warn!("Couldn't download {url}, using a tone instead: {e}");
                    continue;
                }
            }
            act.song_source = Some(path);
        }
        Ok(())
    }

    /// Writes the demo data into an empty, migrated database. Song files are
    /// stored in `data_path`.
    pub async fn apply(&self, db: &sqlx::SqlitePool, data_path: &Path) -> Result<(), String> {
        let db_error = |e: sqlx::Error| format!("Database error while seeding demo data: {e}");

        let timeplan: Vec<TimeplanEntryConfig> = self
            .timeplan
            .iter()
            .map(|entry| TimeplanEntryConfig {
                kind: None,
                category: entry.category.clone(),
                final_name: entry.final_name.clone(),
                label: entry.label.clone(),
                duration_minutes: entry.duration_minutes,
                einfahrzeit_minutes: None,
                info_board_state: entry.info_board_state.clone(),
                show_photos: None,
                internal: entry.internal,
                earliest_start: entry.earliest_start,
            })
            .collect();
        let file = CompetitionFile {
            competition: self.competition.clone(),
            categories: self.categories.clone(),
            heats: self.heats.clone(),
            finals: self.finals.clone(),
            info_board_states: self.info_board_states.clone(),
            timeplan,
        };
        seed::apply(db, Some(&file), false).await?;

        let timeplan_ids: Vec<i64> =
            sqlx::query_scalar!(r#"SELECT id as "id!" FROM timeplan ORDER BY position, id"#)
                .fetch_all(db)
                .await
                .map_err(db_error)?;
        for (id, entry) in timeplan_ids.iter().zip(&self.timeplan) {
            let started_at = entry.started_at.map(utc);
            let ended_at = entry.ended_at.map(utc);
            sqlx::query!(
                "UPDATE timeplan SET started_at = ?, ended_at = ? WHERE id = ?",
                started_at,
                ended_at,
                id
            )
            .execute(db)
            .await
            .map_err(db_error)?;
        }

        let users = self.insert_users(db).await?;
        let riders = self.insert_clubs(db, &users).await?;
        // Judges first, like a club that registers its judges before its
        // riders' starts: a judge who then rides in their heat is a kept
        // conflict, flagged for the jury lead (#405).
        self.insert_judges(db).await?;
        self.link_double_juries(db).await?;
        self.register_starts(db, &riders).await?;

        let group_ids = self.insert_groups(db, &riders).await?;
        self.update_acts(db, &riders, &group_ids, data_path).await?;
        for group in &self.representative_groups {
            let members: Vec<_> = group
                .members
                .iter()
                .map(|m| (m.name.as_str(), m.email.as_str(), m.label.as_str()))
                .collect();
            crate::federation_representatives::add_group(db, &group.name, &members)
                .await
                .map_err(|e| {
                    format!("Couldn't add the representative group {}: {e}", group.name)
                })?;
        }

        info!(
            "Seeded {} users, {} clubs, {} riders and {} groups from the demo data",
            self.users.len(),
            self.clubs.len(),
            riders.len(),
            group_ids.len()
        );
        Ok(())
    }

    async fn insert_users(&self, db: &sqlx::SqlitePool) -> Result<HashMap<String, Uuid>, String> {
        let db_error = |e: sqlx::Error| format!("Database error while seeding users: {e}");
        let now = OffsetDateTime::now_utc();
        // Hashing is slow, so users sharing a password share its hash.
        let mut hashes: HashMap<&str, String> = HashMap::new();
        let mut ids = HashMap::new();
        for user in &self.users {
            let password = user.password.as_str();
            let hash = hashes
                .entry(password)
                .or_insert_with(|| generate_hash(password))
                .clone();
            let id = Uuid::now_v7();
            let status = if user.email_verified {
                EmailVerification::Verified
            } else {
                EmailVerification::Pending
            };
            sqlx::query!(
                r#"
                INSERT INTO users (id, email, email_verification, name, password)
                VALUES (?, ?, ?, ?, ?)
                "#,
                id,
                user.email,
                status,
                user.name,
                hash,
            )
            .execute(db)
            .await
            .map_err(|e| format!("Couldn't insert user {}: {e}", user.name))?;
            for role in &user.roles {
                sqlx::query!(
                    "INSERT INTO user_roles (user_id, role) VALUES (?, ?)",
                    id,
                    role
                )
                .execute(db)
                .await
                .map_err(|e| format!("Couldn't grant {} a role: {e}", user.name))?;
            }
            if let Some(token) = user.verification_token {
                sqlx::query!(
                    "INSERT INTO mail_verification (id, user_id, created_at) VALUES (?, ?, ?)",
                    token,
                    id,
                    now
                )
                .execute(db)
                .await
                .map_err(db_error)?;
            }
            if let Some(token) = user.password_reset_token {
                sqlx::query!(
                    "INSERT INTO password_resets (id, user_id, created_at) VALUES (?, ?, ?)",
                    token,
                    id,
                    now
                )
                .execute(db)
                .await
                .map_err(db_error)?;
            }
            ids.insert(user.name.clone(), id);
        }
        Ok(ids)
    }

    /// Inserts the clubs and their riders, without partner links. Returns the
    /// riders by full name.
    async fn insert_clubs(
        &self,
        db: &sqlx::SqlitePool,
        users: &HashMap<String, Uuid>,
    ) -> Result<RiderIds<'_>, String> {
        let mut riders = RiderIds::default();
        for club in &self.clubs {
            let owner_id = *users.get(&club.owner).ok_or_else(|| {
                format!(
                    "Club {}: owner {} is not a demo user.",
                    club.name, club.owner
                )
            })?;
            let club_id = ClubId::new();
            sqlx::query!(
                "INSERT INTO clubs (id, name, owner_id, fee_waiver) VALUES (?, ?, ?, ?)",
                club_id,
                club.name,
                owner_id,
                club.fee_waiver,
            )
            .execute(db)
            .await
            .map_err(|e| format!("Couldn't insert club {}: {e}", club.name))?;
            if let Some(amount) = club.payment {
                let booking_id = BookingId::new();
                let date = OffsetDateTime::now_utc().date();
                sqlx::query!(
                    "INSERT INTO bookings (id, amount, date, note, club_id) VALUES (?, ?, ?, 'Überweisung', ?)",
                    booking_id,
                    amount,
                    date,
                    club_id,
                )
                .execute(db)
                .await
                .map_err(|e| format!("Couldn't insert the payment of {}: {e}", club.name))?;
            }
            sqlx::query!(
                "UPDATE users SET club_id = ? WHERE id = ?",
                club_id,
                owner_id
            )
            .execute(db)
            .await
            .map_err(|e| format!("Couldn't assign club {}: {e}", club.name))?;

            for rider in &club.riders {
                let name = rider.full_name();
                if !rider.pair && (rider.partner.is_some() || rider.partner_name.is_some()) {
                    return Err(format!("Rider {name} has a partner but pair = false."));
                }
                if rider.partner.is_some() && rider.partner_name.is_some() {
                    return Err(format!(
                        "Rider {name}: set either partner or partner_name, not both."
                    ));
                }
                let id = RiderId::new();
                let birthdate = rider.birthdate.midnight().assume_utc();
                let checked_in_at = rider.checked_in_at.map(utc);
                if rider.single.is_some() && rider.gender.is_some_and(|g| Some(g) != rider.single) {
                    return Err(format!("Rider {name}: single doesn't match the gender."));
                }
                let gender = rider.gender.or(rider.single).map(|g| match g {
                    Single::Female => Gender::Female,
                    Single::Male => Gender::Male,
                });
                sqlx::query!(
                    r#"
                    INSERT INTO rider (
                        id, club_id, firstname, lastname, birthdate, gender, checked_in_at,
                        fee_waiver
                    ) VALUES (?, ?, ?, ?, ?, ?, ?, ?)
                    "#,
                    id,
                    club_id,
                    rider.firstname,
                    rider.lastname,
                    birthdate,
                    gender,
                    checked_in_at,
                    rider.fee_waiver,
                )
                .execute(db)
                .await
                .map_err(|e| format!("Couldn't insert rider {name}: {e}"))?;
                riders.insert(name, id, rider);
            }
        }
        Ok(riders)
    }

    /// Registers the clubs' judges with the same rules as the API. This runs
    /// before the starts, so a linked judge who rides in a heat they are
    /// registered for is a later conflict: kept and flagged (#405). Judges
    /// need the riders, not their starts.
    async fn insert_judges(&self, db: &sqlx::SqlitePool) -> Result<(), String> {
        let competition = crate::competition::Competition::current(db)
            .await
            .map_err(|e| e.to_string())?;
        let mut conn = db.acquire().await.map_err(|e| e.to_string())?;
        let units: HashMap<String, (crate::jury::JuryUnitKind, JuryUnitId)> = sqlx::query!(
            r#"SELECT id as "id!: JuryUnitId", kind as "kind!: crate::jury::JuryUnitKind", name as "name!" FROM view_jury_unit"#
        )
        .fetch_all(&mut *conn)
        .await
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|unit| (crate::jury::unit_label(unit.kind, &unit.name), (unit.kind, unit.id)))
        .collect();
        for club in &self.clubs {
            if club.judges.is_empty() {
                continue;
            }
            let club_id = sqlx::query_scalar!(
                r#"SELECT id as "id!: ClubId" FROM clubs WHERE name = ?"#,
                club.name
            )
            .fetch_one(&mut *conn)
            .await
            .map_err(|e| e.to_string())?;
            for judge in &club.judges {
                let name = match &judge.rider {
                    Some(rider) => rider.clone(),
                    None => format!(
                        "{} {}",
                        judge.firstname.as_deref().unwrap_or_default(),
                        judge.lastname.as_deref().unwrap_or_default()
                    ),
                };
                if judge.rider.is_some()
                    && (judge.firstname.is_some()
                        || judge.lastname.is_some()
                        || judge.birthdate.is_some())
                {
                    return Err(format!(
                        "Judge {name}: a judge from a rider has no firstname, lastname or birthdate of their own."
                    ));
                }
                let rider_id = match &judge.rider {
                    Some(rider) => Some(
                        sqlx::query_scalar!(
                            r#"SELECT id as "id!: RiderId" FROM rider
                            WHERE club_id = ? AND firstname || ' ' || lastname = ?"#,
                            club_id,
                            rider
                        )
                        .fetch_optional(&mut *conn)
                        .await
                        .map_err(|e| e.to_string())?
                        .ok_or_else(|| {
                            format!(
                                "Judge {name}: rider {rider} doesn't exist in {}.",
                                club.name
                            )
                        })?,
                    ),
                    None => None,
                };
                let registrations = judge
                    .registrations
                    .iter()
                    .map(|r| {
                        units
                            .get(&r.unit)
                            .map(|(kind, id)| crate::jury::JudgeRegistration {
                                unit_kind: *kind,
                                unit_id: *id,
                                task: r.task,
                            })
                            .ok_or_else(|| format!("Judge {name}: unknown jury unit {:?}", r.unit))
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                let fields = crate::jury::JudgeFields {
                    firstname: judge.firstname.clone(),
                    lastname: judge.lastname.clone(),
                    birthdate: judge.birthdate.map(|date| date.midnight().assume_utc()),
                    is_trained: judge.trained,
                    max_deployments: judge.max_deployments,
                    note: judge.note.clone(),
                    registrations,
                };
                let judge_id = JudgeId::new();
                let identity =
                    crate::jury::resolve_identity(&mut conn, None, club_id, rider_id, &fields)
                        .await
                        .map_err(|e| format!("Judge {name}: {e:?}"))?;
                let fields = fields
                    .normalize(competition.as_ref(), &identity)
                    .map_err(|e| format!("Judge {name}: {e}"))?;
                crate::jury::save_judge(&mut conn, judge_id, club_id, rider_id, &identity, &fields)
                    .await
                    .map_err(|e| format!("Judge {name}: {e:?}"))?;

                for seat in &judge.assignments {
                    let (_, unit_id) = units.get(&seat.unit).ok_or_else(|| {
                        format!("Judge {name}: unknown jury unit {:?}", seat.unit)
                    })?;
                    let session = crate::jury_sessions::first_session(&mut conn, *unit_id)
                        .await
                        .map_err(|e| e.to_string())?
                        .ok_or_else(|| {
                            format!("Judge {name}: {:?} has no Durchgang.", seat.unit)
                        })?;
                    crate::jury_sessions::assign(
                        &mut conn, judge_id, session, seat.task, None, false,
                    )
                    .await
                    .map_err(|e| format!("Judge {name}, {}: {e}", seat.unit))?;
                }
            }
        }
        Ok(())
    }

    /// Links Durchgänge with the default seat offsets of `save_double_jury`:
    /// each jury's seats continue after those of the ones before it.
    async fn link_double_juries(&self, db: &sqlx::SqlitePool) -> Result<(), String> {
        let units = crate::jury::list_units(db)
            .await
            .map_err(|e| e.to_string())?;
        for double_jury in &self.double_juries {
            let id = DoubleJuryId::new();
            let mut offsets = [0; 3];
            for (position, name) in (1_i64..).zip(&double_jury.units) {
                let session = units
                    .iter()
                    .find(|unit| crate::jury::unit_label(unit.kind, &unit.name) == *name)
                    .and_then(|unit| unit.sessions.first())
                    .ok_or_else(|| {
                        format!("[[double_juries]]: {name:?} has no Durchgang or doesn't exist.")
                    })?;
                sqlx::query!(
                    "INSERT INTO double_jury_sessions (session_id, double_jury_id, position, offset_technical, offset_performance, offset_dismounts) VALUES (?, ?, ?, ?, ?, ?)",
                    session.id,
                    id,
                    position,
                    offsets[0],
                    offsets[1],
                    offsets[2],
                )
                .execute(db)
                .await
                .map_err(|e| format!("[[double_juries]]: couldn't link {name:?}: {e}"))?;
                offsets[0] += session.needed_technical;
                offsets[1] += session.needed_performance;
                offsets[2] += session.needed_dismounts;
            }
        }
        Ok(())
    }

    /// Registers the singles, linked pairs and pair requests with the same
    /// rules as the API.
    async fn register_starts(
        &self,
        db: &sqlx::SqlitePool,
        riders: &RiderIds<'_>,
    ) -> Result<(), String> {
        let mut partners: HashMap<&str, &str> = HashMap::new();
        for rider in self.clubs.iter().flat_map(|club| &club.riders) {
            let Some(partner) = rider.partner.as_deref() else {
                continue;
            };
            let name = rider.full_name();
            let partner_rider = riders.rider(partner, &name)?;
            if !partner_rider.pair {
                return Err(format!("Rider {name}: partner {partner} has pair = false."));
            }
            if partner_rider.partner_name.is_some()
                || partner_rider.partner.as_deref().is_some_and(|p| p != name)
            {
                return Err(format!(
                    "Rider {name}: partner {partner} already has another partner."
                ));
            }
            if partner == name {
                return Err(format!("Rider {name} can't be their own partner."));
            }
            let (name, partner) = (riders.name_ref(&name), riders.name_ref(partner));
            if let Some(other) = partners.get(name).filter(|p| **p != partner) {
                return Err(format!(
                    "Rider {name} is partner of both {other} and {partner}."
                ));
            }
            partners.insert(name, partner);
            partners.insert(partner, name);
        }

        let mut transaction = db.begin().await.map_err(|e| e.to_string())?;
        for (&name, &partner) in &partners {
            // Each pair once.
            if name > partner {
                continue;
            }
            let partner_id = riders.id(partner, name)?;
            let id = riders.id(name, name)?;
            rider_registration::link_pair(&mut transaction, id, partner_id, PartnerClubs::Any)
                .await
                .map_err(|e| format!("Couldn't link partners {name} and {partner}: {e}"))?;
        }
        for (id, rider) in &riders.all {
            let name = rider.full_name();
            if rider.single.is_some() {
                rider_registration::set_single(&mut transaction, *id, true)
                    .await
                    .map_err(|e| format!("Couldn't add the single of {name}: {e}"))?;
            }
            // Riders named as `partner` by their partner are linked above.
            if rider.pair && !partners.contains_key(name.as_str()) {
                rider_registration::request_pair(
                    &mut transaction,
                    *id,
                    rider.partner_name.as_deref(),
                )
                .await
                .map_err(|e| format!("Couldn't request a pair for {name}: {e}"))?;
            }
        }
        transaction.commit().await.map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Creates the groups with their riders and sets their act type. Returns
    /// the act ids by group name.
    async fn insert_groups(
        &self,
        db: &sqlx::SqlitePool,
        riders: &RiderIds<'_>,
    ) -> Result<HashMap<String, ActId>, String> {
        let db_error = |e: sqlx::Error| format!("Database error while seeding groups: {e}");
        let mut connection = db.acquire().await.map_err(db_error)?;
        let mut ids = HashMap::new();
        for group in &self.groups {
            let referenced_by = format!("Group {}", group.name);
            let group_name = groups::normalize_group_name(&group.name)
                .map_err(|e| format!("{referenced_by}: {e}"))?;
            let owner_club_id = sqlx::query_scalar!(
                r#"SELECT id as "id!: ClubId" FROM clubs WHERE name = ?"#,
                group.owner
            )
            .fetch_optional(&mut *connection)
            .await
            .map_err(db_error)?
            .ok_or_else(|| format!("{referenced_by}: owner {} is not a demo club.", group.owner))?;
            if !group.act_type.is_group() {
                return Err(format!(
                    "{referenced_by}: act_type must be group_small or group_large."
                ));
            }

            let act_id = ActId::new();
            sqlx::query!(
                r#"
                INSERT INTO acts (id, name, act_type, group_name, owner_club_id)
                VALUES (?, '', ?, ?, ?)
                "#,
                act_id,
                group.act_type,
                group_name,
                owner_club_id,
            )
            .execute(&mut *connection)
            .await
            .map_err(|e| format!("Couldn't insert group {}: {e}", group.name))?;

            let mut seen = HashSet::new();
            let members = group
                .members
                .iter()
                .map(|name| (name, false))
                .chain(group.replacements.iter().map(|name| (name, true)));
            for (name, is_replacement) in members {
                let rider_id = riders.id(name, &referenced_by)?;
                if !seen.insert(rider_id) {
                    return Err(format!("{referenced_by}: {name} is listed twice."));
                }
                sqlx::query!(
                    r#"
                    INSERT INTO act_participants (act_id, rider_id, is_replacement)
                    VALUES (?, ?, ?)
                    "#,
                    act_id,
                    rider_id,
                    is_replacement,
                )
                .execute(&mut *connection)
                .await
                .map_err(db_error)?;
            }
            // The API only warns about such conflicts; demo groups must not
            // have any.
            if let Some(conflict) = groups::type_conflict_message(&mut connection, act_id)
                .await
                .map_err(db_error)?
            {
                return Err(format!("{referenced_by}: {conflict}"));
            }
            ids.insert(group.name.clone(), act_id);
        }
        Ok(ids)
    }

    async fn update_acts(
        &self,
        db: &sqlx::SqlitePool,
        riders: &RiderIds<'_>,
        group_ids: &HashMap<String, ActId>,
        data_path: &Path,
    ) -> Result<(), String> {
        let mut seen = HashSet::new();
        for (index, act) in self.acts.iter().enumerate() {
            let (act_id, label) = match (&act.group, &act.rider, act.act_type) {
                (Some(group), None, None) => {
                    let act_id = *group_ids
                        .get(group)
                        .ok_or_else(|| format!("[[acts]]: group {group} doesn't exist."))?;
                    (act_id, format!("group {group}"))
                }
                (None, Some(rider), Some(act_type)) => {
                    let rider_id = riders.id(rider, "[[acts]]")?;
                    let mut conn = db.acquire().await.map_err(|e| e.to_string())?;
                    let starts = rider_registration::starts(&mut conn, rider_id)
                        .await
                        .map_err(|e| e.to_string())?;
                    let act_id = match (act_type, starts.pair) {
                        (ActType::Single, _) => starts.single,
                        (ActType::Pair, Pair::Linked { act_id, .. }) => Some(act_id),
                        _ => None,
                    }
                    .ok_or_else(|| {
                            format!(
                                "[[acts]]: {rider} has no {} act. Singles need `single`, pairs a linked `partner`.",
                                act_type.as_str()
                            )
                        })?;
                    (act_id, format!("{} act of {rider}", act_type.as_str()))
                }
                _ => {
                    return Err(
                        "[[acts]]: select an act either by rider and act_type, or by group."
                            .to_string(),
                    );
                }
            };
            if !seen.insert(act_id) {
                return Err(format!("[[acts]]: the {label} is described twice."));
            }

            let (song_file, song_file_name) = match (&act.song, &act.song_source) {
                (None, None) => (None, None),
                (song, source) => {
                    let (content, extension) = match source {
                        Some(source) => {
                            let path = self.base_dir.join(source);
                            let content = std::fs::read(&path).map_err(|e| {
                                format!("Couldn't read song {}: {e}", path.display())
                            })?;
                            let extension = path
                                .extension()
                                .map(|e| e.to_string_lossy().into_owned())
                                .unwrap_or_else(|| "bin".to_string());
                            (content, extension)
                        }
                        None => (tone_wav(220.0 + 55.0 * (index % 8) as f64, 5), "wav".into()),
                    };
                    let file = format!("{act_id}.{extension}");
                    let dir = crate::song_files::uploaded_dir(data_path);
                    std::fs::create_dir_all(&dir).map_err(|e| {
                        format!("Couldn't create song folder {}: {e}", dir.display())
                    })?;
                    std::fs::write(dir.join(&file), content)
                        .map_err(|e| format!("Couldn't write song {file}: {e}"))?;
                    let name = song.clone().unwrap_or_else(|| {
                        source
                            .as_ref()
                            .and_then(|s| s.file_name())
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_else(|| file.clone())
                    });
                    (Some(file), Some(name))
                }
            };

            let name = act.name.as_deref().unwrap_or("");
            let started_at = act.started_at.map(utc);
            let ended_at = act.ended_at.map(utc);
            sqlx::query!(
                r#"
                UPDATE acts SET
                    name = ?, description = ?, song_file = ?, song_file_name = ?,
                    song_checked = ?, "order" = ?, started_at = ?, ended_at = ?,
                    fee_waiver = ?
                WHERE id = ?
                "#,
                name,
                act.description,
                song_file,
                song_file_name,
                act.song_checked,
                act.order,
                started_at,
                ended_at,
                act.fee_waiver,
                act_id,
            )
            .execute(db)
            .await
            .map_err(|e| format!("Couldn't update the {label}: {e}"))?;

            if let Some(slot) = &act.final_slot {
                self.place_act(db, act_id, &label, slot).await?;
            }
            if let Some(block) = &act.block {
                let placed = sqlx::query!(
                    "INSERT INTO timeplan_slots (timeplan_id, position, act_id)
                    SELECT timeplan.id, ?, ? FROM timeplan
                    JOIN categories ON categories.id = timeplan.category_id
                    WHERE categories.name = ?",
                    block.position,
                    act_id,
                    block.category,
                )
                .execute(db)
                .await
                .map_err(|e| format!("Couldn't place the {label} in a block: {e}"))?;
                if placed.rows_affected() == 0 {
                    return Err(format!(
                        "[[acts]]: the {label} can't start in the block {:?}: it isn't in the timeplan.",
                        block.category
                    ));
                }
            }
        }
        Ok(())
    }

    /// Places an act in a slot of a final with the rules of
    /// `set_final_placement`: the slot belongs to the heat of the act's
    /// category, and an act takes one slot of a final.
    async fn place_act(
        &self,
        db: &sqlx::SqlitePool,
        act_id: ActId,
        label: &str,
        slot: &DemoFinalSlot,
    ) -> Result<(), String> {
        let db_error = |e: sqlx::Error| format!("Couldn't place the {label}: {e}");
        let slot_row = sqlx::query!(
            r#"
            SELECT
                final_slots.id as "id!: FinalSlotId",
                final_slots.heat_id as "heat_id!: HeatId",
                heats.code as "heat!"
            FROM final_slots
            JOIN finals ON finals.id = final_slots.final_id
            JOIN heats ON heats.id = final_slots.heat_id
            WHERE finals.code = ? AND final_slots.number = ?
            AND final_slots.heat_id = (
                SELECT categories.heat_id FROM categories
                JOIN view_act ON view_act.category = categories.name
                WHERE view_act.id = ?
            )
            "#,
            slot.final_code,
            slot.number,
            act_id
        )
        .fetch_optional(db)
        .await
        .map_err(db_error)?;
        let Some(slot_row) = slot_row else {
            return Err(format!(
                "[[acts]]: the {label} can't go to slot {} of final {:?}: the final or the slot doesn't exist, or the act's category isn't of a heat feeding it.",
                slot.number, slot.final_code
            ));
        };
        let label_of_slot = crate::finals::finalist_label(slot.number, &slot_row.heat);
        let result = sqlx::query!(
            "UPDATE final_slots SET act_id = ? WHERE id = ? AND act_id IS NULL",
            act_id,
            slot_row.id
        )
        .execute(db)
        .await;
        match result {
            Ok(done) if done.rows_affected() == 1 => Ok(()),
            Ok(_) => Err(format!(
                "[[acts]]: the {label} can't take „{label_of_slot}“: another act sits there already."
            )),
            Err(e) => Err(format!(
                "[[acts]]: the {label} already has a slot in final {:?}, not „{label_of_slot}“ too ({e})",
                slot.final_code
            )),
        }
    }
}

fn utc(datetime: OffsetDateTime) -> OffsetDateTime {
    datetime.to_offset(UtcOffset::UTC)
}

/// Riders by full name. Names used by more than one rider can't be
/// referenced.
#[derive(Default)]
struct RiderIds<'a> {
    by_name: HashMap<String, Option<(RiderId, &'a DemoRider)>>,
    /// Every rider, also those with an ambiguous name.
    all: Vec<(RiderId, &'a DemoRider)>,
}

impl<'a> RiderIds<'a> {
    fn insert(&mut self, name: String, id: RiderId, rider: &'a DemoRider) {
        self.all.push((id, rider));
        self.by_name
            .entry(name)
            .and_modify(|entry| *entry = None)
            .or_insert(Some((id, rider)));
    }

    fn len(&self) -> usize {
        self.by_name.len()
    }

    fn get(&self, name: &str, referenced_by: &str) -> Result<(RiderId, &'a DemoRider), String> {
        match self.by_name.get(name) {
            Some(Some(entry)) => Ok(*entry),
            Some(None) => Err(format!(
                "{referenced_by}: rider name {name} is ambiguous, it's used more than once."
            )),
            None => Err(format!("{referenced_by}: rider {name} doesn't exist.")),
        }
    }

    fn id(&self, name: &str, referenced_by: &str) -> Result<RiderId, String> {
        self.get(name, referenced_by).map(|(id, _)| id)
    }

    fn rider(&self, name: &str, referenced_by: &str) -> Result<&'a DemoRider, String> {
        self.get(name, referenced_by).map(|(_, rider)| rider)
    }

    /// The stored key for `name`, so it can be borrowed from `self`.
    fn name_ref(&self, name: &str) -> &str {
        self.by_name
            .get_key_value(name)
            .map(|(key, _)| key.as_str())
            .expect("name was resolved before")
    }
}

/// Downloads `url` to `target` with curl, so a broken download never ends up
/// at `target`.
fn download(url: &str, target: &Path) -> Result<(), String> {
    let partial = target.with_extension("part");
    let status = std::process::Command::new("curl")
        .args(["--fail", "--location", "--silent", "--show-error"])
        .args(["--max-time", "300", "--output"])
        .arg(&partial)
        .arg(url)
        .status()
        .map_err(|e| format!("Couldn't run curl: {e}"))?;
    if !status.success() {
        std::fs::remove_file(&partial).ok();
        return Err(format!("curl failed ({status})"));
    }
    std::fs::rename(&partial, target)
        .map_err(|e| format!("Couldn't move the download to {}: {e}", target.display()))
}

/// A mono 16-bit PCM WAV file with a sine tone.
fn tone_wav(frequency: f64, seconds: u32) -> Vec<u8> {
    const SAMPLE_RATE: u32 = 8000;
    let samples = SAMPLE_RATE * seconds;
    let data_len = samples * 2;
    let mut wav = Vec::with_capacity(44 + data_len as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_len).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&1u16.to_le_bytes()); // mono
    wav.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    wav.extend_from_slice(&(SAMPLE_RATE * 2).to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_len.to_le_bytes());
    for i in 0..samples {
        let t = i as f64 / SAMPLE_RATE as f64;
        let sample = (t * frequency * std::f64::consts::TAU).sin() * 0.3 * i16::MAX as f64;
        wav.extend_from_slice(&(sample as i16).to_le_bytes());
    }
    wav
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEMO: &str = include_str!("../demo-data.toml");

    async fn count(db: &sqlx::SqlitePool, sql: &'static str) -> i64 {
        sqlx::query_scalar(sql).fetch_one(db).await.unwrap()
    }

    fn data_dir() -> PathBuf {
        std::env::temp_dir().join(format!("cup-demo-test-{}", Uuid::new_v4()))
    }

    #[test]
    fn demo_users_take_organizer_and_system_admin_but_not_admin() {
        let user = |role: &str| {
            DemoData::parse(&DEMO.replace(
                r#"roles = ["system_admin"]"#,
                &format!(r#"roles = ["{role}"]"#),
            ))
        };
        assert!(user("organizer").is_ok());
        assert!(user("system_admin").is_ok());
        let err = user("admin").unwrap_err();
        assert!(err.contains("use `organizer`"), "{err}");
    }

    #[test]
    fn every_role_has_a_demo_user() {
        let demo = DemoData::parse(DEMO).unwrap();
        for role in crate::roles::Role::ALL {
            assert!(
                demo.users.iter().any(|user| user.roles.contains(&role)),
                "no demo user has the role {role:?}: add one to demo-data.toml (ADR 0034)"
            );
        }
    }

    /// The timeplan has a second day (so the ride warnings can show that
    /// they stop at a day boundary), and the competition dates match it.
    #[tokio::test]
    async fn demo_timeplan_has_a_second_day() {
        let db = crate::reloadable_sqlite::in_memory_migrated().await;
        let data = DemoData::parse(DEMO).unwrap();
        data.apply(&db, &data_dir()).await.unwrap();

        let days: Vec<String> = sqlx::query_scalar(
            "SELECT DISTINCT date(earliest_start_time, 'localtime') FROM timeplan WHERE earliest_start_time IS NOT NULL ORDER BY 1",
        )
        .fetch_all(&db)
        .await
        .unwrap();
        assert_eq!(days.len(), 2, "days with a fixed start: {days:?}");
        let (start, end): (String, String) =
            sqlx::query_as("SELECT start_date, end_date FROM competition")
                .fetch_one(&db)
                .await
                .unwrap();
        assert_eq!((start, end), (days[0].clone(), days[1].clone()));
    }

    #[tokio::test]
    async fn demo_file_fills_every_table() {
        let db = crate::reloadable_sqlite::in_memory_migrated().await;
        let data = DemoData::parse(DEMO).unwrap();
        let data_path = data_dir();
        data.apply(&db, &data_path).await.unwrap();

        for (table, sql) in [
            ("competition", "SELECT COUNT(*) FROM competition"),
            ("users", "SELECT COUNT(*) FROM users"),
            (
                "mail_verification",
                "SELECT COUNT(*) FROM mail_verification",
            ),
            ("password_resets", "SELECT COUNT(*) FROM password_resets"),
            ("clubs", "SELECT COUNT(*) FROM clubs"),
            ("rider", "SELECT COUNT(*) FROM rider"),
            ("acts", "SELECT COUNT(*) FROM acts"),
            ("act_participants", "SELECT COUNT(*) FROM act_participants"),
            ("categories", "SELECT COUNT(*) FROM categories"),
            ("timeplan", "SELECT COUNT(*) FROM timeplan"),
            ("finals", "SELECT COUNT(*) FROM finals"),
            ("final_slots", "SELECT COUNT(*) FROM final_slots"),
            (
                "planned finals",
                "SELECT COUNT(*) FROM timeplan WHERE final_id IS NOT NULL",
            ),
            (
                "federation_representatives",
                "SELECT COUNT(*) FROM federation_representatives",
            ),
            (
                "federation_representative_groups",
                "SELECT COUNT(*) FROM federation_representative_groups",
            ),
            // A person in two groups.
            (
                "shared representatives",
                "SELECT COUNT(*) FROM (SELECT representative_id FROM federation_representative_group_members
                GROUP BY representative_id HAVING COUNT(*) > 1)",
            ),
        ] {
            assert!(count(&db, sql).await > 0, "{table} is empty");
        }

        // Every act lands in a category, so it shows up in the startlist,
        // except for one group that doesn't have enough riders yet.
        assert_eq!(
            count(
                &db,
                "SELECT COUNT(*) FROM view_act WHERE category IS NULL AND NOT (group_name IS NOT NULL AND regular_count < 3)"
            )
            .await,
            0
        );
        assert_eq!(
            count(&db, "SELECT COUNT(*) FROM view_act WHERE category IS NULL").await,
            1
        );
        for (what, sql) in [
            (
                "small group",
                "SELECT COUNT(*) FROM view_act WHERE act_type = 'group_small' AND category IS NOT NULL",
            ),
            (
                "large group",
                "SELECT COUNT(*) FROM view_act WHERE act_type = 'group_large' AND category IS NOT NULL",
            ),
            (
                "group across clubs",
                "SELECT COUNT(*) FROM view_act WHERE group_name IS NOT NULL AND (SELECT COUNT(DISTINCT s.club_id) FROM act_participants p JOIN rider s ON s.id = p.rider_id WHERE p.act_id = view_act.id) > 1",
            ),
            (
                "replacement rider",
                "SELECT COUNT(*) FROM act_participants WHERE is_replacement",
            ),
            (
                "checked-in rider",
                "SELECT COUNT(*) FROM rider WHERE checked_in_at IS NOT NULL",
            ),
            (
                "rider not checked in",
                "SELECT COUNT(*) FROM rider WHERE checked_in_at IS NULL",
            ),
        ] {
            assert!(count(&db, sql).await > 0, "no {what}");
        }
        // Pairs have two riders.
        assert_eq!(
            count(
                &db,
                "SELECT COUNT(*) FROM acts WHERE act_type = 'pair' AND (SELECT COUNT(*) FROM act_participants p WHERE p.act_id = acts.id) != 2"
            )
            .await,
            0
        );
        for (what, sql) in [
            (
                "linked pair",
                "SELECT COUNT(*) FROM acts WHERE act_type = 'pair'",
            ),
            ("pair request", "SELECT COUNT(*) FROM pair_requests"),
        ] {
            assert!(count(&db, sql).await > 0, "no {what}");
        }
        let songs: Vec<String> =
            sqlx::query_scalar("SELECT song_file FROM acts WHERE song_file IS NOT NULL")
                .fetch_all(&db)
                .await
                .unwrap();
        assert!(!songs.is_empty());
        for song in songs {
            assert!(
                data_path.join("songs/uploaded").join(&song).exists(),
                "{song}"
            );
        }
        std::fs::remove_dir_all(data_path).unwrap();
    }

    #[tokio::test]
    async fn demo_structure_has_no_loose_ends() {
        let db = crate::reloadable_sqlite::in_memory_migrated().await;
        let data = DemoData::parse(DEMO).unwrap();
        let data_path = data_dir();
        data.apply(&db, &data_path).await.unwrap();

        assert_eq!(
            count(&db, "SELECT COUNT(*) FROM categories WHERE heat_id IS NULL").await,
            0,
            "a category has no heat"
        );
        assert_eq!(
            count(
                &db,
                "SELECT COUNT(*) FROM heats WHERE NOT EXISTS (SELECT 1 FROM final_slots WHERE final_slots.heat_id = heats.id)"
            )
            .await,
            0,
            "a heat feeds no final"
        );
        assert_eq!(
            count(
                &db,
                "SELECT COUNT(*) FROM finals WHERE NOT EXISTS (SELECT 1 FROM timeplan WHERE timeplan.final_id = finals.id)"
            )
            .await,
            0,
            "a final is not in the timeplan"
        );
        std::fs::remove_dir_all(data_path).unwrap();
    }

    #[tokio::test]
    async fn a_demo_judge_can_be_created_from_a_rider() {
        let db = crate::reloadable_sqlite::in_memory_migrated().await;
        let data = DemoData::parse(DEMO).unwrap();
        let data_path = data_dir();
        data.apply(&db, &data_path).await.unwrap();

        let (rider_id, name, birthdate): (Option<RiderId>, String, String) = sqlx::query_as(
            "SELECT rider_id, firstname || ' ' || lastname, date(birthdate) FROM view_judge WHERE rider_id IS NOT NULL AND lastname = 'Klein'",
        )
        .fetch_one(&db)
        .await
        .unwrap();
        assert!(rider_id.is_some());
        assert_eq!(name, "Hannah Klein");
        assert_eq!(birthdate, "1990-05-05");
        std::fs::remove_dir_all(data_path).unwrap();
    }

    #[tokio::test]
    async fn demo_judges_that_ride_in_their_heat_still_seed() {
        let db = crate::reloadable_sqlite::in_memory_migrated().await;
        let data = DemoData::parse(DEMO).unwrap();
        let data_path = data_dir();
        data.apply(&db, &data_path).await.unwrap();

        let registered: Vec<String> = sqlx::query_scalar(
            "SELECT u.name FROM judge_registration r \
             JOIN view_judge j ON j.id = r.judge_id \
             JOIN view_jury_unit u ON u.id = r.unit_id \
             WHERE j.firstname = 'Tom' AND j.lastname = 'Schulz'",
        )
        .fetch_all(&db)
        .await
        .unwrap();
        assert!(
            registered
                .iter()
                .any(|name| name.contains("Expert 2 Einzel Männlich")),
            "{registered:?}"
        );
        std::fs::remove_dir_all(data_path).unwrap();
    }

    #[tokio::test]
    async fn demo_judges_that_ride_in_their_heat_are_flagged() {
        let db = crate::reloadable_sqlite::in_memory_migrated().await;
        let data = DemoData::parse(DEMO).unwrap();
        let data_path = data_dir();
        data.apply(&db, &data_path).await.unwrap();

        let mut conn = db.acquire().await.unwrap();
        let judges = crate::jury::list_judges(&mut conn, None).await.unwrap();
        let tom = judges
            .iter()
            .find(|judge| judge.lastname == "Schulz" && judge.firstname == "Tom")
            .unwrap();
        let heat: JuryUnitId = sqlx::query_scalar(
            "SELECT id FROM view_jury_unit WHERE name LIKE 'Expert 2 Einzel Männlich%' AND kind = 'heat'",
        )
        .fetch_one(&db)
        .await
        .unwrap();
        let ride = tom
            .registrations
            .iter()
            .find(|r| r.unit_id == heat)
            .unwrap();
        assert!(ride.conflict.is_some(), "{ride:?}");
        // Kept and counted: the registration is there, the flag is only a note.
        assert!(!ride.flagged);

        // Karl Richter rides nowhere he is registered.
        let karl = judges
            .iter()
            .find(|judge| judge.lastname == "Richter")
            .unwrap();
        assert!(karl.registrations.iter().all(|r| r.conflict.is_none()));
        std::fs::remove_dir_all(data_path).unwrap();
    }

    #[tokio::test]
    async fn a_demo_judge_from_a_rider_has_no_names_of_their_own() {
        let db = crate::reloadable_sqlite::in_memory_migrated().await;
        let mut data = DemoData::parse(DEMO).unwrap();
        let judge = data.clubs[0]
            .judges
            .iter_mut()
            .find(|judge| judge.rider.as_deref() == Some("Hannah Klein"))
            .unwrap();
        judge.firstname = Some("Anna".into());
        let err = data.apply(&db, &data_dir()).await.unwrap_err();
        assert!(err.contains("Hannah Klein"), "{err}");
    }

    #[tokio::test]
    async fn a_demo_judge_can_sit_in_the_jury_plan() {
        let db = crate::reloadable_sqlite::in_memory_migrated().await;
        let mut data = DemoData::parse(DEMO).unwrap();
        // Petra Wagner has no seat in "E P 2" in the demo file.
        data.clubs
            .iter_mut()
            .flat_map(|club| &mut club.judges)
            .find(|judge| judge.firstname.as_deref() == Some("Petra"))
            .unwrap()
            .assignments
            .push(DemoJudgeAssignment {
                unit: "heat: Expert 2 Paar (U23 und älter)".into(),
                task: crate::jury::JudgeTask::Performance,
            });
        let data_path = data_dir();
        data.apply(&db, &data_path).await.unwrap();

        let seats: Vec<(String, String)> = sqlx::query_as(
            r#"SELECT judge.firstname, jury_assignments.task FROM jury_assignments
            JOIN judge ON judge.id = jury_assignments.judge_id
            JOIN jury_sessions ON jury_sessions.id = jury_assignments.session_id
            JOIN heats ON heats.id = jury_sessions.heat_id
            WHERE heats.code = 'E P 2' AND judge.firstname = 'Petra'"#,
        )
        .fetch_all(&db)
        .await
        .unwrap();
        assert_eq!(seats, [("Petra".to_string(), "performance".to_string())]);
        std::fs::remove_dir_all(data_path).unwrap();
    }

    /// Two heats with one double jury, whose starts alternate in one block.
    #[tokio::test]
    async fn demo_file_has_a_double_jury_with_alternating_starts() {
        let db = crate::reloadable_sqlite::in_memory_migrated().await;
        let data = DemoData::parse(DEMO).unwrap();
        let data_path = data_dir();
        data.apply(&db, &data_path).await.unwrap();

        let units = crate::jury::list_units(&db).await.unwrap();
        let linked: Vec<_> = units
            .iter()
            .flat_map(|unit| &unit.sessions)
            .filter(|session| session.double_jury.is_some())
            .collect();
        assert_eq!(linked.len(), 2);
        assert!(linked[0].day.is_some() && linked[0].day == linked[1].day);

        let plan = crate::jury::plan_assignments(&db, None, false)
            .await
            .unwrap();
        let mut seats: Vec<_> = plan
            .iter()
            .filter(|seat| linked.iter().any(|session| session.id == seat.session_id))
            .map(|seat| seat.seat_label.as_str())
            .collect();
        seats.sort_unstable();
        assert_eq!(seats, ["P6", "T1", "T6"]);

        let heats: Vec<String> = sqlx::query_scalar(
            "SELECT heats.code FROM timeplan_slots
            JOIN view_act ON view_act.id = timeplan_slots.act_id
            JOIN categories ON categories.name = view_act.category
            JOIN heats ON heats.id = categories.heat_id
            ORDER BY timeplan_slots.position",
        )
        .fetch_all(&db)
        .await
        .unwrap();
        assert_eq!(heats, ["E EW 1", "E EW 2", "E EW 1", "E EW 2"]);
        std::fs::remove_dir_all(data_path).unwrap();
    }

    #[tokio::test]
    async fn a_demo_judge_cannot_sit_in_an_unknown_unit() {
        let db = crate::reloadable_sqlite::in_memory_migrated().await;
        let mut data = DemoData::parse(DEMO).unwrap();
        data.clubs[0].judges[0]
            .assignments
            .push(DemoJudgeAssignment {
                unit: "heat: Gibt es nicht".into(),
                task: crate::jury::JudgeTask::Technical,
            });
        let err = data.apply(&db, &data_dir()).await.unwrap_err();
        assert!(err.contains("Gibt es nicht"), "{err}");
    }

    #[tokio::test]
    async fn a_demo_judge_sits_by_the_api_rules() {
        // The same judge only once per Durchgang.
        let db = crate::reloadable_sqlite::in_memory_migrated().await;
        let mut data = DemoData::parse(DEMO).unwrap();
        let judge = &mut data.clubs[0].judges[0];
        let unit = judge.registrations[0].unit.clone();
        for task in [
            crate::jury::JudgeTask::Technical,
            crate::jury::JudgeTask::Performance,
        ] {
            judge.assignments.push(DemoJudgeAssignment {
                unit: unit.clone(),
                task,
            });
        }
        let err = data.apply(&db, &data_dir()).await.unwrap_err();
        assert!(err.contains("schon eingeteilt"), "{err}");

        // Untrained people only count dismounts.
        let db = crate::reloadable_sqlite::in_memory_migrated().await;
        let mut data = DemoData::parse(DEMO).unwrap();
        data.clubs
            .iter_mut()
            .flat_map(|club| &mut club.judges)
            .find(|judge| !judge.trained)
            .unwrap()
            .assignments
            .push(DemoJudgeAssignment {
                unit,
                task: crate::jury::JudgeTask::Technical,
            });
        let err = data.apply(&db, &data_dir()).await.unwrap_err();
        assert!(err.contains("Nicht geschulte"), "{err}");
    }

    #[tokio::test]
    async fn a_demo_act_can_fill_a_final_slot() {
        let db = crate::reloadable_sqlite::in_memory_migrated().await;
        let mut data = DemoData::parse(DEMO).unwrap();
        // Hannah Klein rides EWU50 (heat "E EW 2"); the demo file doesn't
        // place her in slot 2.
        data.acts
            .iter_mut()
            .find(|act| act.rider.as_deref() == Some("Hannah Klein"))
            .unwrap()
            .final_slot = Some(DemoFinalSlot {
            final_code: "E EW".into(),
            number: 2,
        });
        let data_path = data_dir();
        data.apply(&db, &data_path).await.unwrap();

        let placed: Vec<(String, i64, String)> = sqlx::query_as(
            r#"SELECT heats.code, final_slots.number, view_act.category
            FROM final_slots
            JOIN heats ON heats.id = final_slots.heat_id
            JOIN finals ON finals.id = final_slots.final_id
            JOIN view_act ON view_act.id = final_slots.act_id
            WHERE finals.code = 'E EW' AND view_act.name = 'Schwanensee'"#,
        )
        .fetch_all(&db)
        .await
        .unwrap();
        assert_eq!(placed, [("E EW 2".to_string(), 2, "EWU50".to_string())]);
        std::fs::remove_dir_all(data_path).unwrap();
    }

    #[tokio::test]
    async fn a_final_slot_follows_the_placement_rules() {
        for (rider, final_code, number, expected) in [
            ("Hannah Klein", "Gibt es nicht", 1, "Gibt es nicht"),
            // Hannah's heat has no 9th slot in the final.
            ("Hannah Klein", "E EW", 9, "can't go to slot 9"),
            // Karl Richter rides EM70+, a heat of the men's final only.
            ("Karl Richter", "E EW", 1, "can't go to slot 1"),
        ] {
            let db = crate::reloadable_sqlite::in_memory_migrated().await;
            let mut data = DemoData::parse(DEMO).unwrap();
            data.acts
                .iter_mut()
                .find(|act| act.rider.as_deref() == Some(rider))
                .unwrap()
                .final_slot = Some(DemoFinalSlot {
                final_code: final_code.into(),
                number,
            });
            let err = data.apply(&db, &data_dir()).await.unwrap_err();
            assert!(err.contains(expected), "{expected}: {err}");
        }
    }

    #[tokio::test]
    async fn a_final_slot_takes_only_one_act() {
        let db = crate::reloadable_sqlite::in_memory_migrated().await;
        let mut data = DemoData::parse(DEMO).unwrap();
        // Two acts in the same slot.
        for rider in ["Luca Weber", "Elias Weber"] {
            data.acts
                .iter_mut()
                .find(|act| act.rider.as_deref() == Some(rider))
                .unwrap()
                .final_slot = Some(DemoFinalSlot {
                final_code: "JE EM".into(),
                number: 1,
            });
        }
        let err = data.apply(&db, &data_dir()).await.unwrap_err();
        assert!(err.contains("1. Finalist (JE EM)"), "{err}");
    }

    #[tokio::test]
    async fn unknown_partner_is_rejected() {
        let db = crate::reloadable_sqlite::in_memory_migrated().await;
        let mut data = DemoData::parse(DEMO).unwrap();
        let rider = &mut data.clubs[0].riders[0];
        rider.pair = true;
        rider.partner = Some("Niemand Unbekannt".into());
        rider.partner_name = None;
        let err = data.apply(&db, &data_dir()).await.unwrap_err();
        assert!(err.contains("Niemand Unbekannt"), "{err}");
    }

    #[tokio::test]
    async fn demo_groups_follow_the_group_rules() {
        let db = crate::reloadable_sqlite::in_memory_migrated().await;
        let mut data = DemoData::parse(DEMO).unwrap();
        // Emma Wagner already rides in a small group.
        let incomplete = data
            .groups
            .iter_mut()
            .find(|group| group.members.len() < 3)
            .unwrap();
        incomplete.members.push("Emma Wagner".into());
        let err = data.apply(&db, &data_dir()).await.unwrap_err();
        assert!(err.contains("„Emma Wagner“"), "{err}");
    }

    #[tokio::test]
    async fn fetched_songs_are_stored() {
        let db = crate::reloadable_sqlite::in_memory_migrated().await;
        let mut data = DemoData::parse(DEMO).unwrap();
        // No downloads in tests: one song is in the cache already, the
        // other's download fails.
        for act in &mut data.acts {
            act.song_url = None;
        }
        let cache = data_dir();
        std::fs::create_dir_all(&cache).unwrap();
        std::fs::write(cache.join("cached.mp3"), b"cached song").unwrap();
        let (cached, missing) = {
            let mut with_song = data.acts.iter_mut().filter(|act| act.song.is_some());
            let cached = with_song.next().unwrap();
            cached.song_url = Some("https://example.org/songs/cached.mp3".into());
            let missing = with_song.next().unwrap();
            missing.song_url = Some(format!("file://{}", cache.join("not-there.mp3").display()));
            (cached.song.clone(), missing.song.clone())
        };

        data.fetch_songs(&cache).unwrap();
        let missing_act = data.acts.iter().find(|act| act.song == missing).unwrap();
        assert_eq!(missing_act.song_source, None);
        assert!(!cache.join("not-there.mp3").exists());
        assert!(!cache.join("not-there.part").exists());

        let data_path = data_dir();
        data.apply(&db, &data_path).await.unwrap();
        let file: String =
            sqlx::query_scalar("SELECT song_file FROM acts WHERE song_file_name = ?")
                .bind(&cached)
                .fetch_one(&db)
                .await
                .unwrap();
        assert!(file.ends_with(".mp3"), "{file}");
        assert_eq!(
            std::fs::read(data_path.join("songs/uploaded").join(file)).unwrap(),
            b"cached song"
        );
        std::fs::remove_dir_all(data_path).unwrap();
        std::fs::remove_dir_all(cache).unwrap();
    }

    #[test]
    fn song_url_needs_a_file_name() {
        let mut data = DemoData::parse(DEMO).unwrap();
        for act in &mut data.acts {
            act.song_url = None;
        }
        data.acts[0].song_url = Some("https://example.org/".into());
        let cache = data_dir();
        let err = data.fetch_songs(&cache).unwrap_err();
        assert!(err.contains("https://example.org/"), "{err}");
        std::fs::remove_dir_all(cache).unwrap();
    }

    #[test]
    fn tone_has_a_valid_wav_header() {
        let wav = tone_wav(440.0, 1);
        assert_eq!(&wav[..4], b"RIFF");
        assert_eq!(wav.len(), 44 + 8000 * 2);
    }
}
