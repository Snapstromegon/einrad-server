-- The last change of the timeplan, to take it back (ADR 0047): one row, with
-- the timeplan before and after it as JSON (see `timeplan::undo`).
CREATE TABLE "timeplan_undo" (
  "id" INTEGER PRIMARY KEY CHECK ("id" = 1),
  "user_id" BLOB NOT NULL REFERENCES "users" ("id") ON DELETE CASCADE,
  "before" TEXT NOT NULL CHECK (json_valid("before")),
  "after" TEXT NOT NULL CHECK (json_valid("after"))
);
