-- A rerun puts a start back to planned (Wiederholung, ADR 0037). The times of
-- the interrupted run are kept here, also to take the rerun back.
CREATE TABLE "act_reruns" (
  "id" BLOB PRIMARY KEY NOT NULL,
  -- The start: an act, or a final's slot.
  "act_id" BLOB REFERENCES "acts" ("id") ON DELETE CASCADE,
  "final_slot_id" BLOB REFERENCES "final_slots" ("id") ON DELETE CASCADE,
  -- The interrupted run.
  "started_at" DATETIME NOT NULL,
  "ended_at" DATETIME,
  "music_started_at" DATETIME,
  -- The start block it ran in, and that block's end if the rerun reopened it.
  "from_timeplan_id" INTEGER REFERENCES "timeplan" ("id") ON DELETE SET NULL,
  "from_block_ended_at" DATETIME,
  "requested_at" DATETIME NOT NULL,
  "requested_by" BLOB REFERENCES "users" ("id") ON DELETE SET NULL,
  CHECK (("act_id" IS NULL) <> ("final_slot_id" IS NULL)),
  -- julianday(): the stored times may be written in different formats.
  CHECK ("ended_at" IS NULL OR julianday("ended_at") >= julianday("started_at")),
  UNIQUE ("act_id", "started_at"),
  UNIQUE ("final_slot_id", "started_at")
);
