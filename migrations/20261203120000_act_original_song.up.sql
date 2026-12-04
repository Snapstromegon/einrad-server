-- Acts whose original upload plays instead of the normalized copy (#516). A
-- row is the choice; no row means the normalized copy. It goes with its act.
CREATE TABLE "act_original_song" (
  "act_id" BLOB NOT NULL PRIMARY KEY REFERENCES "acts" ("id") ON DELETE CASCADE
) STRICT;
