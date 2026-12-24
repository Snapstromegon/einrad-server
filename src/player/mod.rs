//! Remote music playback: the music control (a *controller*) drives a
//! *player* on another device over a websocket (`/api/ws/player`), or the
//! server's own sound card (the server player, cargo feature `local-audio`).
//!
//! The [`PlayerHub`] keeps the shared state: the connected players, the
//! active one, the cued song and the volume. Only the active player gets
//! playback commands; every player gets the songs coming up, so it can load
//! them in advance. "Weiter" in the timeplan cues the song of the act at
//! turn, if it has one, but never starts it: the operator starts the music.
//!
//! A player that loses its connection stays for [`RECONNECT_GRACE`], marked
//! disconnected, and comes back with the same id (`?id=`): it keeps its
//! active status and gets the volume and the cue again. While it is away,
//! playback commands are refused; the volume and the cue are kept for it. A
//! controller can remove it before that.
//!
//! Players, the selection, the loaded songs and the volume are stored, so a
//! restarted server knows them again (ADR 0045). The hub acts first and
//! stores afterwards, in the background: no command waits for it, and a
//! failing database stops no music. A restored player counts as disconnected
//! until it is back.
//!
//! For award ceremonies the controllers share a queue of act songs, played on
//! demand: on the active player through the hub, or by a music control in
//! its own browser.
//! The queue is stored in the database and read back at startup; the hub
//! only holds the last copy it read.
//!
//! The queue also holds the acts of the award groups; what the info board's
//! ceremony screen shows is in the database too (see `crate::awards`). The hub
//! passes both on to the controllers.

use crate::act_format::ActFormat;
use crate::awards::{self, Awards};
use crate::ids::{ActId, AwardGroupId, ConnectionId, PlayerId, QueueEntryId};
use std::{
    collections::BTreeMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use tokio::sync::{Notify, broadcast, mpsc};
use tracing::{info, warn};
use utoipa::ToSchema;

use crate::{
    http_server::extractor::auth::Auth,
    http_server::routes::{
        http_types::ActParticipant,
        query::predict_timeplan::{TimeplanItemStatus, predict},
    },
    live::{Event, LiveBus, Topic},
    normalize::NormalizationStatus,
    reloadable_sqlite::{ReloadableSqlite, begin_write},
    roles::Permission,
    timeplan::{Audience, mark_music_started},
};

#[cfg(feature = "local-audio")]
pub mod audio;
#[cfg(feature = "player-client")]
pub mod client;
#[cfg(feature = "local-audio")]
pub mod local;
mod store;
pub mod ws;

use store::{Stored, StoredLocal, StoredPlayer, StoredSong};

/// How many upcoming songs the players load in advance.
const PREFETCH: usize = 3;

/// How long a player that lost its connection keeps its place, and its
/// active status, for a reconnect.
pub const RECONNECT_GRACE: Duration = Duration::from_secs(20);
/// How often the server pings a websocket.
pub const PING_EVERY: Duration = Duration::from_secs(10);
/// A websocket that sent nothing for this long, not even a pong, is closed.
pub const IDLE_TIMEOUT: Duration = Duration::from_secs(30);

/// How long a music control's report of its own playback counts, as a
/// backstop: a closed connection drops its report at once. Music controls
/// report every second, also from a hidden tab, but browsers slow the timers
/// of a tab that is hidden and silent for minutes to once a minute.
const LOCAL_PLAYBACK_FRESH: Duration = Duration::from_secs(75);

/// The hub stores its state once nothing changed for this long, so a dragged
/// volume slider is written once: a write holds up the reads of commands.
const STORE_AFTER: Duration = Duration::from_millis(250);
/// How long it waits to try again after the database failed.
const STORE_RETRY: Duration = Duration::from_secs(5);

/// The timeouts of remote playback; the tests shorten them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timing {
    pub reconnect_grace: Duration,
    pub ping_every: Duration,
    pub idle_timeout: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            reconnect_grace: RECONNECT_GRACE,
            ping_every: PING_EVERY,
            idle_timeout: IDLE_TIMEOUT,
        }
    }
}

/// A song as the players load it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct Song {
    pub act_id: ActId,
    /// The file in the data directory.
    pub file: String,
    /// Where web players load it from, e.g. `/api/query/get_song?file=<file>`.
    pub url: String,
    /// The act, e.g. "Sternenstaub – Anna Muster".
    pub label: String,
    /// The original upload instead of the normalized copy.
    pub original: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(rename_all = "snake_case")]
pub enum PlaybackState {
    /// Nothing cued.
    Idle,
    Loading,
    /// Cued and ready to start.
    Ready,
    Playing,
    Paused,
    /// The song played to its end.
    Ended,
    Error,
}

impl PlaybackState {
    /// Playing, or paused mid-song: the next song from the timeplan waits.
    fn holds_song(self) -> bool {
        matches!(self, Self::Playing | Self::Paused)
    }

    /// Stopped, over or failed: a waiting song may take over. Not while it
    /// is loading, playing or paused.
    fn takes_next(self) -> bool {
        matches!(self, Self::Idle | Self::Ready | Self::Ended | Self::Error)
    }
}

/// What plays: an act's song, its state and position. A music control
/// reports it for its own browser; [`PlayerHub::playback`] tells it the
/// moderation screen.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct Playback {
    /// The act whose song is loaded, if any.
    pub act_id: Option<ActId>,
    /// The original upload instead of the normalized copy.
    pub original: bool,
    pub state: PlaybackState,
    /// In seconds.
    pub position: f64,
    /// In seconds, once known.
    pub duration: Option<f64>,
    /// 0–1, once known.
    pub volume: Option<f64>,
}

impl Playback {
    /// As `viewer` may read it: without the volume unless they control the
    /// music. Whether they may read it at all is [`Permission::ViewPlayback`].
    #[must_use]
    pub fn seen_by(mut self, viewer: &Auth) -> Self {
        if !viewer.can(Permission::ControlMusic) {
            self.volume = None;
        }
        self
    }

    const IDLE: Self = Self {
        act_id: None,
        original: false,
        state: PlaybackState::Idle,
        position: 0.0,
        duration: None,
        volume: None,
    };
}

/// What a player reports about itself.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct PlayerStatus {
    pub state: PlaybackState,
    /// In seconds.
    pub position: f64,
    /// In seconds, once known.
    pub duration: Option<f64>,
    /// 0–1.
    pub volume: f64,
    /// The loaded song's file.
    pub file: Option<String>,
    pub error: Option<String>,
    /// Web players: whether audio was unlocked by a click (autoplay policy).
    pub unlocked: bool,
}

impl Default for PlayerStatus {
    fn default() -> Self {
        Self {
            state: PlaybackState::Idle,
            position: 0.0,
            duration: None,
            volume: 1.0,
            file: None,
            error: None,
            unlocked: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(rename_all = "snake_case")]
pub enum PlayerKind {
    /// The web player page (`/player`).
    Web,
    /// The server's own sound card.
    Server,
    /// The command-line player `cup-player` on another computer.
    Cli,
}

#[derive(Debug, Clone, PartialEq, Serialize, ToSchema)]
pub struct PlayerInfo {
    pub id: PlayerId,
    pub name: String,
    pub kind: PlayerKind,
    /// False while the connection is lost: the player stays for a while in
    /// case it comes back. Its status is the last one it reported.
    pub connected: bool,
    pub status: PlayerStatus,
}

/// Where a queue entry is in its playback.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(rename_all = "snake_case")]
pub enum QueueState {
    Queued,
    /// On the active player. At most one entry plays or is paused.
    Playing,
    Paused,
    /// Played to its end, stopped, replaced by another entry, or marked by a
    /// music control that played it in its own browser.
    Played,
}

impl QueueState {
    /// The state of the entry that plays, for what its player reported.
    fn from_playback(state: PlaybackState) -> Option<Self> {
        match state {
            PlaybackState::Playing => Some(Self::Playing),
            PlaybackState::Paused => Some(Self::Paused),
            PlaybackState::Ended => Some(Self::Played),
            _ => None,
        }
    }
}

/// The state every controller sees.
#[derive(Debug, Clone, PartialEq, Serialize, ToSchema)]
pub struct HubState {
    pub players: Vec<PlayerInfo>,
    pub active_player: Option<PlayerId>,
    /// The song on the active player.
    pub cue: Option<Song>,
    /// The next song from the timeplan, waiting until the active player stops
    /// playing the current one.
    pub pending_cue: Option<Song>,
    /// 0–1, applied to the active player.
    pub volume: f64,
    /// The award ceremony: queue, groups and screen.
    #[serde(flatten)]
    pub awards: Awards,
}

/// Controller → server.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ControllerMessage {
    /// `None` plays in the music control's own browser again.
    SelectPlayer {
        player_id: Option<PlayerId>,
    },
    /// Loads the act's song: the original where the act is set to play it
    /// (`acts.use_original_song`).
    Cue {
        act_id: ActId,
    },
    Play,
    Pause,
    /// Stops and rewinds the cued song.
    Stop,
    /// Removes a player that lost its connection, without waiting for it to
    /// come back; if it was the active one, nothing plays remotely. If it
    /// does come back, it's a new player.
    RemovePlayer {
        player_id: PlayerId,
    },
    Seek {
        position: f64,
    },
    Volume {
        volume: f64,
    },
    /// What the music control plays in its own browser, for the moderation
    /// screen; sent every second, also while it shows no song. The websocket
    /// hands it to [`PlayerHub::local_playback`] with its connection.
    LocalPlayback(Playback),
    /// Adds an act's song to the end of the award ceremony queue: the original
    /// where the act is set to play it (`acts.use_original_song`). With a
    /// group, the act joins it, also without music.
    QueueAdd {
        act_id: ActId,
        #[serde(default)]
        group_id: Option<AwardGroupId>,
    },
    QueueRemove {
        id: QueueEntryId,
    },
    /// Moves an entry to position `to` (0 is the first).
    QueueMove {
        id: QueueEntryId,
        to: usize,
    },
    /// Plays the entry on the active player: loads and starts it, stopping
    /// what plays.
    QueuePlay {
        id: QueueEntryId,
    },
    /// Marks the entry as played, e.g. after the music control played it in
    /// its own browser.
    QueuePlayed {
        id: QueueEntryId,
    },
    /// Removes the songs outside the groups.
    QueueClear,
}

/// Server → controller.
#[derive(Debug, Clone, PartialEq, Serialize, ToSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ToController {
    State(Box<HubState>),
    Error { message: String },
}

/// Player → server.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PlayerMessage {
    Status(PlayerStatus),
}

/// Server → player.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ToPlayer {
    /// Whether this player is the one that plays.
    Active {
        active: bool,
    },
    /// Load the song, ready to start; stops what is playing. Also sent again
    /// after a reconnect: a player that still plays this song keeps playing.
    Cue {
        song: Song,
    },
    /// Unload the song.
    Clear,
    Play,
    Pause,
    Stop,
    Seek {
        position: f64,
    },
    Volume {
        volume: f64,
    },
    /// Songs coming up, to load in advance.
    Prefetch {
        songs: Vec<Song>,
    },
}

/// A player's connection, from [`PlayerHub::register`].
pub struct PlayerConnection {
    pub id: PlayerId,
    /// Tells this connection apart from a later one of the same player.
    pub serial: u64,
    /// The player's commands. Ends when a newer connection of the same
    /// player takes over, or when the player is removed.
    pub commands: mpsc::UnboundedReceiver<ToPlayer>,
}

struct PlayerEntry {
    info: PlayerInfo,
    /// Commands sent while the player is disconnected are lost.
    sender: mpsc::UnboundedSender<ToPlayer>,
    /// The serial of the player's latest connection.
    serial: u64,
    /// When the player last reported its status.
    reported_at: std::time::Instant,
    /// Read from the database and not heard from since: until it reports
    /// what it plays, the stored song stays back.
    restored: bool,
}

/// What a music control said it plays in its own browser.
struct LocalReport {
    playback: Playback,
    at: std::time::Instant,
    /// Read from the database; its connection ended with the old server.
    restored: bool,
}

struct Inner {
    players: Vec<PlayerEntry>,
    active: Option<PlayerId>,
    cue: Option<Song>,
    /// The cue to come once the active player stops playing; `Some(None)`
    /// unloads its song then.
    pending_cue: Option<Option<Song>>,
    volume: f64,
    /// `None` until worked out for the first player or timeplan step.
    prefetch: Option<Vec<Song>>,
    /// The act whose song the active player was told to play, the song's
    /// position and the time then; see [`PlayerHub::track_music_start`].
    music_start: Option<(ActId, f64, std::time::Instant)>,
    /// What each music control plays in its own browser, by connection.
    local_playback: BTreeMap<ConnectionId, LocalReport>,
    /// The award ceremony as last read from the database, which holds it (see
    /// [`PlayerHub::refresh_queue`]).
    awards: Awards,
    next_serial: u64,
    timing: Timing,
}

/// The shared state of remote playback; see the module docs.
pub struct PlayerHub {
    db: ReloadableSqlite,
    live: LiveBus,
    inner: Mutex<Inner>,
    /// What the last live event said plays, before the elapsed time.
    told: Mutex<Playback>,
    /// Held while a queue change is written and read back, so this instance
    /// publishes the queue in the order the database got it.
    queue_lock: tokio::sync::Mutex<()>,
    /// Counts the player reports that update the queue, see
    /// [`Self::follow_queue`].
    queue_reports: AtomicU64,
    /// The runtime, for queue updates that a player's status report (maybe
    /// from the server player's thread) starts.
    runtime: Option<tokio::runtime::Handle>,
    controllers: broadcast::Sender<HubState>,
    /// Woken by every change; see [`Self::restore`].
    changed: Arc<Notify>,
    /// What the database holds, `None` if unknown. Held while writing, so
    /// the last write is always the newest state.
    stored: tokio::sync::Mutex<Option<Stored>>,
}

impl PlayerHub {
    pub fn new(db: ReloadableSqlite, live: LiveBus) -> Arc<Self> {
        Arc::new(Self {
            db,
            live,
            told: Mutex::new(Playback::IDLE),
            inner: Mutex::new(Inner {
                players: vec![],
                active: None,
                cue: None,
                pending_cue: None,
                volume: 1.0,
                prefetch: None,
                music_start: None,
                local_playback: BTreeMap::new(),
                awards: Awards::default(),
                next_serial: 0,
                timing: Timing::default(),
            }),
            queue_lock: tokio::sync::Mutex::new(()),
            queue_reports: AtomicU64::new(0),
            runtime: tokio::runtime::Handle::try_current().ok(),
            controllers: broadcast::channel(64).0,
            changed: Arc::default(),
            stored: tokio::sync::Mutex::new(None),
        })
    }

    /// Reads the stored player state, then keeps storing it. For the start of
    /// the server, before anything connects: every player counts as
    /// disconnected, and is removed if it isn't back within the reconnect
    /// grace.
    pub async fn restore(self: &Arc<Self>) -> Result<(), sqlx::Error> {
        let db = self.db.get().await.clone();
        let stored = store::load(&db).await?;
        let cue = match stored.cue {
            Some(song) => self.restored_song(song).await?,
            None => None,
        };
        let pending_cue = match stored.pending {
            Some(Some(song)) => Some(self.restored_song(song).await?),
            Some(None) => Some(None),
            None => None,
        };
        let (grace, waiting) = {
            let mut inner = self.lock();
            let now = OffsetDateTime::now_utc();
            for player in stored.players {
                let mut status = player.status;
                // The server player's music ended with the old process.
                let server = player.kind == PlayerKind::Server;
                if server {
                    status.state = PlaybackState::Idle;
                    status.position = 0.0;
                    status.file = None;
                } else {
                    (status.state, status.position) = store::after(
                        status.state,
                        status.position,
                        status.duration,
                        (now - player.at).as_seconds_f64(),
                    );
                }
                inner.players.push(PlayerEntry {
                    info: PlayerInfo {
                        id: player.id,
                        name: player.name,
                        kind: player.kind,
                        connected: false,
                        status,
                    },
                    // Nobody listens: it is away.
                    sender: mpsc::unbounded_channel().0,
                    serial: 0,
                    reported_at: std::time::Instant::now(),
                    restored: !server,
                });
            }
            inner.active = stored.active;
            inner.volume = stored.volume;
            inner.cue = cue;
            inner.pending_cue = pending_cue;
            if !Self::active_holds_song(&inner) {
                Self::release_pending_cue(&mut inner);
            }
            for report in stored.local {
                let mut playback = report.playback;
                (playback.state, playback.position) = store::after(
                    playback.state,
                    playback.position,
                    playback.duration,
                    (now - report.at).as_seconds_f64(),
                );
                inner.local_playback.insert(
                    report.connection,
                    LocalReport {
                        playback,
                        at: std::time::Instant::now(),
                        restored: true,
                    },
                );
            }
            self.publish(&inner);
            let waiting: Vec<PlayerId> = inner.players.iter().map(|p| p.info.id).collect();
            (inner.timing.reconnect_grace, waiting)
        };
        let hub = Arc::downgrade(self);
        tokio::spawn(async move {
            tokio::time::sleep(grace).await;
            let Some(hub) = hub.upgrade() else { return };
            for id in waiting {
                hub.remove_if_gone(id, 0);
            }
            let mut inner = hub.lock();
            inner.local_playback.retain(|_, report| !report.restored);
            hub.publish_playback(&inner);
        });

        let hub = Arc::downgrade(self);
        let changed = self.changed.clone();
        tokio::spawn(async move {
            loop {
                changed.notified().await;
                let Some(hub) = hub.upgrade() else { return };
                let mut before = Self::to_store(&hub.lock());
                loop {
                    tokio::time::sleep(STORE_AFTER).await;
                    let now = Self::to_store(&hub.lock());
                    if before.covers(&now) {
                        break;
                    }
                    before = now;
                }
                if let Err(e) = hub.store().await {
                    warn!("Couldn't store the player state: {e}");
                    tokio::time::sleep(STORE_RETRY).await;
                    changed.notify_one();
                }
            }
        });
        Ok(())
    }

    /// The stored song with its label; `None` if its act is gone.
    async fn restored_song(&self, song: StoredSong) -> Result<Option<Song>, sqlx::Error> {
        Ok(self.act_label(song.act_id).await?.map(|label| Song {
            act_id: song.act_id,
            url: song_url(&song.file),
            file: song.file,
            label,
            original: song.original,
        }))
    }

    /// Writes the player state, unless the database holds it already. The hub
    /// does this by itself after a change, once [`Self::restore`] ran.
    pub async fn store(&self) -> Result<(), sqlx::Error> {
        let mut stored = self.stored.lock().await;
        let now = Self::to_store(&self.lock());
        if stored.as_ref().is_some_and(|stored| stored.covers(&now)) {
            return Ok(());
        }
        let db = self.db.get().await.clone();
        store::save(&db, &now).await?;
        *stored = Some(now);
        Ok(())
    }

    /// The database was swapped: what it holds is not what this server
    /// stored, so that is written again, and its award ceremony queue is read.
    pub async fn database_replaced(&self) {
        *self.stored.lock().await = None;
        self.changed.notify_one();
        if let Err(e) = self.load_queue().await {
            warn!("Couldn't read the award ceremony queue of the new database: {e}");
        }
    }

    fn to_store(inner: &Inner) -> Stored {
        let now = OffsetDateTime::now_utc();
        let song = |song: &Song| StoredSong {
            act_id: song.act_id,
            file: song.file.clone(),
            original: song.original,
        };
        Stored {
            volume: inner.volume,
            active: inner.active,
            players: inner
                .players
                .iter()
                .map(|player| StoredPlayer {
                    id: player.info.id,
                    kind: player.info.kind,
                    name: player.info.name.clone(),
                    status: player.info.status.clone(),
                    at: now - player.reported_at.elapsed(),
                })
                .collect(),
            cue: inner.cue.as_ref().map(song),
            pending: inner.pending_cue.as_ref().map(|cue| cue.as_ref().map(song)),
            local: inner
                .local_playback
                .iter()
                .map(|(connection, report)| StoredLocal {
                    connection: *connection,
                    playback: report.playback,
                    at: now - report.at.elapsed(),
                })
                .collect(),
        }
    }

    /// Reads the award ceremony from the database into the hub, at startup
    /// and after a change made elsewhere, and tells the controllers.
    pub async fn load_queue(&self) -> Result<(), sqlx::Error> {
        let _guard = self.queue_lock.lock().await;
        self.refresh_queue().await
    }

    /// Reads the award ceremony from the database and publishes it. The caller
    /// holds `queue_lock`.
    async fn refresh_queue(&self) -> Result<(), sqlx::Error> {
        let db = self.db.get().await.clone();
        let awards = awards::load(&mut *db.acquire().await?).await?;
        let mut inner = self.lock();
        inner.awards = awards;
        self.publish(&inner);
        Ok(())
    }

    /// Runs one queue change in a write transaction, then publishes the queue
    /// the database holds.
    async fn change_queue(
        &self,
        change: impl AsyncFnOnce(&mut sqlx::SqliteConnection) -> Result<(), sqlx::Error>,
    ) -> Result<(), String> {
        let _guard = self.queue_lock.lock().await;
        let db = self.db.get().await.clone();
        let mut tx = begin_write(&db).await.map_err(|e| e.to_string())?;
        change(&mut tx).await.map_err(|e| e.to_string())?;
        tx.commit().await.map_err(|e| e.to_string())?;
        self.refresh_queue().await.map_err(|e| e.to_string())
    }

    pub fn timing(&self) -> Timing {
        self.lock().timing
    }

    /// Shorter timeouts, for the tests. They apply to connections opened and
    /// players disconnected after this.
    pub fn set_timing(&self, timing: Timing) {
        self.lock().timing = timing;
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn snapshot(inner: &Inner) -> HubState {
        HubState {
            players: inner.players.iter().map(|p| p.info.clone()).collect(),
            active_player: inner.active,
            cue: inner.cue.clone(),
            pending_cue: inner.pending_cue.clone().flatten(),
            volume: inner.volume,
            awards: inner.awards.clone(),
        }
    }

    fn publish(&self, inner: &Inner) {
        // No controller connected is fine.
        let _ = self.controllers.send(Self::snapshot(inner));
        self.publish_playback(inner);
    }

    /// Sends a live event if what plays differs from the last one, so as
    /// often as the players and music controls report while a song plays.
    fn publish_playback(&self, inner: &Inner) {
        self.changed.notify_one();
        let reported = Self::reported(inner);
        let playback = reported.map_or(Playback::IDLE, |(playback, _)| playback);
        let mut told = self.told.lock().unwrap_or_else(|e| e.into_inner());
        if *told != playback {
            *told = playback;
            self.live
                .publish(Event::Playback(Self::as_of_now(reported)));
        }
    }

    fn send_active(inner: &Inner, message: ToPlayer) {
        if let Some(player) = inner
            .players
            .iter()
            .find(|p| Some(p.info.id) == inner.active)
        {
            let _ = player.sender.send(message);
        }
    }

    /// Sets the songs coming up and sends them to every player.
    fn set_prefetch(inner: &mut Inner, songs: Vec<Song>) {
        for player in &inner.players {
            let _ = player.sender.send(ToPlayer::Prefetch {
                songs: songs.clone(),
            });
        }
        inner.prefetch = Some(songs);
    }

    /// An id for a new controller connection, for
    /// [`Self::local_playback`] and [`Self::controller_gone`].
    pub fn controller_connected(&self) -> ConnectionId {
        ConnectionId::new()
    }

    /// What the music control on `controller` plays in its own browser.
    pub fn local_playback(&self, controller: ConnectionId, playback: Playback) {
        let mut inner = self.lock();
        // A music control is back, so what was read from the database is old.
        inner.local_playback.retain(|_, report| !report.restored);
        inner.local_playback.insert(
            controller,
            LocalReport {
                playback,
                at: std::time::Instant::now(),
                restored: false,
            },
        );
        self.publish_playback(&inner);
    }

    /// Forgets what the closed controller connection played.
    pub fn controller_gone(&self, controller: ConnectionId) {
        let mut inner = self.lock();
        inner.local_playback.remove(&controller);
        self.publish_playback(&inner);
    }

    /// The current state and the updates after it.
    pub fn subscribe(&self) -> (HubState, broadcast::Receiver<HubState>) {
        let inner = self.lock();
        (Self::snapshot(&inner), self.controllers.subscribe())
    }

    /// Adds a player, or connects a known one again: `id` is the player's id
    /// from its last connection. A new player starts inactive. A known one
    /// keeps whether it is active, and its previous connection ends; as the active
    /// player it gets the volume and the cue again. A missing or unknown id,
    /// or one of a player of another kind, gets a fresh id. There is one
    /// server player, known without its id.
    pub async fn register(
        &self,
        id: Option<PlayerId>,
        name: String,
        kind: PlayerKind,
    ) -> PlayerConnection {
        self.load_prefetch().await;
        let (sender, commands) = mpsc::unbounded_channel();
        let mut inner = self.lock();
        inner.next_serial += 1;
        let serial = inner.next_serial;
        let known = inner
            .players
            .iter_mut()
            .find(|p| p.info.kind == kind && (kind == PlayerKind::Server || Some(p.info.id) == id));
        let id = match known {
            Some(player) => {
                info!("Player {name:?} ({kind:?}) reconnected");
                player.info.name = name;
                player.info.connected = true;
                // Ends the commands of the previous connection.
                player.sender = sender.clone();
                player.serial = serial;
                player.reported_at = std::time::Instant::now();
                player.info.id
            }
            None => {
                let id = id
                    .filter(|id| !id.0.is_nil() && !inner.players.iter().any(|p| p.info.id == *id))
                    .unwrap_or_else(PlayerId::new);
                info!("Player {name:?} ({kind:?}) connected");
                inner.players.push(PlayerEntry {
                    info: PlayerInfo {
                        id,
                        name,
                        kind,
                        connected: true,
                        status: PlayerStatus::default(),
                    },
                    sender: sender.clone(),
                    serial,
                    reported_at: std::time::Instant::now(),
                    restored: false,
                });
                id
            }
        };
        let active = inner.active == Some(id);
        // A restored player says first what it plays; see [`Self::status`].
        let restored = inner.players.iter().any(|p| p.info.id == id && p.restored);
        let _ = sender.send(ToPlayer::Active { active });
        let _ = sender.send(ToPlayer::Prefetch {
            songs: inner.prefetch.clone().unwrap_or_default(),
        });
        if active {
            // What it missed while away.
            let _ = sender.send(ToPlayer::Volume {
                volume: inner.volume,
            });
            if !restored {
                let _ = sender.send(Self::cue_message(inner.cue.clone()));
            }
        }
        self.publish(&inner);
        PlayerConnection {
            id,
            serial,
            commands,
        }
    }

    /// Something was done to the music since the restart: that beats what the
    /// active player still plays when it returns, as after any lost
    /// connection.
    fn overrule_returning_player(inner: &mut Inner) {
        let active = inner.active;
        if let Some(player) = inner.players.iter_mut().find(|p| Some(p.info.id) == active) {
            player.restored = false;
        }
    }

    /// The connection `serial` of a player closed: the player stays, marked
    /// disconnected, and is removed if it isn't back within the reconnect
    /// grace. Nothing happens if a newer connection took over already.
    pub fn disconnected(self: &Arc<Self>, id: PlayerId, serial: u64) {
        let grace = {
            let mut inner = self.lock();
            let Some(player) = inner
                .players
                .iter_mut()
                .find(|p| p.info.id == id && p.serial == serial)
            else {
                return;
            };
            info!("Player {:?} lost its connection", player.info.name);
            player.info.connected = false;
            self.publish(&inner);
            inner.timing.reconnect_grace
        };
        let hub = Arc::downgrade(self);
        tokio::spawn(async move {
            tokio::time::sleep(grace).await;
            if let Some(hub) = hub.upgrade() {
                hub.remove_if_gone(id, serial);
            }
        });
    }

    /// Removes a player that is still disconnected since its connection
    /// `serial` closed.
    fn remove_if_gone(&self, id: PlayerId, serial: u64) {
        let mut inner = self.lock();
        let gone = inner
            .players
            .iter()
            .any(|p| p.info.id == id && p.serial == serial && !p.info.connected);
        if gone {
            info!("Player {id} didn't come back");
            Self::remove(&mut inner, id);
            self.publish(&inner);
        }
    }

    /// Removes a player at once, e.g. the server player without a sound
    /// card; if it was the active one, nothing plays remotely.
    pub fn unregister(&self, id: PlayerId) {
        let mut inner = self.lock();
        Self::remove(&mut inner, id);
        self.publish(&inner);
    }

    fn remove(inner: &mut Inner, id: PlayerId) {
        inner.players.retain(|p| p.info.id != id);
        if inner.active == Some(id) {
            warn!("The active player is gone");
            inner.active = None;
            Self::release_pending_cue(inner);
        }
    }

    /// The active player stopped or left, so what waited for the current
    /// song to end becomes the cue; the next selected player loads it.
    /// Returns whether something waited.
    fn release_pending_cue(inner: &mut Inner) -> bool {
        let Some(cue) = inner.pending_cue.take() else {
            return false;
        };
        inner.cue = cue;
        true
    }

    /// What makes a player hold `cue`.
    fn cue_message(cue: Option<Song>) -> ToPlayer {
        cue.map_or(ToPlayer::Clear, |song| ToPlayer::Cue { song })
    }

    /// Records a player's status. A cue waiting for the song to finish is
    /// sent once the active player stopped: not while it plays, is paused
    /// mid-song or loads.
    pub fn status(self: &Arc<Self>, id: PlayerId, status: PlayerStatus) {
        let mut inner = self.lock();
        let Some(player) = inner.players.iter_mut().find(|p| p.info.id == id) else {
            return;
        };
        let takes_next = status.state.takes_next();
        let was_playing = player.info.status.state == PlaybackState::Playing;
        let changed_state = player.info.status.state != status.state;
        let reported = status.state;
        let reported_file = status.file.clone();
        player.info.status = status;
        player.reported_at = std::time::Instant::now();
        let restored = std::mem::take(&mut player.restored);
        if inner.active == Some(id) {
            self.track_music_start(&mut inner, id, was_playing);
            // A restored state may say what the player says, unhandled.
            if (changed_state || restored)
                && let Some(state) = QueueState::from_playback(reported)
                && let Some(song) = inner
                    .cue
                    .as_ref()
                    .filter(|s| Some(&s.file) == reported_file.as_ref())
            {
                self.follow_queue(song.act_id, state);
            }
        }
        if inner.active == Some(id) {
            let released = takes_next && Self::release_pending_cue(&mut inner);
            if restored && reported.holds_song() {
                // What it plays stays; another stored song waits for it.
                if inner.cue.as_ref().map(|s| &s.file) != reported_file.as_ref() {
                    let cue = inner.cue.take();
                    inner.pending_cue.get_or_insert(cue);
                }
            } else if released || restored {
                Self::send_active(&inner, Self::cue_message(inner.cue.clone()));
            }
        }
        self.publish(&inner);
    }

    /// Records when the active player's music of the cued act started, for
    /// the act timer. A web player reports "playing" as soon as it was told
    /// to, maybe still loading, so the start counts once the position moves,
    /// dated back by how far it moved, but never before "playing" (e.g. after
    /// a seek).
    fn track_music_start(&self, inner: &mut Inner, id: PlayerId, was_playing: bool) {
        let Some(status) = inner
            .players
            .iter()
            .find(|p| p.info.id == id)
            .map(|p| &p.info.status)
        else {
            return;
        };
        let cued = inner
            .cue
            .as_ref()
            .filter(|song| status.file.as_ref() == Some(&song.file))
            .map(|song| song.act_id);
        match (status.state == PlaybackState::Playing, cued) {
            (true, Some(act_id)) if !was_playing => {
                inner.music_start = Some((act_id, status.position, std::time::Instant::now()));
            }
            (true, Some(act_id)) => {
                if let Some((started, from, at)) = inner.music_start
                    && started == act_id
                    && status.position > from
                {
                    let seconds_ago = (status.position - from).min(at.elapsed().as_secs_f64());
                    inner.music_start = None;
                    self.music_started(act_id, seconds_ago);
                }
            }
            _ => inner.music_start = None,
        }
    }

    /// Moves the queue entry of `act_id` that plays or is paused to `state`,
    /// as the active player reported it. In the background, as `status`
    /// can't wait for the database.
    fn follow_queue(self: &Arc<Self>, act_id: ActId, state: QueueState) {
        let Some(runtime) = &self.runtime else { return };
        let hub = self.clone();
        let report = self.queue_reports.fetch_add(1, Ordering::SeqCst) + 1;
        runtime.spawn(async move {
            let result = hub
                .change_queue(async |tx| {
                    // The tasks may run out of order: only the latest report counts.
                    if hub.queue_reports.load(Ordering::SeqCst) != report {
                        return Ok(());
                    }
                    sqlx::query!(
                        "UPDATE award_queue_entries SET state = ? WHERE act_id = ? AND state IN ('playing', 'paused')",
                        state,
                        act_id
                    )
                    .execute(tx)
                    .await
                    .map(drop)
                })
                .await;
            if let Err(e) = result {
                warn!("Couldn't update the award ceremony queue: {e}");
            }
        });
    }

    /// Records the music start of `act_id` in the background, as `status`
    /// can't wait for the database.
    fn music_started(&self, act_id: ActId, seconds_ago: f64) {
        let db = self.db.clone();
        let live = self.live.clone();
        tokio::spawn(async move {
            let db = db.get().await.clone();
            match mark_music_started(&db, act_id, seconds_ago).await {
                Ok(true) => {
                    live.publish(Topic::Timeplan);
                    info!("Music of act {act_id} started");
                }
                Ok(false) => {}
                Err(e) => warn!("Couldn't record the music start of act {act_id}: {e}"),
            }
        });
    }

    /// What plays now, for the moderation screen: the song on the active
    /// player, or else what a music control plays in its own browser if it
    /// said so lately. With several music controls, one that plays goes
    /// first, then one with a song, then the latest report. The position
    /// moves on by the time since the report.
    pub fn playback(&self) -> Playback {
        Self::as_of_now(Self::reported(&self.lock()))
    }

    /// [`Self::playback`] as it was reported, and when; `None` if nothing
    /// is.
    fn reported(inner: &Inner) -> Option<(Playback, std::time::Instant)> {
        let active = inner
            .active
            .and_then(|id| inner.players.iter().find(|p| p.info.id == id));
        if let Some(player) = active {
            let status = &player.info.status;
            let cued = inner
                .cue
                .as_ref()
                .filter(|song| status.file.as_ref() == Some(&song.file));
            let playback = Playback {
                act_id: cued.map(|song| song.act_id),
                original: cued.is_some_and(|song| song.original),
                state: status.state,
                position: status.position,
                duration: status.duration,
                volume: Some(status.volume),
            };
            return Some((playback, player.reported_at));
        }
        inner
            .local_playback
            .values()
            .filter(|report| report.at.elapsed() < LOCAL_PLAYBACK_FRESH)
            .max_by_key(|report| {
                (
                    report.playback.state == PlaybackState::Playing,
                    report.playback.act_id.is_some(),
                    report.at,
                )
            })
            .map(|report| (report.playback, report.at))
    }

    fn as_of_now(reported: Option<(Playback, std::time::Instant)>) -> Playback {
        let Some((mut playback, reported_at)) = reported else {
            return Playback::IDLE;
        };
        if playback.state == PlaybackState::Playing {
            playback.position += reported_at.elapsed().as_secs_f64();
            if let Some(duration) = playback.duration {
                playback.position = playback.position.min(duration);
            }
        }
        playback
    }

    /// Whether any player, or a music control in its own browser (if it
    /// said so lately), is playing right now. The database restore waits for
    /// the music to stop.
    pub fn is_playing(&self) -> bool {
        let inner = self.lock();
        inner
            .players
            .iter()
            .any(|p| p.info.status.state == PlaybackState::Playing)
            || inner.local_playback.values().any(|report| {
                report.playback.state == PlaybackState::Playing
                    && report.at.elapsed() < LOCAL_PLAYBACK_FRESH
            })
    }

    /// Forgets what the hub knew of the old data after a database restore:
    /// the cue and the songs coming up. The award
    /// ceremony queue is read from the restored database. The players stay
    /// connected; they unload the song. The fresh state goes to the
    /// controllers, and the song of the restored timeplan is cued.
    pub async fn reset_after_restore(&self) {
        {
            let mut inner = self.lock();
            inner.cue = None;
            inner.pending_cue = None;
            inner.music_start = None;
            inner.local_playback.clear();
            Self::send_active(&inner, ToPlayer::Clear);
            Self::set_prefetch(&mut inner, vec![]);
            self.publish(&inner);
        }
        self.database_replaced().await;
        if let Err(e) = self.cue_from_timeplan().await {
            warn!("Couldn't cue the song after the database restore: {e}");
        }
    }

    /// The song of the act in the version chosen for it, from the database:
    /// the original upload or the normalized copy. `None` without music.
    async fn chosen_song(&self, act_id: ActId) -> Result<Option<Song>, sqlx::Error> {
        let db = self.db.get().await.clone();
        let original = sqlx::query_scalar("SELECT use_original_song FROM acts WHERE id = ?")
            .bind(act_id)
            .fetch_optional(&db)
            .await?
            .unwrap_or(false);
        self.song(act_id, original).await
    }

    /// Whether the active player plays or is paused mid-song, as it reported
    /// last; also while it is disconnected, as the music may go on.
    fn active_holds_song(inner: &Inner) -> bool {
        inner
            .players
            .iter()
            .any(|p| Some(p.info.id) == inner.active && p.info.status.state.holds_song())
    }

    fn active_is_away(&self) -> bool {
        let inner = self.lock();
        inner
            .players
            .iter()
            .any(|p| Some(p.info.id) == inner.active && !p.info.connected)
    }

    /// Runs a controller's command.
    pub async fn command(&self, message: ControllerMessage) -> Result<(), String> {
        // These would be lost on the way.
        if matches!(
            message,
            ControllerMessage::Play
                | ControllerMessage::Pause
                | ControllerMessage::Stop
                | ControllerMessage::Seek { .. }
                | ControllerMessage::QueuePlay { .. }
        ) && self.active_is_away()
        {
            return Err("Der Player ist nicht verbunden.".into());
        }
        match message {
            ControllerMessage::SelectPlayer { player_id } => {
                {
                    let mut inner = self.lock();
                    if inner.active == player_id {
                        return Ok(());
                    }
                    if let Some(id) = player_id
                        && !inner
                            .players
                            .iter()
                            .any(|p| p.info.id == id && p.info.connected)
                    {
                        return Err("Dieser Player ist nicht mehr verbunden.".into());
                    }
                    // The old player stops, the new one takes over the cue.
                    Self::send_active(&inner, ToPlayer::Stop);
                    Self::send_active(&inner, ToPlayer::Active { active: false });
                    Self::release_pending_cue(&mut inner);
                    inner.active = player_id;
                    Self::send_active(&inner, ToPlayer::Active { active: true });
                    Self::send_active(
                        &inner,
                        ToPlayer::Volume {
                            volume: inner.volume,
                        },
                    );
                    // Also nothing: it may still hold a song from before.
                    Self::send_active(&inner, Self::cue_message(inner.cue.clone()));
                    self.publish(&inner);
                }
                if player_id.is_some() && self.lock().cue.is_none() {
                    self.cue_from_timeplan().await.map_err(|e| e.to_string())?;
                }
            }
            ControllerMessage::Cue { act_id } => {
                let db = self.db.get().await.clone();
                let video = sqlx::query_scalar!(
                    "SELECT act_format = 'video' FROM acts WHERE id = ?",
                    act_id
                )
                .fetch_optional(&db)
                .await
                .map_err(|e| e.to_string())?;
                if video == Some(1) {
                    return Err("Eine Videokür spielt keine Musik.".into());
                }
                let song = self
                    .chosen_song(act_id)
                    .await
                    .map_err(|e| e.to_string())?
                    .ok_or("Für diese Kür gibt es keine Musik.")?;
                let mut inner = self.lock();
                inner.pending_cue = None;
                inner.cue = Some(song.clone());
                Self::overrule_returning_player(&mut inner);
                Self::send_active(&inner, ToPlayer::Cue { song: song.clone() });
                Self::prefetch_instead(&mut inner, song);
                self.publish(&inner);
            }
            ControllerMessage::RemovePlayer { player_id } => {
                let mut inner = self.lock();
                let Some(player) = inner.players.iter().find(|p| p.info.id == player_id) else {
                    // Gone already.
                    return Ok(());
                };
                if player.info.connected {
                    return Err(
                        "Dieser Player ist verbunden und kann nicht entfernt werden.".into(),
                    );
                }
                info!("Player {:?} removed", player.info.name);
                Self::remove(&mut inner, player_id);
                self.publish(&inner);
            }
            ControllerMessage::QueueAdd { act_id, group_id } => {
                let song = self.chosen_song(act_id).await.map_err(|e| e.to_string())?;
                let (original, label) = match song {
                    Some(song) => (song.original, song.label),
                    None if group_id.is_none() => {
                        return Err("Für diese Kür gibt es keine Musik.".into());
                    }
                    // Also an act without music can win a place.
                    None => (
                        false,
                        self.act_label(act_id)
                            .await
                            .map_err(|e| e.to_string())?
                            .ok_or("Diese Kür gibt es nicht mehr.")?,
                    ),
                };
                let id = QueueEntryId::new();
                self.change_queue(async |tx| {
                    sqlx::query!(
                        r#"
                        INSERT INTO award_queue_entries (id, act_id, position, original, label, group_id)
                        VALUES (?, ?, (SELECT COALESCE(MAX(position) + 1, 0) FROM award_queue_entries), ?, ?, ?)
                        ON CONFLICT (group_id, act_id) DO NOTHING
                        "#,
                        id,
                        act_id,
                        original,
                        label,
                        group_id
                    )
                    .execute(tx)
                    .await
                    .map(drop)
                })
                .await?;
            }
            ControllerMessage::QueueRemove { id } => {
                self.change_queue(async |tx| {
                    sqlx::query!("DELETE FROM award_queue_entries WHERE id = ?", id)
                        .execute(tx)
                        .await
                        .map(drop)
                })
                .await?;
                // The ceremony screen may have shown it.
                self.live.publish(Topic::Timeplan);
            }
            ControllerMessage::QueueMove { id, to } => {
                self.change_queue(async |tx| {
                    let mut ids = sqlx::query_scalar::<_, QueueEntryId>(
                        "SELECT id FROM award_queue_entries ORDER BY position",
                    )
                    .fetch_all(&mut *tx)
                    .await?;
                    let Some(from) = ids.iter().position(|e| *e == id) else {
                        return Ok(());
                    };
                    ids.remove(from);
                    ids.insert(to.min(ids.len()), id);
                    // Out of the way first: the positions are UNIQUE and the
                    // new ones would collide with the old ones row by row.
                    sqlx::query("UPDATE award_queue_entries SET position = -position - 1")
                        .execute(&mut *tx)
                        .await?;
                    for (position, id) in ids.iter().enumerate() {
                        sqlx::query("UPDATE award_queue_entries SET position = ? WHERE id = ?")
                            .bind(position as i64)
                            .bind(id)
                            .execute(&mut *tx)
                            .await?;
                    }
                    Ok(())
                })
                .await?;
            }
            ControllerMessage::QueuePlay { id } => {
                let db = self.db.get().await.clone();
                let Some(entry) = sqlx::query!(
                    r#"SELECT act_id as "act_id: ActId", original as "original: bool"
                    FROM award_queue_entries WHERE id = ?"#,
                    id
                )
                .fetch_optional(&db)
                .await
                .map_err(|e| e.to_string())?
                else {
                    return Err("Dieser Song ist nicht mehr in der Liste.".into());
                };
                let song = self
                    .song(entry.act_id, entry.original)
                    .await
                    .map_err(|e| e.to_string())?
                    .ok_or("Für diese Kür gibt es keine Musik.")?;
                {
                    let mut inner = self.lock();
                    if inner.active.is_none() {
                        return Err("Kein Player ausgewählt.".into());
                    }
                    // Published with the queue change below.
                    inner.pending_cue = None;
                    inner.cue = Some(song.clone());
                    Self::overrule_returning_player(&mut inner);
                }
                // The database before the player: its reports then find the entry.
                self.change_queue(async |tx| {
                    // Only one entry plays: the one it replaces is over.
                    Self::end_active(&mut *tx).await?;
                    sqlx::query!(
                        "UPDATE award_queue_entries SET state = 'playing' WHERE id = ?",
                        id
                    )
                    .execute(tx)
                    .await
                    .map(drop)
                })
                .await?;
                let inner = self.lock();
                Self::send_active(&inner, ToPlayer::Cue { song });
                Self::send_active(&inner, ToPlayer::Play);
            }
            ControllerMessage::QueuePlayed { id } => self.mark_played(id).await?,
            ControllerMessage::QueueClear => {
                self.change_queue(async |tx| {
                    sqlx::query!("DELETE FROM award_queue_entries WHERE group_id IS NULL")
                        .execute(tx)
                        .await
                        .map(drop)
                })
                .await?;
            }
            ControllerMessage::LocalPlayback(_) => {
                return Err("Die eigene Wiedergabe gilt nur mit einer Verbindung".into());
            }
            ControllerMessage::Play => self.forward(ToPlayer::Play),
            ControllerMessage::Pause => self.forward(ToPlayer::Pause),
            ControllerMessage::Stop => {
                self.forward(ToPlayer::Stop);
                // A stopped entry is over, whatever the player reports next.
                self.change_queue(async |tx| Self::end_active(tx).await)
                    .await?;
            }
            ControllerMessage::Seek { position } => {
                self.forward(ToPlayer::Seek {
                    position: position.max(0.0),
                });
            }
            ControllerMessage::Volume { volume } => {
                let volume = volume.clamp(0.0, 1.0);
                let mut inner = self.lock();
                inner.volume = volume;
                Self::send_active(&inner, ToPlayer::Volume { volume });
                self.publish(&inner);
            }
        }
        Ok(())
    }

    /// The entry that plays or is paused is over.
    async fn end_active(tx: &mut sqlx::SqliteConnection) -> Result<(), sqlx::Error> {
        sqlx::query!(
            "UPDATE award_queue_entries SET state = 'played' WHERE state IN ('playing', 'paused')"
        )
        .execute(tx)
        .await
        .map(drop)
    }

    async fn mark_played(&self, id: QueueEntryId) -> Result<(), String> {
        self.change_queue(async |tx| {
            sqlx::query!(
                "UPDATE award_queue_entries SET state = 'played' WHERE id = ?",
                id
            )
            .execute(tx)
            .await
            .map(drop)
        })
        .await
    }

    fn forward(&self, message: ToPlayer) {
        let inner = self.lock();
        Self::send_active(&inner, message);
    }

    /// Puts `song` into the songs coming up in place of its act's other
    /// version, e.g. the original instead of the normalized copy; also where
    /// the act comes up again for its rerun.
    fn prefetch_instead(inner: &mut Inner, song: Song) {
        let Some(mut songs) = inner.prefetch.clone() else {
            return;
        };
        let mut changed = false;
        for entry in songs.iter_mut().filter(|s| s.act_id == song.act_id) {
            changed |= *entry != song;
            entry.clone_from(&song);
        }
        if changed {
            Self::set_prefetch(inner, songs);
        }
    }

    /// Loads the act's newly chosen version where its song is cued or
    /// waiting. While it plays or is paused mid-song, the new version waits
    /// like a next song, unless one already does.
    pub async fn original_choice_changed(&self, act_id: ActId) -> Result<(), sqlx::Error> {
        let Some(song) = self.chosen_song(act_id).await? else {
            return Ok(());
        };
        let mut inner = self.lock();
        Self::prefetch_instead(&mut inner, song.clone());
        let of_act = |song: &Option<Song>| song.as_ref().is_some_and(|s| s.act_id == act_id);
        let waited = inner.pending_cue.take_if(|cue| of_act(cue)).is_some();
        if of_act(&inner.cue) {
            if inner.cue.as_ref() != Some(&song) {
                if Self::active_holds_song(&inner) {
                    inner.pending_cue.get_or_insert(Some(song));
                } else {
                    inner.cue = Some(song.clone());
                    Self::overrule_returning_player(&mut inner);
                    Self::send_active(&inner, ToPlayer::Cue { song });
                }
            }
        } else if waited {
            inner.pending_cue = Some(Some(song));
        }
        self.publish(&inner);
        Ok(())
    }

    /// Cues the running act's song, or the next act's, after the timeplan
    /// moved; never starts it. While the active player plays or is paused
    /// mid-song, the new song waits until it is stopped or over. Also sends
    /// the songs coming up.
    pub async fn cue_from_timeplan(&self) -> Result<(), sqlx::Error> {
        self.cue_next(false).await
    }

    /// Like [`Self::cue_from_timeplan`] after an act ended: the active player
    /// stops its music first, so the next song needn't wait.
    pub async fn stop_and_cue_from_timeplan(&self) -> Result<(), sqlx::Error> {
        self.cue_next(true).await
    }

    async fn cue_next(&self, mut stop: bool) -> Result<(), sqlx::Error> {
        let Upcoming {
            songs,
            next,
            video_runs,
        } = self.upcoming_songs().await?;
        // The hall plays no song while a video act runs.
        stop |= video_runs;
        if stop {
            self.forward(ToPlayer::Stop);
        }
        self.drop_stale_award_screen().await?;
        let mut inner = self.lock();
        if stop {
            Self::overrule_returning_player(&mut inner);
        }
        Self::set_prefetch(&mut inner, songs);
        let same_act = |song: &Option<Song>| {
            song.as_ref().map(|s| s.act_id) == next.as_ref().map(|s| s.act_id)
        };
        if same_act(&inner.cue) {
            // A new version of the cued song may still wait.
            if !inner.pending_cue.as_ref().is_some_and(same_act) {
                inner.pending_cue = None;
            }
        } else if !stop && Self::active_holds_song(&inner) {
            inner.pending_cue = Some(next);
        } else {
            inner.pending_cue = None;
            inner.cue = next.clone();
            Self::overrule_returning_player(&mut inner);
            Self::send_active(&inner, Self::cue_message(next));
        }
        self.publish(&inner);
        Ok(())
    }

    /// Forgets the ceremony step once the timeplan left the entry it was
    /// chosen in, or the entry no longer shows the ceremony, so it doesn't
    /// come back later, and tells the controllers.
    pub async fn drop_stale_award_screen(&self) -> Result<(), sqlx::Error> {
        let db = self.db.get().await.clone();
        let mut tx = begin_write(&db).await?;
        let (timeplan_id, slot_id) = awards::running_ceremony(&mut tx).await?.unzip();
        sqlx::query("DELETE FROM award_display WHERE timeplan_id IS NOT ? OR slot_id IS NOT ?")
            .bind(timeplan_id)
            .bind(slot_id.flatten())
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        self.load_queue().await
    }

    /// The queue label of an act; `None` without the act.
    async fn act_label(&self, act_id: ActId) -> Result<Option<String>, sqlx::Error> {
        let db = self.db.get().await.clone();
        Ok(sqlx::query!(
            r#"SELECT name, group_name,
                participants as "participants!: sqlx::types::Json<Vec<ActParticipant>>"
            FROM view_act WHERE id = ?"#,
            act_id
        )
        .fetch_optional(&db)
        .await?
        .map(|act| awards::act_label(&act.name, act.group_name.as_deref(), &act.participants)))
    }

    /// Works out the songs coming up unless that happened already, so the
    /// players of a freshly started server load them before the first step
    /// in the timeplan.
    async fn load_prefetch(&self) {
        if self.lock().prefetch.is_some() {
            return;
        }
        match self.upcoming_songs().await {
            Ok(Upcoming { songs, .. }) => {
                let mut inner = self.lock();
                // Unless a timeplan step was quicker.
                if inner.prefetch.is_none() {
                    Self::set_prefetch(&mut inner, songs);
                }
            }
            Err(e) => warn!("Couldn't find the songs coming up: {e}"),
        }
    }

    /// The songs of the running act (if any) and the live acts after it, as
    /// many as the players load in advance, and the one to cue. The original
    /// where the act is set to play it, otherwise the normalized copy.
    async fn upcoming_songs(&self) -> Result<Upcoming, sqlx::Error> {
        let acts = self.upcoming_acts().await?;
        let live: Vec<ActId> = acts
            .iter()
            .filter(|(_, format, _)| *format == ActFormat::Live)
            .map(|(id, ..)| *id)
            .collect();
        let songs = self.songs_of(&live).await?;
        // Nothing is cued past an act without a song to play: its turn comes
        // first, and "Abspielen" would play a later act's song.
        let next = songs
            .first()
            .filter(|song| acts.first().is_some_and(|(id, ..)| *id == song.act_id))
            .cloned();
        let video_runs = matches!(acts.first(), Some((_, ActFormat::Video, true)));
        Ok(Upcoming {
            songs,
            next,
            video_runs,
        })
    }

    /// The songs of the first acts, as many as the players load in advance.
    async fn songs_of(&self, acts: &[ActId]) -> Result<Vec<Song>, sqlx::Error> {
        let mut songs = vec![];
        for act_id in acts.iter().take(PREFETCH + 1) {
            if let Some(song) = self.chosen_song(*act_id).await? {
                songs.push(song);
            }
        }
        Ok(songs)
    }

    /// The running act (if any) and the acts after it, in timeplan order.
    /// Acts placed in a published final play there again.
    async fn upcoming_acts(&self) -> Result<Vec<(ActId, ActFormat, bool)>, sqlx::Error> {
        let db = self.db.get().await.clone();
        let Ok(timeplan) = predict(&db, Audience::OrganizerTeam).await else {
            // An incomplete timeplan has no order to follow.
            return Ok(vec![]);
        };
        Ok(timeplan
            .items
            .iter()
            .filter(|item| item.status != TimeplanItemStatus::Ended)
            .flat_map(|item| item.timeplan_entry.acts())
            .filter(|(.., status)| **status != TimeplanItemStatus::Ended)
            .map(|(id, format, status)| (id, format, *status == TimeplanItemStatus::Started))
            .collect())
    }

    /// The song of an act: the normalized copy once it's ready, unless the
    /// original is wanted. `None` without music.
    async fn song(&self, act_id: ActId, original: bool) -> Result<Option<Song>, sqlx::Error> {
        let db = self.db.get().await.clone();
        let Some(act) = sqlx::query!(
            r#"
            SELECT
                name,
                group_name,
                song_file,
                song_file_normalized,
                normalization_status as "normalization_status: NormalizationStatus",
                participants as "participants!: sqlx::types::Json<Vec<ActParticipant>>"
            FROM view_act WHERE id = ?
            "#,
            act_id
        )
        .fetch_optional(&db)
        .await?
        else {
            return Ok(None);
        };
        let normalized = act
            .song_file_normalized
            .filter(|_| act.normalization_status == Some(NormalizationStatus::Done));
        let (file, original) = match (original, normalized) {
            (false, Some(file)) => (file, false),
            _ => match act.song_file {
                Some(file) => (file, true),
                None => return Ok(None),
            },
        };
        let label = awards::act_label(&act.name, act.group_name.as_deref(), &act.participants);
        Ok(Some(Song {
            act_id,
            url: song_url(&file),
            file,
            label,
            original,
        }))
    }
}

/// Where web players load a song file from.
fn song_url(file: &str) -> String {
    format!("/api/query/get_song?file={file}")
}

/// What the timeplan has coming up for the players.
struct Upcoming {
    /// The songs to load in advance.
    songs: Vec<Song>,
    /// The one to cue: the first act's, none if it has no music or is a video.
    next: Option<Song>,
    video_runs: bool,
}

#[cfg(test)]
mod tests {
    use tokio::sync::mpsc::error::TryRecvError;
    use uuid::Uuid;

    use super::*;

    fn hub(db: sqlx::SqlitePool) -> Arc<PlayerHub> {
        PlayerHub::new(ReloadableSqlite::new(db, String::new()), LiveBus::default())
    }

    /// Registers a new web player.
    async fn connect(hub: &PlayerHub, name: &str) -> (PlayerId, mpsc::UnboundedReceiver<ToPlayer>) {
        let connection = hub.register(None, name.into(), PlayerKind::Web).await;
        (connection.id, connection.commands)
    }

    async fn select(hub: &PlayerHub, id: PlayerId) {
        hub.command(ControllerMessage::SelectPlayer {
            player_id: Some(id),
        })
        .await
        .unwrap();
    }

    fn drain(receiver: &mut mpsc::UnboundedReceiver<ToPlayer>) -> Vec<ToPlayer> {
        let mut messages = vec![];
        while let Ok(message) = receiver.try_recv() {
            messages.push(message);
        }
        messages
    }

    /// The first state update that matches; fails after 2 s.
    async fn wait_state(
        updates: &mut broadcast::Receiver<HubState>,
        matches: impl Fn(&HubState) -> bool,
    ) -> HubState {
        tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                let state = updates.recv().await.unwrap();
                if matches(&state) {
                    return state;
                }
            }
        })
        .await
        .expect("no matching state within 2 s")
    }

    fn in_state(state: PlaybackState) -> PlayerStatus {
        PlayerStatus {
            state,
            ..PlayerStatus::default()
        }
    }

    fn playing() -> PlayerStatus {
        in_state(PlaybackState::Playing)
    }

    fn song(act: u128) -> Song {
        Song {
            act_id: ActId(Uuid::from_u128(act)),
            file: format!("{act}.mp3"),
            url: format!("/api/query/get_song?file={act}.mp3"),
            label: "Kür".into(),
            original: false,
        }
    }

    fn short_grace() -> Timing {
        Timing {
            reconnect_grace: Duration::from_millis(50),
            ..Timing::default()
        }
    }

    /// Inserts acts with a song and returns their IDs.
    async fn acts_with_songs(db: &sqlx::SqlitePool, n: u128) -> Vec<ActId> {
        let mut ids = vec![];
        for i in 1..=n {
            let id = ActId(Uuid::from_u128(i));
            sqlx::query(
                "INSERT INTO acts (id, name, act_type, song_file) VALUES (?, ?, 'single', ?)",
            )
            .bind(id)
            .bind(format!("Kür {i}"))
            .bind(format!("{i}.mp3"))
            .execute(db)
            .await
            .unwrap();
            ids.push(id);
        }
        ids
    }

    async fn choose_original(db: &sqlx::SqlitePool, act_id: ActId, original: bool) {
        sqlx::query("UPDATE acts SET use_original_song = ? WHERE id = ?")
            .bind(original)
            .bind(act_id)
            .execute(db)
            .await
            .unwrap();
    }

    async fn queue_add(hub: &PlayerHub, act_id: ActId, original: bool) {
        choose_original(&hub.db.get().await.clone(), act_id, original).await;
        hub.command(ControllerMessage::QueueAdd {
            act_id,
            group_id: None,
        })
        .await
        .unwrap();
    }

    /// `(label, state)` of the hub's queue.
    fn labels(hub: &PlayerHub) -> Vec<(String, QueueState)> {
        hub.subscribe()
            .0
            .awards
            .queue
            .into_iter()
            .map(|e| (e.label, e.state))
            .collect()
    }

    #[tokio::test]
    async fn the_award_queue_survives_a_restart() {
        let db = crate::reloadable_sqlite::in_memory_migrated().await;
        let acts = acts_with_songs(&db, 3).await;
        let first = hub(db.clone());
        for act in &acts {
            queue_add(&first, *act, true).await;
        }
        let state = first.subscribe().0;
        let (a, b, c) = (
            state.awards.queue[0].id,
            state.awards.queue[1].id,
            state.awards.queue[2].id,
        );
        first
            .command(ControllerMessage::QueueMove { id: c, to: 0 })
            .await
            .unwrap();
        first
            .command(ControllerMessage::QueuePlayed { id: a })
            .await
            .unwrap();
        first
            .command(ControllerMessage::QueueRemove { id: b })
            .await
            .unwrap();
        assert_eq!(
            labels(&first),
            [
                ("Kür 3 – ".into(), QueueState::Queued),
                ("Kür 1 – ".into(), QueueState::Played)
            ]
        );

        let second = hub(db.clone());
        assert!(second.subscribe().0.awards.queue.is_empty());
        second.load_queue().await.unwrap();
        assert_eq!(
            second.subscribe().0.awards.queue,
            first.subscribe().0.awards.queue
        );
        assert!(second.subscribe().0.awards.queue[0].original);

        second.command(ControllerMessage::QueueClear).await.unwrap();
        let third = hub(db);
        third.load_queue().await.unwrap();
        assert!(third.subscribe().0.awards.queue.is_empty());
    }

    #[tokio::test]
    async fn every_queue_state_survives_a_restart() {
        let db = crate::reloadable_sqlite::in_memory_migrated().await;
        let acts = acts_with_songs(&db, 2).await;
        let first = hub(db.clone());
        for act in &acts {
            queue_add(&first, *act, false).await;
        }
        for (state, expected) in [
            ("playing", QueueState::Playing),
            ("paused", QueueState::Paused),
            ("played", QueueState::Played),
            ("queued", QueueState::Queued),
        ] {
            sqlx::query("UPDATE award_queue_entries SET state = ? WHERE position = 0")
                .bind(state)
                .execute(&db)
                .await
                .unwrap();
            let restarted = hub(db.clone());
            restarted.load_queue().await.unwrap();
            let queue = restarted.subscribe().0.awards.queue;
            assert_eq!(queue[0].state, expected);
            assert_eq!(queue[1].state, QueueState::Queued);
        }
        // Only one entry plays or is paused.
        sqlx::query("UPDATE award_queue_entries SET state = 'playing' WHERE position = 0")
            .execute(&db)
            .await
            .unwrap();
        assert!(
            sqlx::query("UPDATE award_queue_entries SET state = 'paused' WHERE position = 1")
                .execute(&db)
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn the_queue_follows_the_active_player() {
        let db = crate::reloadable_sqlite::in_memory_migrated().await;
        let acts = acts_with_songs(&db, 2).await;
        let hub = hub(db);
        for act in &acts {
            queue_add(&hub, *act, false).await;
        }
        let (a, _rx) = connect(&hub, "A").await;
        select(&hub, a).await;
        let ids: Vec<_> = hub
            .subscribe()
            .0
            .awards
            .queue
            .iter()
            .map(|e| e.id)
            .collect();
        let (_, mut updates) = hub.subscribe();
        let first_file = "1.mp3".to_string();
        let report = |state| PlayerStatus {
            state,
            file: Some(first_file.clone()),
            ..PlayerStatus::default()
        };

        hub.command(ControllerMessage::QueuePlay { id: ids[0] })
            .await
            .unwrap();
        hub.status(a, report(PlaybackState::Playing));
        hub.status(a, report(PlaybackState::Paused));
        wait_state(&mut updates, |s| {
            s.awards.queue[0].state == QueueState::Paused
        })
        .await;
        hub.status(a, report(PlaybackState::Playing));
        wait_state(&mut updates, |s| {
            s.awards.queue[0].state == QueueState::Playing
        })
        .await;

        hub.status(a, report(PlaybackState::Ended));
        wait_state(&mut updates, |s| {
            s.awards.queue[0].state == QueueState::Played
        })
        .await;
        hub.command(ControllerMessage::QueuePlay { id: ids[0] })
            .await
            .unwrap();

        // Playing another entry ends the one that played.
        hub.command(ControllerMessage::QueuePlay { id: ids[1] })
            .await
            .unwrap();
        let state = hub.subscribe().0;
        assert_eq!(state.awards.queue[0].state, QueueState::Played);
        assert_eq!(state.awards.queue[1].state, QueueState::Playing);

        hub.command(ControllerMessage::Stop).await.unwrap();
        assert_eq!(hub.subscribe().0.awards.queue[1].state, QueueState::Played);
    }

    #[tokio::test]
    async fn a_restore_brings_the_queue_of_the_restored_database() {
        let db = crate::reloadable_sqlite::in_memory_migrated().await;
        let acts = acts_with_songs(&db, 2).await;
        let hub = hub(db.clone());
        queue_add(&hub, acts[0], false).await;
        // The restored database holds another queue than the hub knows.
        sqlx::query("DELETE FROM award_queue_entries")
            .execute(&db)
            .await
            .unwrap();
        let other = self::hub(db);
        queue_add(&other, acts[1], true).await;
        let (_, mut updates) = hub.subscribe();

        hub.reset_after_restore().await;

        let state = wait_state(&mut updates, |s| {
            s.awards.queue.first().is_some_and(|e| e.act_id == acts[1])
        })
        .await;
        assert_eq!(state.awards.queue[0].act_id, acts[1]);
        assert_eq!(
            hub.subscribe().0.awards.queue,
            other.subscribe().0.awards.queue
        );
    }

    #[tokio::test]
    async fn two_hubs_on_one_database_keep_one_order() {
        let db = crate::reloadable_sqlite::in_memory_migrated().await;
        let acts = acts_with_songs(&db, 4).await;
        let (one, two) = (hub(db.clone()), hub(db.clone()));
        tokio::join!(
            queue_add(&one, acts[0], false),
            queue_add(&two, acts[1], false),
            queue_add(&one, acts[2], false),
            queue_add(&two, acts[3], false),
        );
        let stored = hub(db);
        stored.load_queue().await.unwrap();
        // Every add got its own position (the column is UNIQUE).
        assert_eq!(stored.subscribe().0.awards.queue.len(), 4);
    }

    #[tokio::test]
    async fn two_hubs_moving_at_once_keep_every_entry_once() {
        let db = crate::reloadable_sqlite::in_memory_migrated().await;
        let acts = acts_with_songs(&db, 4).await;
        let (one, two) = (hub(db.clone()), hub(db.clone()));
        for act in &acts {
            queue_add(&one, *act, false).await;
        }
        let ids: Vec<_> = one
            .subscribe()
            .0
            .awards
            .queue
            .iter()
            .map(|e| e.id)
            .collect();
        let (a, b) = tokio::join!(
            one.command(ControllerMessage::QueueMove { id: ids[0], to: 3 }),
            two.command(ControllerMessage::QueueMove { id: ids[3], to: 0 }),
        );
        a.unwrap();
        b.unwrap();
        let stored = hub(db);
        stored.load_queue().await.unwrap();
        let mut now: Vec<_> = stored
            .subscribe()
            .0
            .awards
            .queue
            .iter()
            .map(|e| e.id)
            .collect();
        now.sort();
        let mut before = ids;
        before.sort();
        assert_eq!(now, before);
    }

    #[tokio::test]
    async fn a_queue_entry_goes_with_its_act() {
        let db = crate::reloadable_sqlite::in_memory_migrated().await;
        let acts = acts_with_songs(&db, 1).await;
        let hub = hub(db.clone());
        queue_add(&hub, acts[0], false).await;
        sqlx::query("DELETE FROM acts WHERE id = ?")
            .bind(acts[0])
            .execute(&db)
            .await
            .unwrap();
        hub.load_queue().await.unwrap();
        assert!(hub.subscribe().0.awards.queue.is_empty());
    }

    #[tokio::test]
    async fn only_the_active_player_gets_commands() {
        let db = crate::reloadable_sqlite::in_memory_migrated().await;
        let hub = hub(db);
        let (a, mut a_rx) = connect(&hub, "A").await;
        let (_, mut b_rx) = connect(&hub, "B").await;
        drain(&mut a_rx);
        drain(&mut b_rx);

        select(&hub, a).await;
        hub.command(ControllerMessage::Play).await.unwrap();

        let a_messages = drain(&mut a_rx);
        assert!(a_messages.contains(&ToPlayer::Active { active: true }));
        assert!(a_messages.contains(&ToPlayer::Play));
        // B only gets the songs coming up, no playback commands.
        let b_messages = drain(&mut b_rx);
        assert!(
            b_messages
                .iter()
                .all(|m| matches!(m, ToPlayer::Prefetch { .. })),
            "{b_messages:?}"
        );
        assert_eq!(hub.subscribe().0.active_player, Some(a));
    }

    #[tokio::test]
    async fn switching_players_stops_the_old_one() {
        let db = crate::reloadable_sqlite::in_memory_migrated().await;
        let hub = hub(db);
        let (a, mut a_rx) = connect(&hub, "A").await;
        let PlayerConnection {
            id: b,
            commands: mut b_rx,
            ..
        } = hub.register(None, "B".into(), PlayerKind::Server).await;
        select(&hub, a).await;
        hub.lock().cue = Some(song(1));
        drain(&mut a_rx);
        drain(&mut b_rx);

        select(&hub, b).await;

        assert_eq!(
            drain(&mut a_rx),
            [ToPlayer::Stop, ToPlayer::Active { active: false }]
        );
        let b_messages = drain(&mut b_rx);
        assert!(b_messages.contains(&ToPlayer::Active { active: true }));
        assert!(b_messages.contains(&ToPlayer::Cue { song: song(1) }));
    }

    #[tokio::test]
    async fn unregistering_the_active_player_clears_it() {
        let db = crate::reloadable_sqlite::in_memory_migrated().await;
        let hub = hub(db);
        let (a, _a_rx) = connect(&hub, "A").await;
        select(&hub, a).await;

        hub.unregister(a);

        let state = hub.subscribe().0;
        assert_eq!(state.active_player, None);
        assert!(state.players.is_empty());
        let unknown = hub
            .command(ControllerMessage::SelectPlayer { player_id: Some(a) })
            .await;
        assert!(unknown.is_err());
    }

    #[tokio::test]
    async fn a_reconnect_keeps_the_active_status() {
        let db = crate::reloadable_sqlite::in_memory_migrated().await;
        let hub = hub(db);
        let first = hub.register(None, "Tonpult".into(), PlayerKind::Web).await;
        let id = first.id;
        select(&hub, id).await;
        hub.command(ControllerMessage::Volume { volume: 0.5 })
            .await
            .unwrap();
        hub.lock().cue = Some(song(1));

        drop(first.commands);
        hub.disconnected(id, first.serial);
        let state = hub.subscribe().0;
        assert_eq!(state.active_player, Some(id));
        assert_eq!(state.players.len(), 1);
        assert!(!state.players[0].connected);
        // Nobody listens.
        assert!(hub.command(ControllerMessage::Play).await.is_err());

        // Back, under a new name: the volume and the cue again.
        let mut second = hub
            .register(Some(id), "Tonpult 2".into(), PlayerKind::Web)
            .await;
        assert_eq!(second.id, id);
        assert_eq!(
            drain(&mut second.commands),
            [
                ToPlayer::Active { active: true },
                ToPlayer::Prefetch { songs: vec![] },
                ToPlayer::Volume { volume: 0.5 },
                ToPlayer::Cue { song: song(1) },
            ]
        );
        let state = hub.subscribe().0;
        assert_eq!(state.active_player, Some(id));
        assert_eq!(state.players.len(), 1);
        assert!(state.players[0].connected);
        assert_eq!(state.players[0].name, "Tonpult 2");

        // Nothing cued any more while it was away: it unloads its song.
        hub.disconnected(id, second.serial);
        hub.lock().cue = None;
        let mut third = hub
            .register(Some(id), "Tonpult 2".into(), PlayerKind::Web)
            .await;
        assert_eq!(drain(&mut third.commands).last(), Some(&ToPlayer::Clear));
    }

    #[tokio::test]
    async fn a_newer_connection_replaces_the_old_one() {
        let db = crate::reloadable_sqlite::in_memory_migrated().await;
        let hub = hub(db);
        let mut first = hub.register(None, "Tonpult".into(), PlayerKind::Web).await;
        select(&hub, first.id).await;

        // E.g. the old connection is dead, but the server didn't notice yet.
        let mut second = hub
            .register(Some(first.id), "Tonpult".into(), PlayerKind::Web)
            .await;

        drain(&mut first.commands);
        assert_eq!(first.commands.try_recv(), Err(TryRecvError::Disconnected));
        // Closing the old connection afterwards changes nothing.
        hub.disconnected(first.id, first.serial);
        let state = hub.subscribe().0;
        assert_eq!(state.players.len(), 1);
        assert!(state.players[0].connected);
        drain(&mut second.commands);
        hub.command(ControllerMessage::Play).await.unwrap();
        assert_eq!(drain(&mut second.commands), [ToPlayer::Play]);
    }

    #[tokio::test]
    async fn players_keep_valid_ids_of_their_kind() {
        let db = crate::reloadable_sqlite::in_memory_migrated().await;
        let hub = hub(db);
        let chosen = PlayerId::new();
        let player = hub
            .register(Some(chosen), "A".into(), PlayerKind::Web)
            .await;
        assert_eq!(player.id, chosen);
        let nil = hub
            .register(Some(PlayerId(Uuid::nil())), "B".into(), PlayerKind::Web)
            .await;
        assert_ne!(nil.id, PlayerId(Uuid::nil()));

        // A web player can't take over the server player.
        let server = hub
            .register(None, "Server".into(), PlayerKind::Server)
            .await;
        let web = hub
            .register(Some(server.id), "C".into(), PlayerKind::Web)
            .await;
        assert_ne!(web.id, server.id);
        let state = hub.subscribe().0;
        assert_eq!(state.players.len(), 4);
        assert!(state.players.iter().all(|p| p.connected));
    }

    #[tokio::test]
    async fn a_selected_player_drops_its_old_song_when_nothing_is_cued() {
        let db = crate::reloadable_sqlite::in_memory_migrated().await;
        let hub = hub(db);
        let mut a = hub.register(None, "A".into(), PlayerKind::Web).await;
        drain(&mut a.commands);

        select(&hub, a.id).await;

        assert!(drain(&mut a.commands).contains(&ToPlayer::Clear));
    }

    #[tokio::test]
    async fn a_player_that_does_not_come_back_is_removed() {
        let db = crate::reloadable_sqlite::in_memory_migrated().await;
        let hub = hub(db);
        hub.set_timing(short_grace());
        let a = hub.register(None, "A".into(), PlayerKind::Web).await;
        select(&hub, a.id).await;
        hub.status(a.id, playing());
        hub.lock().cue = Some(song(1));
        hub.lock().pending_cue = Some(Some(song(2)));
        let (_, mut updates) = hub.subscribe();

        hub.disconnected(a.id, a.serial);

        // For now it stays; its music may go on, so the next song waits.
        let state = hub.subscribe().0;
        assert_eq!(state.active_player, Some(a.id));
        assert_eq!(state.pending_cue, Some(song(2)));
        assert!(!state.players[0].connected);
        let state = wait_state(&mut updates, |s| s.players.is_empty()).await;
        assert_eq!(state.active_player, None);
        assert_eq!(state.cue, Some(song(2)));
        assert_eq!(state.pending_cue, None);
    }

    #[tokio::test]
    async fn a_player_back_in_time_stays() {
        let db = crate::reloadable_sqlite::in_memory_migrated().await;
        let hub = hub(db);
        hub.set_timing(short_grace());
        let a = hub.register(None, "A".into(), PlayerKind::Web).await;
        select(&hub, a.id).await;

        hub.disconnected(a.id, a.serial);
        let again = hub.register(Some(a.id), "A".into(), PlayerKind::Web).await;
        tokio::time::sleep(Duration::from_millis(200)).await;

        let state = hub.subscribe().0;
        assert_eq!(state.active_player, Some(a.id));
        assert!(state.players[0].connected);
        // The next loss starts a new grace period.
        let (_, mut updates) = hub.subscribe();
        hub.disconnected(again.id, again.serial);
        wait_state(&mut updates, |s| s.players.is_empty()).await;
    }

    #[tokio::test]
    async fn a_disconnected_player_can_not_be_selected() {
        let db = crate::reloadable_sqlite::in_memory_migrated().await;
        let hub = hub(db);
        let a = hub.register(None, "A".into(), PlayerKind::Web).await;
        let b = hub.register(None, "B".into(), PlayerKind::Web).await;
        select(&hub, a.id).await;
        hub.disconnected(a.id, a.serial);
        hub.disconnected(b.id, b.serial);

        let selected = hub
            .command(ControllerMessage::SelectPlayer {
                player_id: Some(b.id),
            })
            .await;
        assert_eq!(
            selected,
            Err("Dieser Player ist nicht mehr verbunden.".into())
        );
        // Selecting the active one again changes nothing.
        select(&hub, a.id).await;
        assert_eq!(hub.subscribe().0.active_player, Some(a.id));
    }

    #[tokio::test]
    async fn playback_is_the_active_players_or_else_the_local_one() {
        let db = crate::reloadable_sqlite::in_memory_migrated().await;
        let hub = hub(db);
        assert_eq!(hub.playback(), Playback::IDLE);

        let local = Playback {
            act_id: Some(ActId(Uuid::from_u128(2))),
            original: true,
            state: PlaybackState::Paused,
            position: 12.0,
            duration: Some(180.0),
            volume: Some(0.5),
        };
        let control = hub.controller_connected();
        hub.local_playback(control, local);
        assert_eq!(hub.playback(), local);

        // An active player goes first; its position moves on while it plays.
        let (a, _a_rx) = connect(&hub, "A").await;
        select(&hub, a).await;
        hub.lock().cue = Some(song(1));
        hub.status(
            a,
            PlayerStatus {
                file: Some(song(1).file),
                position: 30.0,
                duration: Some(200.0),
                ..playing()
            },
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
        let playback = hub.playback();
        assert_eq!(playback.act_id, Some(ActId(Uuid::from_u128(1))));
        assert_eq!(playback.state, PlaybackState::Playing);
        assert!((30.1..31.0).contains(&playback.position), "{playback:?}");
    }

    #[tokio::test]
    async fn the_music_control_that_plays_goes_first() {
        let db = crate::reloadable_sqlite::in_memory_migrated().await;
        let hub = hub(db);
        let report = |state, position| Playback {
            act_id: Some(ActId(Uuid::from_u128(2))),
            original: false,
            state,
            position,
            duration: Some(180.0),
            volume: None,
        };
        let playing = hub.controller_connected();
        let ready = hub.controller_connected();
        let idle = hub.controller_connected();
        hub.local_playback(playing, report(PlaybackState::Paused, 40.0));
        hub.local_playback(playing, report(PlaybackState::Playing, 40.0));
        // Reports from the other music controls come later.
        hub.local_playback(ready, report(PlaybackState::Ready, 0.0));
        hub.local_playback(idle, Playback::IDLE);
        let playback = hub.playback();
        assert_eq!(playback.state, PlaybackState::Playing);
        assert!((40.0..41.0).contains(&playback.position), "{playback:?}");

        // Closing the music control forgets its report.
        hub.controller_gone(playing);
        assert_eq!(hub.playback(), report(PlaybackState::Ready, 0.0));
        hub.controller_gone(ready);
        assert_eq!(hub.playback(), Playback::IDLE);
    }

    #[tokio::test]
    async fn only_a_disconnected_player_can_be_removed() {
        let db = crate::reloadable_sqlite::in_memory_migrated().await;
        let hub = hub(db);
        let a = hub.register(None, "A".into(), PlayerKind::Web).await;
        let b = hub.register(None, "B".into(), PlayerKind::Web).await;
        select(&hub, a.id).await;
        let remove = |id| ControllerMessage::RemovePlayer { player_id: id };

        assert_eq!(
            hub.command(remove(b.id)).await,
            Err("Dieser Player ist verbunden und kann nicht entfernt werden.".into())
        );
        // The active player, at once instead of after the reconnect grace.
        hub.disconnected(a.id, a.serial);
        hub.command(remove(a.id)).await.unwrap();
        let state = hub.subscribe().0;
        assert_eq!(state.active_player, None);
        let names: Vec<_> = state.players.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["B"]);
        // Removed already: nothing to do.
        hub.command(remove(a.id)).await.unwrap();
        // Back after all: a new, inactive player with the same id.
        let again = hub.register(Some(a.id), "A".into(), PlayerKind::Web).await;
        assert_eq!(again.id, a.id);
        assert_eq!(hub.subscribe().0.active_player, None);
    }

    #[tokio::test]
    async fn a_pending_cue_waits_until_the_song_stops() {
        let db = crate::reloadable_sqlite::in_memory_migrated().await;
        let hub = hub(db);
        let (a, mut a_rx) = connect(&hub, "A").await;
        select(&hub, a).await;
        hub.status(a, playing());
        hub.lock().pending_cue = Some(Some(song(2)));
        drain(&mut a_rx);

        // Still playing: nothing changes.
        hub.status(a, playing());
        assert!(drain(&mut a_rx).is_empty());

        hub.status(a, in_state(PlaybackState::Ended));
        assert_eq!(drain(&mut a_rx), [ToPlayer::Cue { song: song(2) }]);
        let state = hub.subscribe().0;
        assert_eq!(state.cue, Some(song(2)));
        assert_eq!(state.pending_cue, None);
    }

    #[tokio::test]
    async fn only_a_stopped_song_lets_the_next_one_in() {
        let db = crate::reloadable_sqlite::in_memory_migrated().await;
        let hub = hub(db);
        let (a, mut a_rx) = connect(&hub, "A").await;
        select(&hub, a).await;
        hub.lock().cue = Some(song(1));
        hub.lock().pending_cue = Some(Some(song(2)));
        drain(&mut a_rx);

        // E.g. a pause mid-song keeps the paused song.
        for state in [
            PlaybackState::Playing,
            PlaybackState::Paused,
            PlaybackState::Loading,
        ] {
            hub.status(a, in_state(state));
            assert!(drain(&mut a_rx).is_empty(), "{state:?}");
            assert_eq!(hub.subscribe().0.pending_cue, Some(song(2)), "{state:?}");
        }
        for state in [
            PlaybackState::Idle,
            PlaybackState::Ready,
            PlaybackState::Ended,
            PlaybackState::Error,
        ] {
            hub.lock().cue = Some(song(1));
            hub.lock().pending_cue = Some(Some(song(2)));
            hub.status(a, in_state(state));
            assert_eq!(
                drain(&mut a_rx),
                [ToPlayer::Cue { song: song(2) }],
                "{state:?}"
            );
            let hub_state = hub.subscribe().0;
            assert_eq!(hub_state.cue, Some(song(2)), "{state:?}");
            assert_eq!(hub_state.pending_cue, None, "{state:?}");
        }
    }

    #[tokio::test]
    async fn a_pending_cue_takes_over_when_the_player_goes() {
        let db = crate::reloadable_sqlite::in_memory_migrated().await;
        let hub = hub(db);
        let (a, _a_rx) = connect(&hub, "A").await;
        let (b, mut b_rx) = connect(&hub, "B").await;
        let (c, mut c_rx) = connect(&hub, "C").await;
        let wait = |player| {
            hub.lock().cue = Some(song(1));
            hub.lock().pending_cue = Some(Some(song(2)));
            hub.status(player, playing());
        };

        // Switching players stops the song: the new one loads the next.
        select(&hub, a).await;
        wait(a);
        drain(&mut b_rx);
        select(&hub, b).await;
        assert!(drain(&mut b_rx).contains(&ToPlayer::Cue { song: song(2) }));
        let state = hub.subscribe().0;
        assert_eq!(state.cue, Some(song(2)));
        assert_eq!(state.pending_cue, None);

        // The same when the playing player goes.
        wait(b);
        hub.unregister(b);
        let state = hub.subscribe().0;
        assert_eq!(state.cue, Some(song(2)));
        assert_eq!(state.pending_cue, None);
        drain(&mut c_rx);
        select(&hub, c).await;
        assert!(drain(&mut c_rx).contains(&ToPlayer::Cue { song: song(2) }));
    }

    #[tokio::test]
    async fn ending_an_act_stops_the_music() {
        let db = crate::reloadable_sqlite::in_memory_migrated().await;
        let hub = hub(db);
        let (a, mut a_rx) = connect(&hub, "A").await;
        select(&hub, a).await;
        hub.lock().cue = Some(song(1));
        hub.status(a, playing());
        drain(&mut a_rx);

        // Any other step: the song plays on.
        hub.cue_from_timeplan().await.unwrap();
        assert!(!drain(&mut a_rx).contains(&ToPlayer::Stop));
        assert_eq!(hub.subscribe().0.cue, Some(song(1)));

        // The next song (none here) comes at once, not once the player says
        // it stopped.
        hub.stop_and_cue_from_timeplan().await.unwrap();
        assert_eq!(
            drain(&mut a_rx),
            [
                ToPlayer::Stop,
                ToPlayer::Prefetch { songs: vec![] },
                ToPlayer::Clear
            ]
        );
        let state = hub.subscribe().0;
        assert_eq!(state.cue, None);
        assert_eq!(state.pending_cue, None);
    }

    #[tokio::test]
    async fn the_first_player_gets_the_songs_coming_up() {
        let db = crate::reloadable_sqlite::in_memory_migrated().await;
        let hub = hub(db);
        assert_eq!(hub.lock().prefetch, None);

        // Without acts nothing comes up, but that is known now.
        let (_, mut a_rx) = connect(&hub, "A").await;
        assert_eq!(hub.lock().prefetch, Some(vec![]));
        assert_eq!(
            drain(&mut a_rx),
            [
                ToPlayer::Active { active: false },
                ToPlayer::Prefetch { songs: vec![] }
            ]
        );
        // It is worked out once; later players get the list as it is.
        hub.lock().prefetch = Some(vec![song(1)]);
        let (_, mut b_rx) = connect(&hub, "B").await;
        assert_eq!(
            drain(&mut b_rx),
            [
                ToPlayer::Active { active: false },
                ToPlayer::Prefetch {
                    songs: vec![song(1)]
                }
            ]
        );
    }

    #[tokio::test]
    async fn a_cued_version_replaces_the_one_coming_up() {
        let db = crate::reloadable_sqlite::in_memory_migrated().await;
        let hub = hub(db);
        hub.lock().prefetch = Some(vec![song(1), song(2)]);
        let (_, mut a_rx) = connect(&hub, "A").await;
        drain(&mut a_rx);
        let original = Song {
            file: "2-original.mp3".into(),
            url: "/api/query/get_song?file=2-original.mp3".into(),
            original: true,
            ..song(2)
        };

        PlayerHub::prefetch_instead(&mut hub.lock(), original.clone());

        let songs = vec![song(1), original.clone()];
        assert_eq!(hub.lock().prefetch, Some(songs.clone()));
        assert_eq!(drain(&mut a_rx), [ToPlayer::Prefetch { songs }]);
        // The same version again, or an act not coming up: nothing to send.
        PlayerHub::prefetch_instead(&mut hub.lock(), original);
        PlayerHub::prefetch_instead(&mut hub.lock(), song(3));
        assert!(drain(&mut a_rx).is_empty());
    }

    #[tokio::test]
    async fn starting_the_cued_song_records_the_music_start() {
        let db = crate::reloadable_sqlite::in_memory_migrated().await;
        let act = ActId(Uuid::from_u128(1));
        sqlx::query(
            "INSERT INTO acts (id, name, act_type, started_at) VALUES (?, '', 'single', datetime('now'))",
        )
        .bind(act)
        .execute(&db)
        .await
        .unwrap();
        let hub = hub(db.clone());
        let (a, _a_rx) = connect(&hub, "A").await;
        select(&hub, a).await;
        hub.lock().cue = Some(song(1));
        let music_started = async || -> Option<String> {
            sqlx::query_scalar("SELECT music_started_at FROM acts WHERE id = ?")
                .bind(act)
                .fetch_one(&db)
                .await
                .unwrap()
        };
        let at = |position: f64| PlayerStatus {
            file: Some(song(1).file),
            position,
            ..playing()
        };

        // Told to play, but still loading: no music yet.
        hub.status(a, at(0.0));
        hub.status(a, at(0.0));
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert_eq!(music_started().await, None);

        // The position moves. It moved further than the time since "playing"
        // (like after a seek), so the music started just now.
        hub.status(a, at(90.0));
        tokio::time::timeout(Duration::from_secs(2), async {
            while music_started().await.is_none() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("music start not recorded within 2 s");
        let seconds_ago: f64 = sqlx::query_scalar(
            "SELECT (julianday('now') - julianday(music_started_at)) * 86400 FROM acts WHERE id = ?",
        )
        .bind(act)
        .fetch_one(&db)
        .await
        .unwrap();
        assert!((-1.0..2.0).contains(&seconds_ago), "{seconds_ago}");
    }

    async fn insert_act_with_songs(db: &sqlx::SqlitePool, act: ActId) {
        sqlx::query(
            "INSERT INTO acts (id, name, act_type, started_at, song_file, song_file_normalized, normalization_status) \
             VALUES (?, 'Max Müller', 'single', datetime('now'), 'orig.mp3', 'norm.mp3', 'done')",
        )
        .bind(act)
        .execute(db)
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn the_original_choice_survives_a_restart() {
        let db = crate::reloadable_sqlite::in_memory_migrated().await;
        let act = ActId(Uuid::from_u128(1));
        insert_act_with_songs(&db, act).await;
        let before = hub(db.clone());
        assert_eq!(before.songs_of(&[act]).await.unwrap()[0].file, "norm.mp3");
        choose_original(&db, act, true).await;

        let after = hub(db.clone());
        let songs = after.songs_of(&[act]).await.unwrap();
        assert_eq!(
            (songs[0].file.as_str(), songs[0].original),
            ("orig.mp3", true)
        );

        choose_original(&db, act, false).await;
        assert_eq!(hub(db).songs_of(&[act]).await.unwrap()[0].file, "norm.mp3");
    }

    #[tokio::test]
    async fn the_queue_takes_the_original_of_an_act_set_to_it() {
        let db = crate::reloadable_sqlite::in_memory_migrated().await;
        let act = ActId(Uuid::from_u128(1));
        insert_act_with_songs(&db, act).await;
        let hub = hub(db.clone());
        hub.command(ControllerMessage::QueueAdd {
            act_id: act,
            group_id: None,
        })
        .await
        .unwrap();
        choose_original(&db, act, true).await;
        hub.command(ControllerMessage::QueueAdd {
            act_id: act,
            group_id: None,
        })
        .await
        .unwrap();
        let queue = hub.subscribe().0.awards.queue;
        assert_eq!(
            queue.iter().map(|e| e.original).collect::<Vec<_>>(),
            [false, true]
        );
    }

    #[tokio::test]
    async fn a_new_act_plays_the_normalized_copy() {
        let db = crate::reloadable_sqlite::in_memory_migrated().await;
        let act = ActId(Uuid::from_u128(1));
        insert_act_with_songs(&db, act).await;
        let hub = hub(db);
        assert_eq!(hub.songs_of(&[act]).await.unwrap()[0].file, "norm.mp3");
    }

    #[tokio::test]
    async fn volume_is_clamped_and_kept() {
        let db = crate::reloadable_sqlite::in_memory_migrated().await;
        let hub = hub(db);
        let (a, mut a_rx) = connect(&hub, "A").await;
        hub.command(ControllerMessage::Volume { volume: 3.0 })
            .await
            .unwrap();
        assert_eq!(hub.subscribe().0.volume, 1.0);
        hub.command(ControllerMessage::Volume { volume: 0.5 })
            .await
            .unwrap();
        drain(&mut a_rx);

        // A newly selected player gets the volume.
        select(&hub, a).await;
        assert!(drain(&mut a_rx).contains(&ToPlayer::Volume { volume: 0.5 }));
    }

    #[test]
    fn messages_have_a_type_tag() {
        let message: ControllerMessage =
            serde_json::from_str(r#"{"type":"seek","position":12.5}"#).unwrap();
        assert_eq!(message, ControllerMessage::Seek { position: 12.5 });
        let json = serde_json::to_value(ToPlayer::Play).unwrap();
        assert_eq!(json, serde_json::json!({ "type": "play" }));
    }
}
