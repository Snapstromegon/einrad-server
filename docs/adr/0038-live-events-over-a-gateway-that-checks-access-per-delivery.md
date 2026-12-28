# Live events go over a websocket gateway that checks access per delivery

Timeplan progress, playback, info boards, check-in and coming messaging features need to reach open pages without polling (issue #630). Command handlers publish an event to a **live bus** after their commit; browsers attach to one websocket on our own server, `GET /api/ws/live`, which forwards what they may see.

**Access is decided in the gateway, never in the broker, and on every delivery.** For each event and each socket subscribed to its topic, the gateway asks the database whether this viewer may see it now, with the same lookup as the HTTP extractors. There is no permission cache and no "role changed" message that security depends on: a revoked or granted role, a deleted user, an expired login and an (un)published start list apply to the next event, without reconnecting. If the lookup itself fails, the socket gets `resync` instead, so nothing is lost and nothing leaks. A topic everyone may see skips the user lookup. The cost is a few indexed reads per event and socket, fine at the size of one competition. Each topic has exactly one audience rule, in one place; topics are a closed set.

**Browsers don't publish and don't reach the broker.** Changes stay HTTP commands (CQRS), so validation and permission checks stay in the handlers. Player devices and music controls keep `/api/ws/player`.

**The database stays the truth.** Events are at-most-once and nothing is stored: after connecting, reconnecting or `resync` the client refetches what it shows. Changes to it are **notices** without data, so one query decides what a viewer sees. Events that carry a payload are only for short-lived data a refetch is too slow for (playback position, volume, later messages); messages that need a history are rows in the database, with the event as their notice.

**Silent connections are noticed on both ends.** The server pings and closes a socket that goes quiet. Browsers can't see pings, so each ping comes with a `heartbeat` message, and the client reconnects when it misses them.

**NATS is the broker, and optional.** The first step ships only the in-process bus; NATS follows as the next step of #630. With a NATS URL in the system config the bus runs over core NATS (no JetStream), with one server credential per deployment, never public; subjects are `cup.<competition>.<topic>`. Without one the bus works inside the process (the venue laptop, demo and first-run setup need no extra service). Mosquitto is weaker at request/reply and its strengths (devices connecting directly, ACLs) are what we don't use; RabbitMQ is far too heavy for the hosts; Postgres LISTEN/NOTIFY needs Postgres and caps payloads at 8000 bytes.

The broker alone doesn't allow several instances: the player hub's state (connected players, active player, cue, volume) still lives in one process.
