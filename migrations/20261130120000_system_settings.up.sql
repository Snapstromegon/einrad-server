-- Settings of the server itself that live in the database (ADR 0028): one
-- row, one typed column per setting. A new setting is a migration adding a
-- column plus a typed field in `system_settings.rs`.
CREATE TABLE "system_settings" (
  "id" INTEGER NOT NULL PRIMARY KEY CHECK ("id" = 1),
  -- Secret that signs the login cookies. NULL means not set yet.
  "jwt_secret" TEXT
) STRICT;

INSERT INTO "system_settings" ("id") VALUES (1);
