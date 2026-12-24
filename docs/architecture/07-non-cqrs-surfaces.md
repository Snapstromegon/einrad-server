# 07 · Surfaces outside commands and queries

Allowed by the target: **websockets** and **static assets**, files that are part of the build. A file that comes from state (uploaded, generated or stored at runtime) is **not** an asset. It's a query for a file ([01](01-cqrs-api.md), rule 3), even when it's binary, cacheable or loaded by an `<img>`/`<audio>`/`<link>`.

The test: if the bytes can change without a new release, it's a query.

Everything registered in `src/http_server/routes.rs` and `src/setup.rs` outside `/api/command` and `/api/query`:

| Route | Kind | Verdict |
|---|---|---|
| `/` fallback, `ServeEmbed<StaticAssets>` | Embedded frontend build | ✅ static asset |
| `GET /swagger`, `/openapi.json` | API docs, generated from the code at startup | ✅ static (changes only with a release) |
| `GET /api/ws/player` | Websocket (remote playback) | ✅ websocket. Its message types are in the OpenAPI components (`ControllerMessage`, `ToPlayer`, …), so the frontend gets typed messages. |
| `GET /api/ws/live` | Websocket (live events, ADR 0038) | ✅ websocket. `LiveSubscribe` and `LiveMessage` are in the OpenAPI components. Protocol below. |
| `GET /api/competition/logo`, `/break-image`, `/sponsors/{id}/image` | Images from the database, with ETag | ❌ file from state, becomes a query (see the table in [01](01-cqrs-api.md)) |
| `GET /api/competition/colors.css` | CSS generated from the competition's colors, with ETag | ❌ file from state, becomes a query |
| `GET /api/photos/{id}` | Photo from the photo source | ❌ file from state, becomes a query |
| `GET /api/photos/newest`, `/api/photos/random` | 302 to `/api/photos/{id}`, `no-store` | ❌ file from state; the shape is open question Q5 |
| `GET /api/db-backups/{filename}` | Admin download of a backup file | ❌ file from state, becomes `export_db_backup` |
| `GET /api/video-form/bundled` | The blank application form built into the server (#415), public | ✅ static asset |
| `GET /api/video-form/uploaded` | The uploaded form, public | ❌ file from state, becomes a query |
| ~~`/songs/*` → `ServeDir(data_path)`~~ | Song files | ✅ moved to `get_song` with login and a song-name allowlist (#433) |
| `GET /metrics` | Prometheus text, bearer token | ✅ the one documented exception (Q7): derived from state, but Prometheus sets its path and format, and only the scraper calls it. |
| `/api/setup/session` (GET+POST), `/database` (GET+POST), `/status`, `/test-mail`, `/complete` | First-run setup (ADR 0011), own router state, own `SetupAuth` | ❌ REST-style, not in OpenAPI, called with hand-written `fetch` in `cup-setup.ts` and `cup-setup-wizard.ts`. |

## Files from state as queries

What a file query keeps compared to a JSON query:

- **Bytes and content type**, declared in OpenAPI as a binary body per content type (`get_song` declares `audio/mpeg` and `audio/wav`).
- **HTTP file semantics**: `ServeFile` for files on disk (Range/206, `Last-Modified`, conditional requests); the existing ETag helper (`routes/etag.rs`) for bytes from the database.
- **Caching**: `Cache-Control` as today. The response header doesn't care whether the path says `query`.
- **A URL helper in the frontend** per file query (`songUrl(file)`), because `<img src>`, `<audio src>` and `<link href>` need a URL, not a client call.

## Setup

The setup router runs before the database exists, so it can't use the normal `Extension` layers or `Granted`. That justifies a **separate router**, not a separate API style. Target:

- `GET /api/setup/query/get_session`, `get_status`; `POST /api/setup/command/start_session` (today `POST /session`, the token exchange), `send_test_mail`, `complete_setup`.
- Added to the OpenAPI document (a second `OpenApiRouter` merged into the spec), so the setup screens use the generated client too.

## Live state

Views poll their queries (`PollController` in `frontend/src/ts/api.ts`). Live events (ADR 0038) push *"topic X changed"* notices and the client still reads through queries. A page shares one socket (`LiveHub` in `frontend/src/ts/live-socket.ts`); a component refetches through `LivePoll`, which names its topics and polls only every 60 s while events arrive. A poll polls more often than that where its callback also reads data without an event or shows what moves with the clock. A socket without a message for 30 s is dead: the hub replaces it and every component refetches. The public start list spreads its refetch after a change.

### `GET /api/ws/live`

Anyone may connect; the login is the `jwt` cookie of the upgrade request, so a client reconnects after logging in or out. A browser's `Origin` has to be the base URL or the host the request went to. JSON text messages:

| Direction | Message | Meaning |
|---|---|---|
| client | `{"topics": ["timeplan", "user.<id>"]}` | Every topic wanted from now on; replaces the set. At most 4 KiB, or the socket is closed. |
| server | `{"type": "subscribed", "topics": [...]}` | Subscribed, whether or not the viewer may see them. Fetch now: later changes are sent. |
| server | `{"type": "changed", "topic": "timeplan"}` | Refetch. |
| server | `{"type": "resync"}` | Events may be missing (the socket fell behind, the database was replaced, or the server (re)connected to NATS): refetch everything. |
| server | `{"type": "heartbeat"}` | Sent with every ping: browsers can't see those. |
| server | `{"type": "playback", "playback": {...}}` | What plays and where it is, on the `playback` topic; `volume` only for those with `control_music`. |
| server | `{"type": "error", "message": "..."}` | Unknown topic or message; the set is unchanged. |

| Topic | Changes when | Who gets it |
|---|---|---|
| `timeplan` | timeplan, its progress and order, heats, finals, whatever changes the start list, and a plan pushed by the rack (ADR 0044) | everyone once the start list is published (here or in the rack's plan), before that `ViewUnpublishedStartlist` |
| `startlist` | acts, their riders and order, categories | like `timeplan` |
| `checkin` | who has checked in, and which riders there are | `CheckIn` |
| `displays` | a display is paired, renamed, revoked or deleted | `ControlMusic` |
| `playback` | the current song, its position or the volume | `view_playback`; the event carries the state, the volume only with `control_music` |
| `user.<id>` | the user's roles | that user |

Who gets a topic is looked up for every event (`src/live/ws.rs`). A viewer without access gets nothing, so after unpublishing, anonymous clients are not told. Events are at-most-once, and predicted times move with the clock without one: clients keep a slow refresh. The server pings every 10 s and closes a socket that is silent for 30 s or doesn't take a message. A lookup that fails sends `resync` instead.

### Between servers

With `[nats] url` (`NATS_URL`) set, `src/live/nats.rs` carries the live bus over core NATS: one subject `<prefix>.<topic>` or `<prefix>.resync` per event, no payload. Sockets and their access checks stay the same; the broker knows no users. Playback events stay on their own server and never go over NATS. See ADR 0038.
