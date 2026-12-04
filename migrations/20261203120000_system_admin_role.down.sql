-- Back to one Admin role; organizers and system admins both become admins.
CREATE TABLE "user_roles_new" (
  "user_id" BLOB NOT NULL,
  "role" TEXT NOT NULL CHECK ("role" IN (
    'admin', 'jury_lead', 'treasurer', 'check_in', 'music_control', 'moderation', 'music_check',
    'support', 'photographer'
  )),
  PRIMARY KEY ("user_id", "role"),
  FOREIGN KEY ("user_id") REFERENCES "users" ("id") ON DELETE CASCADE
);

INSERT OR IGNORE INTO "user_roles_new" ("user_id", "role")
SELECT "user_id", CASE WHEN "role" IN ('organizer', 'system_admin') THEN 'admin' ELSE "role" END
FROM "user_roles";

DROP TABLE "user_roles";
ALTER TABLE "user_roles_new" RENAME TO "user_roles";

UPDATE "booking_log"
SET "roles" = REPLACE(REPLACE("roles", '"system_admin"', '"admin"'), '"organizer"', '"admin"');
