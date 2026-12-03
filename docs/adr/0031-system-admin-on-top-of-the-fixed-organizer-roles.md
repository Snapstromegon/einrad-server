# System admin on top of the fixed organizer roles

This amends ADR 0003. The role Admin is split in two: **Organizer** (Veranstalter, the host club's team) and **SystemAdmin** (Systemadmin, whoever operates the server). The Systemadmin has every permission. The Organizer has every permission except the system-only set, `ManageSystem` and `ManageBackups`. Support and the other roles are unchanged.

**System-only** are: creating or importing a competition when none exists yet (a replace of an existing one stays with the Organizer); backups, restore and reload of the database (the operator's `reload_db_token` path is unchanged: it still lets a logged-in non-Systemadmin reload); and the system view, a read-only look at `system_settings` (ADR 0028) with the secrets masked and no editors yet.

**Only a Systemadmin grants or takes `system_admin`**, and the Organizer, who may grant every other role, cannot touch a Systemadmin's roles at all. The last Systemadmin can't lose the role. This is an application check in `set_user_roles`, deliberately not a database trigger: the restore, the seed and the setup need to write `user_roles` freely, and a trigger would only duplicate the one place that changes roles at runtime.

**Every existing `admin` became `system_admin` in the migration**; nobody became an Organizer, because the migration can't know who belongs to the host club, and the operator grants it. The `[admin]`/`ADMIN` seed, the first-run setup and the database restore create a `system_admin`. Competition files can't create users at all. Demo data may name `system_admin` or `organizer`; `roles = ["admin"]` is rejected with a message, and there is no alias, so a stale file fails loudly instead of silently granting the wrong role.

**ADR 0001 holds for now**: one competition per database. Two things that look like system-level work are not built and must revisit it when they come: creating new official events, and the video qualification form URL. Both belong to the system rather than to one competition.
