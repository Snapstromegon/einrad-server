-- Settings of the server itself that live in the database (ADR 0028), as
-- key/value pairs. The first key is the JWT secret.
CREATE TABLE "system_settings" (
  "key" TEXT NOT NULL PRIMARY KEY,
  "value" TEXT NOT NULL
) STRICT;
