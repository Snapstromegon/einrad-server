//! `GET /api/ws/player?mode=controller|player&kind=web|cli&name=…&id=…`: the
//! websocket of remote playback. Both modes need the permission to control
//! the music; the sound desk logs in with the Music control role, too.
//!
//! The permission is looked up again for every message in either direction,
//! and a socket that lost it is closed with [`ACCESS_LOST`]. If the database
//! can't be read, a music control is refused, but a player carries on: what
//! it gets was permitted when it was sent, and a lost pause is worse.
//!
//! The server pings both modes every [`PING_EVERY`](super::PING_EVERY) and
//! closes a connection that sent nothing for
//! [`IDLE_TIMEOUT`](super::IDLE_TIMEOUT), so a player whose network is gone
//! is noticed without a closing handshake. A player connection that a newer
//! one of the same player (same `id`) replaced is closed with [`REPLACED`].

use crate::ids::{ConnectionId, PlayerId};
use std::sync::Arc;

use axum::{
    Extension,
    body::Bytes,
    extract::{
        Query, WebSocketUpgrade,
        ws::{CloseFrame, Message, Utf8Bytes, WebSocket, close_code},
    },
    response::Response,
};
use axum_extra::extract::CookieJar;
use serde::{Deserialize, Serialize};
use tokio::{
    sync::broadcast::error::RecvError,
    time::{Duration, Instant, Interval, MissedTickBehavior, interval_at, sleep_until},
};
use tracing::{info, warn};

use super::{
    ControllerMessage, HubState, PlayerConnection, PlayerHub, PlayerKind, PlayerMessage, Timing,
    ToController, ToPlayer,
};
use crate::{
    http_server::extractor::auth::Granted,
    jwt::JWTConfig,
    live::ws::Viewer,
    reloadable_sqlite::ReloadableSqlite,
    roles::{Permission, permit},
};

/// The close code of a player connection that a newer connection of the
/// same player took over, e.g. the same page open twice.
pub const REPLACED: u16 = 4000;
/// The close code of a socket whose login or role no longer allows
/// controlling the music. Web pages stop reconnecting until the permission is
/// back; `cup-player` keeps trying with backoff.
pub const ACCESS_LOST: u16 = 4001;
/// Shown by the client as it is.
const ACCESS_LOST_REASON: &str = "Kein Zugriff mehr: abgemeldet oder Rolle entzogen.";

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Controller,
    Player,
}

/// The players that connect over the websocket; the server player doesn't.
#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RemoteKind {
    #[default]
    Web,
    Cli,
}

impl From<RemoteKind> for PlayerKind {
    fn from(kind: RemoteKind) -> Self {
        match kind {
            RemoteKind::Web => PlayerKind::Web,
            RemoteKind::Cli => PlayerKind::Cli,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct PlayerQuery {
    mode: Mode,
    /// Players: the web player page (default) or `cup-player`.
    #[serde(default)]
    kind: RemoteKind,
    /// The player's name, shown in the music control.
    name: Option<String>,
    /// The player's id, a UUID the page keeps across reconnects. A missing
    /// or invalid one gets a fresh id.
    id: Option<String>,
}

pub async fn player_ws(
    upgrade: WebSocketUpgrade,
    _: Granted<permit::ControlMusic>,
    cookies: CookieJar,
    Query(query): Query<PlayerQuery>,
    Extension(hub): Extension<Arc<PlayerHub>>,
    Extension(jwt): Extension<Arc<JWTConfig>>,
    Extension(db): Extension<ReloadableSqlite>,
) -> Response {
    let viewer = Viewer { cookies, jwt, db };
    upgrade.on_upgrade(move |socket| async move {
        match query.mode {
            Mode::Controller => controller(socket, hub, viewer).await,
            Mode::Player => {
                let name = query
                    .name
                    .map(|name| name.trim().chars().take(60).collect::<String>())
                    .filter(|name| !name.is_empty())
                    .unwrap_or_else(|| match query.kind {
                        RemoteKind::Web => "Web-Player".into(),
                        RemoteKind::Cli => "CLI-Player".into(),
                    });
                let id = query.id.and_then(|id| id.trim().parse::<PlayerId>().ok());
                player(socket, hub, viewer, id, name, query.kind.into()).await;
            }
        }
    })
}

fn text<T: Serialize>(message: &T) -> Message {
    Message::Text(Utf8Bytes::from(
        serde_json::to_string(message).expect("messages serialize"),
    ))
}

/// Whether the other end may still control the music; `None` if that
/// couldn't be read.
async fn permitted(viewer: &Viewer) -> Option<bool> {
    viewer.may(Permission::ControlMusic).await
}

async fn close(socket: &mut WebSocket, code: u16, reason: &'static str) {
    let close = CloseFrame {
        code,
        reason: reason.into(),
    };
    let _ = socket.send(Message::Close(Some(close))).await;
}

/// Sends the state to a music control that may see it; false ends the
/// connection. After a failed read it is closed for the client to reconnect
/// and get a fresh one.
async fn send_state(socket: &mut WebSocket, viewer: &Viewer, state: HubState) -> bool {
    match permitted(viewer).await {
        Some(true) => socket
            .send(text(&ToController::State(Box::new(state))))
            .await
            .is_ok(),
        Some(false) => {
            close(socket, ACCESS_LOST, ACCESS_LOST_REASON).await;
            false
        }
        None => {
            close(socket, close_code::ERROR, "database error").await;
            false
        }
    }
}

/// Pings the peer, and notices when it went silent: nothing, not even a
/// pong, for the idle timeout.
pub(crate) struct Heartbeat {
    ping: Interval,
    last_seen: Instant,
    idle_timeout: Duration,
}

pub(crate) enum Beat {
    Ping,
    Silent,
}

impl Heartbeat {
    pub(crate) fn new(timing: Timing) -> Self {
        let now = Instant::now();
        let mut ping = interval_at(now + timing.ping_every, timing.ping_every);
        ping.set_missed_tick_behavior(MissedTickBehavior::Delay);
        Self {
            ping,
            last_seen: now,
            idle_timeout: timing.idle_timeout,
        }
    }

    /// Time to ping, or the peer went silent.
    pub(crate) async fn next(&mut self) -> Beat {
        tokio::select! {
            _ = self.ping.tick() => Beat::Ping,
            () = sleep_until(self.last_seen + self.idle_timeout) => Beat::Silent,
        }
    }

    /// Any message counts.
    pub(crate) fn seen(&mut self) {
        self.last_seen = Instant::now();
    }

    /// Pings; false if the connection is gone or silent.
    pub(crate) async fn handle(&self, beat: Beat, socket: &mut WebSocket) -> bool {
        match beat {
            Beat::Ping => socket.send(Message::Ping(Bytes::new())).await.is_ok(),
            Beat::Silent => {
                info!("Closing a silent websocket");
                false
            }
        }
    }
}

async fn controller(socket: WebSocket, hub: Arc<PlayerHub>, viewer: Viewer) {
    let connection = hub.controller_connected();
    run_controller(socket, &hub, &viewer, connection).await;
    hub.controller_gone(connection);
}

async fn run_controller(
    mut socket: WebSocket,
    hub: &PlayerHub,
    viewer: &Viewer,
    connection: ConnectionId,
) {
    let mut heartbeat = Heartbeat::new(hub.timing());
    let (state, mut updates) = hub.subscribe();
    if !send_state(&mut socket, viewer, state).await {
        return;
    }
    loop {
        tokio::select! {
            update = updates.recv() => {
                let state = match update {
                    Ok(state) => state,
                    // Too slow for the updates: send the latest state instead.
                    Err(RecvError::Lagged(_)) => {
                        let (state, fresh) = hub.subscribe();
                        updates = fresh;
                        state
                    }
                    Err(RecvError::Closed) => return,
                };
                if !send_state(&mut socket, viewer, state).await {
                    return;
                }
            }
            beat = heartbeat.next() => {
                if !heartbeat.handle(beat, &mut socket).await {
                    return;
                }
            }
            message = socket.recv() => {
                let Some(Ok(message)) = message else { return };
                heartbeat.seen();
                let Message::Text(json) = message else { continue };
                let permitted = permitted(viewer).await;
                if permitted == Some(false) {
                    return close(&mut socket, ACCESS_LOST, ACCESS_LOST_REASON).await;
                }
                let reply = match serde_json::from_str::<ControllerMessage>(&json) {
                    // Sent every second: dropped silently.
                    Ok(ControllerMessage::LocalPlayback(_)) if permitted.is_none() => None,
                    Ok(_) if permitted.is_none() => Some(
                        "Die Berechtigung konnte nicht geprüft werden. Bitte erneut versuchen."
                            .into(),
                    ),
                    Ok(ControllerMessage::LocalPlayback(playback)) => {
                        hub.local_playback(connection, playback);
                        None
                    }
                    Ok(command) => hub.command(command).await.err(),
                    Err(e) => Some(format!("Unbekannter Befehl: {e}")),
                };
                if let Some(message) = reply
                    && socket.send(text(&ToController::Error { message })).await.is_err()
                {
                    return;
                }
            }
        }
    }
}

async fn player(
    mut socket: WebSocket,
    hub: Arc<PlayerHub>,
    viewer: Viewer,
    id: Option<PlayerId>,
    name: String,
    kind: PlayerKind,
) {
    let mut heartbeat = Heartbeat::new(hub.timing());
    let PlayerConnection {
        id,
        serial,
        mut commands,
    } = hub.register(id, name, kind).await;
    loop {
        tokio::select! {
            command = commands.recv() => {
                let Some(command) = command else {
                    // A newer connection of this player took over.
                    close(&mut socket, REPLACED, "replaced by a newer connection").await;
                    break;
                };
                if permitted(&viewer).await == Some(false) {
                    close(&mut socket, ACCESS_LOST, ACCESS_LOST_REASON).await;
                    break;
                }
                if socket.send(text::<ToPlayer>(&command)).await.is_err() {
                    break;
                }
            }
            beat = heartbeat.next() => {
                if !heartbeat.handle(beat, &mut socket).await {
                    break;
                }
            }
            message = socket.recv() => {
                let Some(Ok(message)) = message else { break };
                heartbeat.seen();
                let Message::Text(json) = message else { continue };
                if permitted(&viewer).await == Some(false) {
                    close(&mut socket, ACCESS_LOST, ACCESS_LOST_REASON).await;
                    break;
                }
                match serde_json::from_str::<PlayerMessage>(&json) {
                    Ok(PlayerMessage::Status(status)) => hub.status(id, status),
                    Err(e) => warn!("Unknown player message: {e}"),
                }
            }
        }
    }
    hub.disconnected(id, serial);
}
