//! Carries the live bus between servers over core NATS (ADR 0038).
//!
//! An event is just its subject, `<prefix>.<topic>` or `<prefix>.resync`,
//! without payload. A server serves its own sockets itself and the broker
//! doesn't echo, so each socket gets each event once.

use std::{sync::Arc, time::Duration};

use async_nats::{Client, ConnectOptions, ServerAddr, Subject, connection::State};
use futures_util::StreamExt;
use tokio::sync::{Notify, broadcast, broadcast::error::RecvError};
use tracing::{error, warn};

use super::{Event, LiveBus};
use crate::config::NatsConfig;

pub const DEFAULT_SUBJECT_PREFIX: &str = "cup";

/// How soon a silently dead connection is noticed.
const PING_INTERVAL: Duration = Duration::from_secs(10);

/// Connects `bus` to the configured broker, if any, in the background. A
/// broker that is missing or wrongly configured is logged and nothing else.
pub fn start(bus: &LiveBus, config: &NatsConfig) {
    let Some(url) = &config.url else { return };
    let link = match Link::new(bus.clone(), url, config) {
        Ok(link) => link,
        Err(reason) => {
            error!("NATS is off, live events stay in this server: {reason}");
            return;
        }
    };
    // Subscribed here, so nothing published from now on is missed.
    let outgoing = bus.outgoing.subscribe();
    tokio::spawn(link.run(outgoing));
}

struct Link {
    bus: LiveBus,
    server: ServerAddr,
    credentials: Option<(String, String)>,
    prefix: String,
}

impl Link {
    fn new(bus: LiveBus, url: &str, config: &NatsConfig) -> Result<Self, &'static str> {
        // The messages must not quote the URL: it may hold a password.
        let server: ServerAddr = url.parse().map_err(|_| "the URL is invalid")?;
        if server.username().is_some() || server.password().is_some() {
            return Err("set user and password on their own, not in the URL");
        }
        let credentials = match (&config.user, &config.password) {
            (Some(user), Some(password)) => Some((user.clone(), password.clone())),
            (None, None) => None,
            _ => return Err("user and password are needed together"),
        };
        let prefix = config
            .subject_prefix
            .clone()
            .unwrap_or_else(|| DEFAULT_SUBJECT_PREFIX.into());
        // One token: `cup.>` would also match the prefix `cup.staging`.
        let token = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
        if !prefix.chars().all(token) {
            return Err("the subject prefix may only hold letters, digits, - and _");
        }
        Ok(Self {
            bus,
            server,
            credentials,
            prefix,
        })
    }

    async fn run(self, mut outgoing: broadcast::Receiver<Event>) {
        let connected = Arc::new(Notify::new());
        let (notify, bus) = (connected.clone(), self.bus.clone());
        let mut options = ConnectOptions::new()
            .name("einrad-server")
            .no_echo()
            .retry_on_initial_connect()
            .ping_interval(PING_INTERVAL)
            .event_callback(move |event| {
                match event {
                    async_nats::Event::Connected => notify.notify_one(),
                    // Incoming events were dropped.
                    async_nats::Event::SlowConsumer(_) => bus.deliver(Event::Resync),
                    _ => {}
                }
                async {}
            });
        if let Some((user, password)) = self.credentials.clone() {
            options = options.user_and_password(user, password);
        }
        // Returns without waiting for the broker.
        let client = match options.connect(self.server.clone()).await {
            Ok(client) => client,
            Err(e) => return error!("NATS is off: {e}"),
        };
        let mut incoming = match client.subscribe(format!("{}.>", self.prefix)).await {
            Ok(incoming) => incoming,
            Err(e) => return error!("NATS is off: {e}"),
        };
        loop {
            tokio::select! {
                event = outgoing.recv() => match event {
                    Ok(event) => self.send(&client, event).await,
                    Err(RecvError::Lagged(_)) => self.send(&client, Event::Resync).await,
                    Err(RecvError::Closed) => return,
                },
                message = incoming.next() => {
                    let Some(message) = message else { return };
                    match self.decode(&message.subject, &message.payload) {
                        Some(event) => self.bus.deliver(event),
                        None => warn!("Dropped an unknown NATS message on {:?}", message.subject),
                    }
                }
                // Also the first time. Both directions may have missed
                // events: ours and those of the others.
                () = connected.notified() => {
                    // The subscription is on its way once this returns.
                    if let Err(e) = client.flush().await {
                        warn!("Couldn't flush to NATS: {e}");
                    }
                    self.bus.deliver(Event::Resync);
                    self.send(&client, Event::Resync).await;
                }
            }
        }
    }

    /// Without a connection the event is dropped rather than queued: the
    /// `Resync` of the next connect stands for it.
    async fn send(&self, client: &Client, event: Event) {
        if client.connection_state() != State::Connected {
            return;
        }
        let subject = Subject::from(match event {
            Event::Changed(topic) => format!("{}.{topic}", self.prefix),
            Event::Resync => format!("{}.resync", self.prefix),
            // Not published to the broker, see `LiveBus::publish`.
            Event::Playback(_) => return,
        });
        if let Err(e) = client.publish(subject, Default::default()).await {
            warn!("Couldn't publish to NATS: {e}");
        }
    }

    /// The broker is not trusted: `None` for anything but our own events.
    fn decode(&self, subject: &str, payload: &[u8]) -> Option<Event> {
        let name = subject.strip_prefix(&self.prefix)?.strip_prefix('.')?;
        match name {
            _ if !payload.is_empty() => None,
            "resync" => Some(Event::Resync),
            // Never carried, see `Event::Playback`.
            "playback" => None,
            _ => name.parse().ok().map(Event::Changed),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::live::Topic;

    fn link(url: &str, config: &NatsConfig) -> Result<Link, &'static str> {
        Link::new(LiveBus::default(), url, config)
    }

    #[test]
    fn only_our_own_events_are_decoded() {
        let link = link("nats://localhost", &NatsConfig::default()).unwrap();
        assert_eq!(
            link.decode("cup.timeplan", b""),
            Some(Event::Changed(Topic::Timeplan))
        );
        assert_eq!(link.decode("cup.resync", b""), Some(Event::Resync));
        for (subject, payload) in [
            ("cup.secrets", &b""[..]),
            ("cup.timeplan.extra", b""),
            ("cup.timeplan", b"x"),
            ("cup.playback", b""),
            ("cup.playback", b"x"),
            ("cupx.timeplan", b""),
            ("cup", b""),
        ] {
            assert_eq!(link.decode(subject, payload), None, "{subject}");
        }
    }

    #[test]
    fn a_wrong_configuration_is_refused_without_quoting_it() {
        let refused = |url: &str, config: NatsConfig| link(url, &config).err().expect(url);
        for url in ["nats://geheim@localhost", "nats://max:geheim@localhost"] {
            assert!(!refused(url, NatsConfig::default()).contains("geheim"));
        }
        refused("not a url", NatsConfig::default());
        refused(
            "nats://localhost",
            NatsConfig {
                user: Some("cup".into()),
                ..Default::default()
            },
        );
        refused(
            "nats://localhost",
            NatsConfig {
                subject_prefix: Some("cup.staging".into()),
                ..Default::default()
            },
        );
    }
}
