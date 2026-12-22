# Live events go over a websocket gateway that checks access per delivery

Timeplan progress, playback, info boards, check-in and coming messaging features need to reach open pages without polling (issue #630). Command handlers publish an event to a **live bus** after their commit; browsers attach to one websocket on our own server, `GET /api/ws/live`, which forwards what they may see.

**Access is decided in the gateway, never in the broker, and on every delivery.** For each event and each socket subscribed to its topic, the gateway asks the database whether this viewer may see it now, with the same lookup as the HTTP extractors. There is no permission cache and no "role changed" message that security depends on: a revoked or granted role, a deleted user, an expired login and an (un)published start list apply to the next event, without reconnecting. A topic everyone may see skips the user lookup. The cost is a few indexed reads per event and socket, fine at the size of one competition. Each topic has exactly one audience rule, in one place; topics are a closed set.

**Browsers don't publish and don't reach the broker.** Changes stay HTTP commands (CQRS), so validation and permission checks stay in the handlers. Player devices and music controls keep `/api/ws/player`.

**The player websocket checks the same way.** `/api/ws/player` looks up the music control permission for every message in either direction, for music controls and player devices alike (web and `cup-player` both log in with the `jwt` cookie). A socket that lost it is closed with code 4001, and the client doesn't reconnect; a player keeps playing its song. If the database can't be read, a music control is refused, but a player carries on.

**The database stays the truth.** Events are at-most-once and nothing is stored: after connecting, reconnecting or `resync` the client refetches what it shows. Changes to it are **notices** without data, so one query decides what a viewer sees. Events that carry a payload are only for short-lived data a refetch is too slow for (playback position, volume, later messages); messages that need a history are rows in the database, with the event as their notice.

**NATS is the broker, and optional.** With a NATS URL in the system config the bus also runs over core NATS (no JetStream), with one server credential per deployment, never public. Without one it works inside the process (the venue laptop, demo and first-run setup need no extra service).

Subjects are `<prefix>.<topic>` (and `<prefix>.resync`), without payload. The prefix (default `cup`) names the deployment, so staging, previews and production can share a NATS server. It is not the competition: the current competition can change or be missing, and two deployments can hold the same one.

A server always serves its own sockets in-process and asks the broker not to echo, so each socket gets each event once, and a broker outage costs only what crosses servers. Publishing never waits: a task carries events to the broker and drops them while it is away. On every (re)connect the server sends `resync` to its own sockets and to the other servers, as either side may have missed events. An event published between that and the broker taking the subscription can still be lost; the slow refresh of the clients covers it. What the broker sends is untrusted: anything but a known subject without payload is dropped. Mosquitto is weaker at request/reply and its strengths (devices connecting directly, ACLs) are what we don't use; RabbitMQ is far too heavy for the hosts; Postgres LISTEN/NOTIFY needs Postgres and caps payloads at 8000 bytes.

The broker alone doesn't allow several instances: the player hub's state (connected players, active player, cue, volume) still lives in one process.
