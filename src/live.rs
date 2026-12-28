//! The live bus (ADR 0038): command handlers publish what changed after their
//! commit, the websocket gateway ([`ws`]) forwards it to whoever may see it.
//!
//! At most once, nothing is stored: the database is the truth and clients
//! refetch. Events are serializable and their topics dot-separated subjects,
//! so a broker can carry them.

pub mod ws;

use std::{fmt, str::FromStr};

use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;

use crate::ids::UserId;

/// Events a socket may fall behind before it has to resync.
pub const CAPACITY: usize = 64;

/// Something a client can subscribe to; who may see it is decided in
/// [`ws`]. As text: `timeplan`, `startlist`, `user.<id>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(into = "String", try_from = "String")]
pub enum Topic {
    Timeplan,
    Startlist,
    /// What concerns one user alone, e.g. their roles.
    User(UserId),
}

impl fmt::Display for Topic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Topic::Timeplan => f.write_str("timeplan"),
            Topic::Startlist => f.write_str("startlist"),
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
            _ => s
                .strip_prefix("user.")
                .and_then(|id| id.parse().ok())
                .map(Topic::User)
                .ok_or_else(|| UnknownTopic(s.into())),
        }
    }
}

impl TryFrom<String> for Topic {
    type Error = UnknownTopic;

    fn try_from(s: String) -> Result<Self, Self::Error> {
        s.parse()
    }
}

impl From<Topic> for String {
    fn from(topic: Topic) -> Self {
        topic.to_string()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Event {
    /// What the topic stands for changed; no data, the client refetches.
    Changed(Topic),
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
pub struct LiveBus(broadcast::Sender<Event>);

impl Default for LiveBus {
    fn default() -> Self {
        Self(broadcast::Sender::new(CAPACITY))
    }
}

impl LiveBus {
    /// Call it right after the commit, with nothing that can fail or wait in
    /// between, or the event gets lost.
    pub fn publish(&self, event: impl Into<Event>) {
        // Nobody listening is fine.
        let _ = self.0.send(event.into());
    }

    #[must_use]
    pub fn subscribe(&self) -> broadcast::Receiver<Event> {
        self.0.subscribe()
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
            Topic::User(UserId::new()),
        ] {
            assert_eq!(topic.to_string().parse::<Topic>().unwrap(), topic);
        }
        for unknown in ["", "user", "user.x", "Timeplan", "playback"] {
            assert!(unknown.parse::<Topic>().is_err(), "{unknown}");
        }
    }
}
