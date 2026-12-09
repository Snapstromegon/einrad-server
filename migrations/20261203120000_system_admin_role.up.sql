-- Splits the Admin role: existing admins become system admins (they keep full
-- access), the new Organizer (Veranstalter) is granted by hand. SQLite can't
-- change a CHECK, so the table is rebuilt.
CREATE TABLE "user_roles_new" (
  "user_id" BLOB NOT NULL,
  "role" TEXT NOT NULL CHECK ("role" IN (
    'organizer', 'system_admin', 'jury_lead', 'treasurer', 'check_in', 'music_control',
    'moderation', 'music_check', 'support', 'photographer'
  )),
  PRIMARY KEY ("user_id", "role"),
  FOREIGN KEY ("user_id") REFERENCES "users" ("id") ON DELETE CASCADE
);

INSERT INTO "user_roles_new" ("user_id", "role")
SELECT "user_id", CASE "role" WHEN 'admin' THEN 'system_admin' ELSE "role" END FROM "user_roles";

DROP TABLE "user_roles";
ALTER TABLE "user_roles_new" RENAME TO "user_roles";

-- The booking log keeps the roles of the actor as JSON.
UPDATE "booking_log" SET "roles" = REPLACE("roles", '"admin"', '"system_admin"');
