# Video qualification settings live in their own tables, secrets in clear text for now

The 2027+ video qualification workflow (#412) is configured per competition (#415) without hard-coding the 2026 form or rules. The settings are not part of `competition.toml`: they hold secrets, and the competition file is exported and shared.

**Three tables, one migration.** `video_qualification_settings` has one row per competition database (ADR 0001, `CHECK (id = 1)` like ADR 0028), one typed column per setting: the mode, the form source, contacts, recipient lists, eligible act types and the deadline. `nextcloud_profiles` holds named Nextcloud WebDAV profiles (instance URL, a dedicated read-only account, its app password). `video_share_roots` holds public share roots (instance URL, share token, share password) with an optional profile plus folder path that maps a share to a user folder of that WebDAV account, for shares that disallow downloads. Neither profiles nor share roots nor any secret are in the competition export or import.

**The database enforces the rules it can.** A mode other than `off` needs a form source; a `custom` source needs a URL; an `uploaded` source needs a stored PDF; a share root's profile and folder come together; profile names and `(instance URL, share token)` are unique; a profile a share root uses can't be deleted (foreign key). The handlers check the same rules first, only to word the error for the admin. The form source is never replaced by another when one is unusable: an external URL that is down is shown as down, not swapped for the bundled PDF.

**Modes.** `off` (default), `link_to_form`, `link_tracking`, `on`, `on_without_rep_mail`; each adds to the one before (see #412 for the matrix). A mode change deletes nothing: `off` only stops new club actions, which the club endpoints (#416) enforce by reading the mode. This change only stores and exposes it.

**Form sources.** The 2026 PDF built into the binary (`include_bytes!`, like the logo and break image defaults), the federation's predefined URL, a custom URL, or an uploaded PDF in the data folder `video_forms` (ADR 0026; the database stores the bare file name). Serving the chosen form to clubs belongs to #416.

**Deadline.** An RFC 3339 timestamp, edited like the registration end: a `datetime-local` value in the admin browser's offset. Submissions close at or after it.

**Secrets are stored in clear text for now and are write-only.** The API never returns an app password or share password, only whether a share has one; leaving the field out on an edit keeps the stored value. Bodies with secrets print them through `Redacted` and are skipped in tracing spans. **Encryption at rest is deferred**: the database file and its backups hold these secrets readable, so they must be handled like the JWT secret in `system_settings` until it is built. The Nextcloud accounts should be dedicated and read-only so a leak is limited.
