//! `GET /api/ws/live`: the websocket of live events (ADR 0038).
//!
//! The client sends [`LiveSubscribe`]s with the topics it wants and gets
//! [`LiveMessage`]s. Anyone may connect. Whether a viewer may see a topic
//! is looked up again for **every** event, so a changed role, a deleted user,
//! an expired login or an unpublished start list apply to the next one. If the
//! lookup itself fails, the viewer gets a `resync` instead of the change.
//!
//! Browsers can't see pings, so each one comes with a `heartbeat` message: a
//! client that misses them knows its connection is dead.
//!
//! The login is the `jwt` cookie of the upgrade request: after logging in or
//! out the client has to reconnect.

use std::{collections::HashSet, sync::Arc};

use axum::{
    Extension,
    extract::{
        WebSocketUpgrade,
        ws::{Message, Utf8Bytes, WebSocket},
    },
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use axum_extra::extract::CookieJar;
use serde::{Deserialize, Serialize};
use tokio::{
    sync::broadcast::{Receiver, error::RecvError},
    time::timeout,
};
use tracing::error;
use url::{Position, Url};
use utoipa::ToSchema;

use super::{Event, LiveBus, Topic};
use crate::{
    http_server::{
        HttpError, HttpServerOptions,
        extractor::{
            auth::{self, Auth},
            startlist::startlist_visible,
        },
    },
    jwt::JWTConfig,
    player::{IDLE_TIMEOUT, Playback, Timing, ws::Heartbeat},
    rack::{self, Rack},
    reloadable_sqlite::ReloadableSqlite,
    roles::Permission,
};

/// The biggest message a client may send; a subscription is far smaller.
pub const MAX_MESSAGE_BYTES: usize = 4096;

#[derive(Debug, Deserialize, ToSchema)]
pub struct LiveSubscribe {
    /// Every topic the client wants from now on: `timeplan`, `startlist`,
    /// `playback`, `checkin`, `displays`, `user.<own id>`.
    pub topics: Vec<String>,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum LiveMessage {
    /// The topics are subscribed, whether or not the viewer may see them:
    /// later changes are sent, so fetch now.
    Subscribed {
        #[schema(value_type = Vec<String>)]
        topics: Vec<Topic>,
    },
    /// Refetch what the topic stands for.
    Changed {
        #[schema(value_type = String)]
        topic: Topic,
    },
    /// What plays now, for the topic `playback`.
    Playback { playback: Playback },
    /// Events may be missing: refetch everything.
    Resync,
    /// Sent at every ping; a client that stops getting them reconnects.
    Heartbeat,
    /// A message was refused; the subscription is as before.
    Error { message: String },
}

/// What the lookups need to tell who is on the other end of a websocket.
pub(crate) struct Viewer {
    pub(crate) cookies: CookieJar,
    pub(crate) jwt: Arc<JWTConfig>,
    pub(crate) db: ReloadableSqlite,
}

impl Viewer {
    /// Whether the viewer holds `permission` now; `None` if the database
    /// couldn't be read.
    pub(crate) async fn may(&self, permission: Permission) -> Option<bool> {
        match self.auth().await {
            Ok(auth) => Some(auth.is_some_and(|auth| auth.can(permission))),
            Err(auth::Error::Database) => None,
            Err(_) => Some(false),
        }
    }

    /// Who is on the other end, as the database knows them now.
    async fn auth(&self) -> Result<Option<Auth>, auth::Error> {
        Auth::lookup(&self.cookies, &self.jwt, &self.db).await
    }

    /// The one audience rule of each topic; `None` if it couldn't be looked up.
    async fn may_see(&self, topic: Topic, rack: &Rack) -> Option<bool> {
        match topic {
            Topic::Timeplan | Topic::Startlist => {
                let visible = async {
                    let pool = self.db.get().await.clone();
                    // A published plan of the rack is public here (ADR 0044).
                    Ok::<_, HttpError>(
                        rack::publishes_plan(&pool, rack).await?
                            || startlist_visible(&self.cookies, &self.jwt, &self.db).await?,
                    )
                };
                visible
                    .await
                    .inspect_err(|e| error!("Couldn't check access to {topic}: {e}"))
                    .ok()
            }
            Topic::Playback => self.may(Permission::ViewPlayback).await,
            Topic::CheckIn => self.may(Permission::CheckIn).await,
            Topic::Displays => self.may(Permission::ControlMusic).await,
            Topic::User(user_id) => match self.auth().await {
                Ok(auth) => Some(auth.is_some_and(|auth| auth.user_id == user_id)),
                Err(auth::Error::Database) => None,
                Err(_) => Some(false),
            },
        }
    }
}

pub async fn live_ws(
    upgrade: WebSocketUpgrade,
    headers: HeaderMap,
    cookies: CookieJar,
    Extension(options): Extension<Arc<HttpServerOptions>>,
    Extension(jwt): Extension<Arc<JWTConfig>>,
    Extension(db): Extension<ReloadableSqlite>,
    Extension(live): Extension<LiveBus>,
) -> Response {
    if !origin_allowed(&headers, &options.base_url) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let viewer = Viewer { cookies, jwt, db };
    upgrade
        .max_message_size(MAX_MESSAGE_BYTES)
        .max_frame_size(MAX_MESSAGE_BYTES)
        .on_upgrade(move |socket| run(socket, live, viewer, options))
}

/// Browsers send the page's origin: it has to be the configured base URL or
/// the host the request went to (a LAN address, the dev server). Other
/// clients send none.
fn origin_allowed(headers: &HeaderMap, base_url: &str) -> bool {
    let Some(origin) = headers.get(header::ORIGIN) else {
        return true;
    };
    let Some(origin) = origin.to_str().ok().and_then(|o| Url::parse(o).ok()) else {
        return false;
    };
    Url::parse(base_url).is_ok_and(|base| base.origin() == origin.origin())
        || headers.get(header::HOST).is_some_and(|host| {
            host.as_bytes() == origin[Position::BeforeHost..Position::AfterPort].as_bytes()
        })
}

/// False if the client is gone or doesn't take the message: a stalled one
/// must not keep its task and buffers forever.
async fn send(socket: &mut WebSocket, message: &LiveMessage) -> bool {
    let json = serde_json::to_string(message).expect("messages serialize");
    let message = Message::Text(Utf8Bytes::from(json));
    matches!(
        timeout(IDLE_TIMEOUT, socket.send(message)).await,
        Ok(Ok(()))
    )
}

/// The message to answer with, after applying a subscription.
fn subscribe(json: &str, topics: &mut HashSet<Topic>) -> LiveMessage {
    let parsed = serde_json::from_str::<LiveSubscribe>(json)
        .map_err(|e| format!("Unbekannte Nachricht: {e}"))
        .and_then(|message| {
            message
                .topics
                .iter()
                .map(|topic| topic.parse::<Topic>().map_err(|e| e.to_string()))
                .collect::<Result<HashSet<_>, _>>()
        });
    match parsed {
        Ok(wanted) => {
            *topics = wanted;
            LiveMessage::Subscribed {
                topics: topics.iter().copied().collect(),
            }
        }
        Err(message) => LiveMessage::Error { message },
    }
}

async fn run(
    mut socket: WebSocket,
    live: LiveBus,
    viewer: Viewer,
    options: Arc<HttpServerOptions>,
) {
    let mut events: Receiver<Event> = live.subscribe();
    let mut topics = HashSet::new();
    let mut heartbeat = Heartbeat::new(Timing::default());
    loop {
        let reply = tokio::select! {
            event = events.recv() => match event {
                Ok(Event::Changed(topic)) => {
                    if !topics.contains(&topic) {
                        continue;
                    }
                    match viewer.may_see(topic, &options.rack).await {
                        Some(true) => LiveMessage::Changed { topic },
                        Some(false) => continue,
                        // Nothing gets lost and nothing leaks.
                        None => LiveMessage::Resync,
                    }
                }
                Ok(Event::Playback(playback)) => {
                    if !topics.contains(&Topic::Playback) {
                        continue;
                    }
                    // Looked up once: whether, and how much of it.
                    match viewer.auth().await {
                        Ok(Some(auth)) if auth.can(Permission::ViewPlayback) => {
                            LiveMessage::Playback { playback: playback.seen_by(&auth) }
                        }
                        Err(auth::Error::Database) => LiveMessage::Resync,
                        _ => continue,
                    }
                }
                Ok(Event::Resync) | Err(RecvError::Lagged(_)) => LiveMessage::Resync,
                Err(RecvError::Closed) => return,
            },
            beat = heartbeat.next() => {
                match timeout(IDLE_TIMEOUT, heartbeat.handle(beat, &mut socket)).await {
                    Ok(true) => LiveMessage::Heartbeat,
                    _ => return,
                }
            }
            message = socket.recv() => {
                // Also ends the socket on a message over the size limit.
                let Some(Ok(message)) = message else { return };
                heartbeat.seen();
                let Message::Text(json) = message else { continue };
                subscribe(&json, &mut topics)
            }
        };
        if !send(&mut socket, &reply).await {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_our_own_pages_and_non_browsers_connect() {
        let allowed = |origin: Option<&str>, host: &str| {
            let mut headers = HeaderMap::new();
            headers.insert(header::HOST, host.parse().unwrap());
            if let Some(origin) = origin {
                headers.insert(header::ORIGIN, origin.parse().unwrap());
            }
            origin_allowed(&headers, "https://cup.example.org/")
        };
        assert!(allowed(None, "cup.example.org"));
        // Behind a proxy that rewrites the host.
        assert!(allowed(Some("https://cup.example.org"), "localhost:3000"));
        // By LAN address, or through the dev server's proxy.
        assert!(allowed(Some("http://192.168.0.5:3000"), "192.168.0.5:3000"));
        assert!(allowed(Some("http://localhost:5173"), "localhost:5173"));
        assert!(!allowed(Some("https://evil.example"), "cup.example.org"));
        assert!(!allowed(Some("http://localhost:5173"), "localhost:3000"));
        assert!(!allowed(Some("null"), "cup.example.org"));
    }
}
