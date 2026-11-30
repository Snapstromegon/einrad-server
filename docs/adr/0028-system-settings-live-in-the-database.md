# Some system settings live in the database, the JWT secret first

The JWT secret moves out of `config.toml` into a `system_settings` table (SQLite). More system settings will follow, so the table is not specific to the secret. This amends ADR 0005 and ADR 0011, which said the system config stays file- and environment-based and that the first-run setup only writes that file. It is no longer true for the settings that live in the database; everything else in the system config (address, database, SMTP, tokens) still comes from the file, environment and CLI.

**The table has one row and one typed column per setting**, not key/value rows. The row is enforced with `CHECK (id = 1)` and inserted by the migration; a column is `NULL` while its setting is unset. In the server, `SystemSettings` is a struct with one typed `Option` field per setting, read as a whole and updated one field at a time, so there are no stringly-typed key lookups. The reason is that the settings are then type checked (by SQLite's STRICT table and by the compiler) and tied to the migrations and with that to the server version. Adding a setting later is a migration adding a column plus a typed field in `src/system_settings.rs`; there is no way to add one without both.

**The database holds the value in use.** A value set by a CLI flag, the environment or the config file updates the stored one at startup, so the precedence stays CLI/environment, then file, and the database is last. Without a configured value, the stored one is used. Because a configured value is always written through, an operator who still keeps `jwt_secret` in `config.toml` or `JWT_SECRET` sees no change, and removing it later keeps the secret that was in use, so logins survive.

**The first-run setup generates the secret when nothing provides one** (CLI, environment, file or database) and writes it to the database, never to `config.toml`. It is not shown. Because the secret no longer needs the file, a system config that lacks only the secret doesn't make the setup write a config file. The wizard shows the secret as a step to fill only until it exists.

**Startup order.** The database is connected and migrated first, then the config is loaded from CLI/environment, file and database (updating the database where needed), then the first-run setup runs if still needed, and the setup writes its results to the database, then the app runs as normal. Previously the settings were resolved before the database was opened.

**No minimum length is enforced** on a configured secret; an operator who sets a short one gets what they asked for. A generated secret is 32 random bytes (43 base64url characters).

**A database restore brings back the secret of that backup.** If it differs from the running one, logins signed by the old secret stop working. That is accepted. Restoring a backup is a deliberate act and the users log in again.

**SQLite only for now.** The Postgres and in-memory backends (#238) are not covered by this decision; they need their own way to hold these settings when they come, behind the Db trait of ADR 0025. The module that reads and writes the row is therefore small and used only at startup (and by the first-run setup), not by endpoints; it is not a pattern for per-table getters.

**Not decided here.** A first-run step that asks for the database path and writes it to the local `.env` when none is configured is a separate change; until then a server without a configured database uses the built-in default `./db.sqlite`.
