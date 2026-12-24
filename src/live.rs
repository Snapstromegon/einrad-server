//! The live bus (ADR 0038): command handlers publish what changed after their
//! commit, the websocket gateway ([`ws`]) forwards it to whoever may see it.
//!
//! At most once, nothing is stored: the database is the truth and clients
//! refetch. Events stay inside the process unless [`nats`] carries them to
//! the other servers.

pub mod nats;
pub mod ws;

use std::{fmt, str::FromStr};

use serde::Serialize;
use tokio::sync::broadcast;

use crate::{ids::UserId, player::Playback};

/// Events a socket may fall behind before it has to resync.
pub const CAPACITY: usize = 64;

/// Something a client can subscribe to; who may see it is decided in
/// [`ws`]. As text: `timeplan`, `startlist`, `playback`, `checkin`, `displays`,
/// `user.<id>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(into = "String")]
pub enum Topic {
    Timeplan,
    Startlist,
    /// What plays now; its events carry it ([`Event::Playback`]).
    Playback,
    /// Who has checked in.
    CheckIn,
    /// The paired displays.
    Displays,
    /// What concerns one user alone, e.g. their roles.
    User(UserId),
}

impl fmt::Display for Topic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Topic::Timeplan => f.write_str("timeplan"),
            Topic::Startlist => f.write_str("startlist"),
            Topic::Playback => f.write_str("playback"),
            Topic::CheckIn => f.write_str("checkin"),
            Topic::Displays => f.write_str("displays"),
            Topic::User(id) => write!(f, "user.{id}"),
        }
    }
}

#[derive(Debug, thiserror::Error)]
#[error("Unbekanntes Thema: {0}")]
pub struct UnknownTopic(String);

impl FromStr for Topic {
    type Err = UnknownTopic;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "timeplan" => Ok(Topic::Timeplan),
            "startlist" => Ok(Topic::Startlist),
            "playback" => Ok(Topic::Playback),
            "checkin" => Ok(Topic::CheckIn),
            "displays" => Ok(Topic::Displays),
            _ => s
                .strip_prefix("user.")
                .and_then(|id| id.parse().ok())
                .map(Topic::User)
                .ok_or_else(|| UnknownTopic(s.into())),
        }
    }
}

impl From<Topic> for String {
    fn from(topic: Topic) -> Self {
        topic.to_string()
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Event {
    /// What the topic stands for changed; no data, the client refetches.
    Changed(Topic),
    /// What plays now on this server's players. It stays in this server, as
    /// another one's hub would tell its own, empty one (ADR 0038).
    Playback(Playback),
    /// Anything may have changed, e.g. the database was replaced: goes to
    /// every socket.
    Resync,
}

impl From<Topic> for Event {
    fn from(topic: Topic) -> Self {
        Event::Changed(topic)
    }
}

#[derive(Debug, Clone)]
pub struct LiveBus {
    /// What this server's sockets get.
    local: broadcast::Sender<Event>,
    /// What was published here, for [`nats`] to carry away. Apart from
    /// `local`, so that what comes from the broker isn't sent back.
    outgoing: broadcast::Sender<Event>,
}

impl Default for LiveBus {
    fn default() -> Self {
        Self {
            local: broadcast::Sender::new(CAPACITY),
            outgoing: broadcast::Sender::new(CAPACITY),
        }
    }
}

impl LiveBus {
    /// Call it right after the commit, with nothing that can fail or wait in
    /// between, or the event gets lost.
    pub fn publish(&self, event: impl Into<Event>) {
        let event = event.into();
        self.deliver(event);
        if !matches!(event, Event::Playback(_)) {
            // Nobody listening is fine: no broker is configured.
            let _ = self.outgoing.send(event);
        }
    }

    /// To this server's sockets only.
    fn deliver(&self, event: Event) {
        // Nobody listening is fine.
        let _ = self.local.send(event);
    }

    #[must_use]
    pub fn subscribe(&self) -> broadcast::Receiver<Event> {
        self.local.subscribe()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn topics_round_trip_as_text() {
        for topic in [
            Topic::Timeplan,
            Topic::Startlist,
            Topic::Playback,
            Topic::CheckIn,
            Topic::Displays,
            Topic::User(UserId::new()),
        ] {
            assert_eq!(topic.to_string().parse::<Topic>().unwrap(), topic);
        }
        for unknown in ["", "user", "user.x", "Timeplan", "Playback"] {
            assert!(unknown.parse::<Topic>().is_err(), "{unknown}");
        }
    }
}
