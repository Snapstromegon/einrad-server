# Stored files go through a storage trait, with an index of every file in the database

Songs, images, videos and DB backups are stored through one `Storage` trait instead of direct file or column access. The first implementations are the filesystem and "embedded in the database"; WebDAV (Nextcloud) and S3 follow. This replaces the last paragraph of ADR 0026 ("no storage interface yet"): the second engine is now planned, and ADR 0010's images-in-the-database becomes one backend.

**A storage class is a kind of content with a fixed set of allowed backends**: images, songs-uploaded, songs-normalized, videos, db-backups. A system setting routes each class to one named backend instance; instances are rows in `storage_backends (id, kind, config)`, so two WebDAV or S3 endpoints can coexist. Routing is system-wide, never per competition. First start seeds a filesystem instance and an embedded instance and routes everything to the filesystem except images (embedded), which is today's behaviour.

| class | filesystem | embedded | WebDAV | S3 |
|---|---|---|---|---|
| images | yes | yes | yes | yes |
| songs-uploaded | yes | yes | yes | yes |
| songs-normalized | yes | yes | yes | yes |
| videos | yes | no | yes | yes |
| db-backups | yes | no | no | no |

**Illegal combinations are rejected by the database.** An `allowed_class_backend_kinds (class, kind)` seed table lists the pairs above; `storage_class_routes (class, backend_id, kind)` has composite foreign keys to it and to `storage_backends (id, kind)`. A route that breaks the matrix cannot be inserted. Backups stay filesystem-only because restore needs a real file on the database's filesystem for its atomic rename; an off-site copy would be a separate mirror feature, not a second primary store.

**Every stored file has a row in an index table**, written and removed by the storage itself: `id` (UUIDv7, also the storage key, ADR 0018), `class`, `backend_id`, `name`, `size`, `created_at`, optional `sha256`, optional `content_type`. "Does it exist, where is it" is answered from the database without asking the storage. Domain rows (`acts`, `competition_image`) reference it by foreign key, replacing the bare file-name columns of ADR 0026. There is no deduplication; identical uploads are separate files.

**Write order keeps failures harmless.** `put` writes the bytes, then the index row, and deletes the bytes if the row fails; `delete` removes the row, then the bytes. The worst case is an orphan. A reconcile job reports drift in both directions (rows without bytes, bytes without rows) and does not delete anything on its own.

**The trait streams.** `put(class, name, content_type, stream, len)`, `get(id, Option<Range>)`, `delete(id)`, plus `list` and `search` that return metadata only, from the index (filter by class, name substring and created range, cursor paging). Limits (size, content type) stay in the handlers for now, not in the storage.

**Handlers extract one `Storages` registry** from the axum app. It resolves class to backend for writes and the entry's own `backend_id` for reads, so changing a route affects only new files; an explicit "migrate class X to backend Y" job moves existing ones. A backend that still holds files cannot be deleted (foreign key). A storage that needs the database, such as the embedded one, is given a pool when it is created.

**Two helpers live next to the trait.** A serve helper answers Range (206), conditional requests and `Content-Disposition` from `get`, replacing `ServeFile`, so images gain Range and ETag too. `LocalProxy` is an internal read-through that copies a file into a temp path and removes it when dropped, for consumers that need a real path (ffmpeg, the local player, restore); the filesystem backend returns its real path without a copy, and output files go through a normal `put`. It is never a routable backend.

**The embedded backend keeps bytes in a separate table**, `blob_data (blob_id, data)` with `ON DELETE CASCADE`, so index queries never load bytes.

**Backend credentials sit in `storage_backends.config`**, plaintext in the database like the JWT secret (ADR 0028), write-only through the API and redacted in logs.

**Out of scope:** Kürfotos/photos (they stay external, listed from their source), changes to how backups are created or restored, admin UI and API for backends (second step), WebDAV and S3 (later steps), videos on top.

## Consequences

- Database backups contain the storage credentials and the embedded files.
- A shared conformance suite must pass for every backend (filesystem, embedded, an in-memory test backend; WebDAV and S3 via testcontainers later).
- The first slice adds the trait, registry, index, filesystem and embedded backends and a two-step migration: adopt existing song files and image BLOBs into the index and add the foreign keys, then drop the old columns in a later release. Nothing changes for users.
