//! The part of the hub's state that survives a restart (ADR 0045): what is
//! stored, when that is out of date, and its SQL.

use time::OffsetDateTime;

use super::{Playback, PlaybackState, PlayerKind, PlayerStatus};
use crate::{
    ids::{ActId, ConnectionId, PlayerId},
    reloadable_sqlite::begin_write,
};

/// A report this many seconds off the stored position, moved on by the time
/// that passed, is stored: the song was sought or stalled.
const DRIFT: f64 = 2.0;

#[derive(Debug, Clone)]
pub(super) struct Stored {
    pub volume: f64,
    pub active: Option<PlayerId>,
    pub players: Vec<StoredPlayer>,
    pub cue: Option<StoredSong>,
    /// `Some(None)`: unload once the music stops.
    pub pending: Option<Option<StoredSong>>,
    pub local: Vec<StoredLocal>,
}

#[derive(Debug, Clone)]
pub(super) struct StoredPlayer {
    pub id: PlayerId,
    pub kind: PlayerKind,
    pub name: String,
    /// Its volume is not stored: the hub's is.
    pub status: PlayerStatus,
    /// When `status.position` was true.
    pub at: OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct StoredSong {
    pub act_id: ActId,
    pub file: String,
    pub original: bool,
}

#[derive(Debug, Clone)]
pub(super) struct StoredLocal {
    pub connection: ConnectionId,
    /// Its volume is not stored.
    pub playback: Playback,
    pub at: OffsetDateTime,
}

/// Where a song reported as playing at `position` is `seconds` later, and
/// whether it still plays then.
pub(super) fn after(
    state: PlaybackState,
    position: f64,
    duration: Option<f64>,
    seconds: f64,
) -> (PlaybackState, f64) {
    let position = moved_on(state, position, duration, seconds);
    if state == PlaybackState::Playing && duration == Some(position) {
        return (PlaybackState::Ended, position);
    }
    (state, position)
}

/// Where a song reported at `position` is `seconds` later.
fn moved_on(state: PlaybackState, position: f64, duration: Option<f64>, seconds: f64) -> f64 {
    if state != PlaybackState::Playing {
        return position;
    }
    let position = position + seconds.max(0.0);
    duration.map_or(position, |end| position.min(end))
}

impl Stored {
    /// Whether storing `now` over `self` would change nothing worth a write.
    pub fn covers(&self, now: &Self) -> bool {
        self.volume == now.volume
            && self.active == now.active
            && self.cue == now.cue
            && self.pending == now.pending
            && self.players.len() == now.players.len()
            && self.players.iter().zip(&now.players).all(|(old, new)| {
                let (a, b) = (&old.status, &new.status);
                old.id == new.id
                    && old.kind == new.kind
                    && old.name == new.name
                    && (a.state, a.duration, &a.file, &a.error, a.unlocked)
                        == (b.state, b.duration, &b.file, &b.error, b.unlocked)
                    && (moved_on(
                        a.state,
                        a.position,
                        a.duration,
                        (new.at - old.at).as_seconds_f64(),
                    ) - b.position)
                        .abs()
                        <= DRIFT
            })
            && self.local.len() == now.local.len()
            && self.local.iter().zip(&now.local).all(|(old, new)| {
                let (a, b) = (&old.playback, &new.playback);
                old.connection == new.connection
                    && (a.act_id, a.original, a.state, a.duration)
                        == (b.act_id, b.original, b.state, b.duration)
                    && (moved_on(
                        a.state,
                        a.position,
                        a.duration,
                        (new.at - old.at).as_seconds_f64(),
                    ) - b.position)
                        .abs()
                        <= DRIFT
            })
    }
}

pub(super) async fn load(db: &sqlx::SqlitePool) -> Result<Stored, sqlx::Error> {
    let mut tx = db.begin().await?;
    let volume = sqlx::query_scalar!(r#"SELECT volume as "volume: f64" FROM hub"#)
        .fetch_optional(&mut *tx)
        .await?
        .unwrap_or(1.0);
    let rows = sqlx::query!(
        r#"SELECT id as "id!: PlayerId", kind as "kind: PlayerKind", name,
            active as "active: bool", state as "state: PlaybackState",
            position as "position: f64", position_at as "position_at: OffsetDateTime",
            duration as "duration: f64", file, error, unlocked as "unlocked: bool"
        FROM players ORDER BY rowid"#
    )
    .fetch_all(&mut *tx)
    .await?;
    let active = rows.iter().find(|row| row.active).map(|row| row.id);
    let players = rows
        .into_iter()
        .map(|row| StoredPlayer {
            id: row.id,
            kind: row.kind,
            name: row.name,
            status: PlayerStatus {
                state: row.state,
                position: row.position,
                duration: row.duration,
                volume,
                file: row.file,
                error: row.error,
                unlocked: row.unlocked,
            },
            at: row.position_at,
        })
        .collect();
    let mut cue = None;
    let mut pending = None;
    for row in sqlx::query!(
        r#"SELECT slot, act_id as "act_id: ActId", file, original as "original: bool"
        FROM hub_songs"#
    )
    .fetch_all(&mut *tx)
    .await?
    {
        let song = row.act_id.zip(row.file).map(|(act_id, file)| StoredSong {
            act_id,
            file,
            original: row.original,
        });
        if row.slot == "cue" {
            cue = song;
        } else {
            pending = Some(song);
        }
    }
    let local = sqlx::query!(
        r#"SELECT connection_id as "connection!: ConnectionId", act_id as "act_id: ActId",
            original as "original: bool", state as "state: PlaybackState",
            position as "position: f64", position_at as "position_at: OffsetDateTime",
            duration as "duration: f64"
        FROM local_playback"#
    )
    .fetch_all(&mut *tx)
    .await?
    .into_iter()
    .map(|row| StoredLocal {
        connection: row.connection,
        playback: Playback {
            act_id: row.act_id,
            original: row.original,
            state: row.state,
            position: row.position,
            duration: row.duration,
            volume: None,
        },
        at: row.position_at,
    })
    .collect();
    Ok(Stored {
        volume,
        active,
        players,
        cue,
        pending,
        local,
    })
}

/// Replaces the stored state with `state`. A song or report of an act that
/// was deleted meanwhile must not fail the rest.
pub(super) async fn save(db: &sqlx::SqlitePool, state: &Stored) -> Result<(), sqlx::Error> {
    let mut tx = begin_write(db).await?;
    sqlx::query!(
        "INSERT INTO hub (id, volume) VALUES (1, ?1) ON CONFLICT (id) DO UPDATE SET volume = ?1",
        state.volume
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query!("DELETE FROM players")
        .execute(&mut *tx)
        .await?;
    for player in &state.players {
        let active = state.active == Some(player.id);
        let status = &player.status;
        // What a player reports is not ours to trust.
        let position = status.position.max(0.0);
        sqlx::query!(
            "INSERT INTO players (id, kind, name, active, state, position, position_at, duration,
                file, error, unlocked)
            VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            player.id,
            player.kind,
            player.name,
            active,
            status.state,
            position,
            player.at,
            status.duration,
            status.file,
            status.error,
            status.unlocked,
        )
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query!("DELETE FROM hub_songs")
        .execute(&mut *tx)
        .await?;
    let pending = state
        .pending
        .as_ref()
        .map(|song| ("pending", song.as_ref()));
    let cue = state.cue.as_ref().map(|song| ("cue", Some(song)));
    for (slot, song) in cue.into_iter().chain(pending) {
        match song {
            Some(song) => {
                sqlx::query!(
                    "INSERT INTO hub_songs (slot, act_id, file, original)
                    SELECT ?, id, ?, ? FROM acts WHERE id = ?",
                    slot,
                    song.file,
                    song.original,
                    song.act_id
                )
                .execute(&mut *tx)
                .await?;
            }
            None => {
                sqlx::query!("INSERT INTO hub_songs (slot) VALUES (?)", slot)
                    .execute(&mut *tx)
                    .await?;
            }
        }
    }
    sqlx::query!("DELETE FROM local_playback")
        .execute(&mut *tx)
        .await?;
    for report in &state.local {
        let playback = &report.playback;
        let position = playback.position.max(0.0);
        sqlx::query!(
            "INSERT INTO local_playback (connection_id, act_id, original, state, position,
                position_at, duration)
            VALUES (?, (SELECT id FROM acts WHERE id = ?), ?, ?, ?, ?, ?)",
            report.connection,
            playback.act_id,
            playback.original,
            playback.state,
            position,
            report.at,
            playback.duration,
        )
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await
}
