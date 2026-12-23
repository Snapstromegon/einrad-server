-- Reruns as slots of their own (ADR 0037). SQLite can't change a CHECK or
-- drop a column's UNIQUE, so the table is rebuilt.
CREATE TABLE "timeplan_slots_new" (
  "id" INTEGER PRIMARY KEY AUTOINCREMENT,
  "timeplan_id" INTEGER NOT NULL,
  "position" INTEGER NOT NULL,
  -- Act slots: the act. Its progress is in acts.started_at / ended_at.
  "act_id" BLOB,
  -- Break slots: label, planned duration and progress. A break never ends by
  -- itself; "Weiter" ends it.
  "label" TEXT,
  "duration_seconds" INTEGER,
  "started_at" DATETIME,
  "ended_at" DATETIME,
  -- Finalist slots (in a final's block): the slot's heat and number. Its
  -- progress is in final_slots.
  "heat_id" BLOB,
  "number" INTEGER,
  "in_final" BOOLEAN NOT NULL DEFAULT FALSE CHECK ("in_final" IN (0, 1) AND ("in_final" = 0 OR "act_id" IS NOT NULL)),
  -- A rerun (ADR 0037): a second run of a start, named like the start by
  -- act_id, or heat_id and number. Its progress is in this row.
  "rerun" BOOLEAN NOT NULL DEFAULT FALSE CHECK ("rerun" IN (0, 1)),
  "music_started_at" DATETIME,
  FOREIGN KEY ("timeplan_id") REFERENCES "timeplan" ("id") ON DELETE CASCADE,
  FOREIGN KEY ("act_id") REFERENCES "acts" ("id") ON DELETE CASCADE,
  FOREIGN KEY ("heat_id") REFERENCES "heats" ("id") ON DELETE CASCADE,
  CONSTRAINT "act_break_finalist_or_rerun" CHECK (
    (
      "act_id" IS NOT NULL
      AND "label" IS NULL
      AND "duration_seconds" IS NULL
      AND "started_at" IS NULL
      AND "ended_at" IS NULL
      AND "heat_id" IS NULL
      AND "number" IS NULL
      AND NOT "rerun"
      AND "music_started_at" IS NULL
    )
    OR (
      "act_id" IS NULL
      AND "label" IS NOT NULL
      -- Spelled out: a CHECK lets NULL pass, and NULL > 0 is NULL.
      AND "duration_seconds" IS NOT NULL
      AND "duration_seconds" > 0
      AND "heat_id" IS NULL
      AND "number" IS NULL
      AND NOT "rerun"
      AND "music_started_at" IS NULL
    )
    OR (
      "act_id" IS NULL
      AND "label" IS NULL
      AND "duration_seconds" IS NULL
      AND "started_at" IS NULL
      AND "ended_at" IS NULL
      AND "heat_id" IS NOT NULL
      AND "number" IS NOT NULL
      AND NOT "rerun"
      AND "music_started_at" IS NULL
    )
    OR (
      "rerun"
      AND "label" IS NULL
      AND "duration_seconds" IS NULL
      AND NOT "in_final"
      AND ("ended_at" IS NULL OR "started_at" IS NOT NULL)
      AND ("music_started_at" IS NULL OR "started_at" IS NOT NULL)
      AND (
        ("act_id" IS NOT NULL AND "heat_id" IS NULL AND "number" IS NULL)
        OR ("act_id" IS NULL AND "heat_id" IS NOT NULL AND "number" IS NOT NULL)
      )
    )
  )
);

INSERT INTO "timeplan_slots_new" (
  "id", "timeplan_id", "position", "act_id", "label", "duration_seconds", "started_at", "ended_at", "heat_id", "number", "in_final"
)
SELECT
  "id", "timeplan_id", "position", "act_id", "label", "duration_seconds", "started_at", "ended_at", "heat_id", "number", "in_final"
FROM "timeplan_slots";

DROP TABLE "timeplan_slots";
ALTER TABLE "timeplan_slots_new" RENAME TO "timeplan_slots";
CREATE INDEX "timeplan_slots_block" ON "timeplan_slots" ("timeplan_id", "position");
-- An act sits in at most one block, besides its reruns.
CREATE UNIQUE INDEX "timeplan_slots_act" ON "timeplan_slots" ("act_id")
WHERE
  NOT "rerun";
-- A start waits for at most one rerun.
CREATE UNIQUE INDEX "timeplan_slots_pending_act_rerun" ON "timeplan_slots" ("act_id")
WHERE
  "rerun" AND "started_at" IS NULL;
CREATE UNIQUE INDEX "timeplan_slots_pending_finalist_rerun" ON "timeplan_slots" ("heat_id", "number")
WHERE
  "rerun" AND "started_at" IS NULL;
