-- Info board states (ADR 0041): what the board shows during a custom entry
-- or a break, chosen per entry and break.
CREATE TABLE "info_board_states" (
  "id" BLOB PRIMARY KEY NOT NULL,
  "name" TEXT NOT NULL UNIQUE,
  "mode" TEXT NOT NULL CHECK ("mode" IN ('together', 'rotation')),
  "rotation_seconds" INTEGER,
  CHECK (("mode" = 'rotation') = ("rotation_seconds" IS NOT NULL)),
  CHECK ("rotation_seconds" IS NULL OR "rotation_seconds" > 0)
);

CREATE TABLE "info_board_state_blocks" (
  "state_id" BLOB NOT NULL REFERENCES "info_board_states" ("id") ON DELETE CASCADE,
  "position" INTEGER NOT NULL,
  "block" TEXT NOT NULL CHECK ("block" IN (
    'clock', 'countdown', 'next_item', 'random_photos', 'award', 'break_image'
  )),
  PRIMARY KEY ("state_id", "position"),
  UNIQUE ("state_id", "block")
);

-- The built-in states, with fixed ids.
INSERT INTO "info_board_states" ("id", "name", "mode") VALUES
  (x'019a0000000070008000000000000001', 'Bild + Uhr', 'together'),
  (x'019a0000000070008000000000000002', 'Nur Uhr', 'together'),
  (x'019a0000000070008000000000000003', 'Siegerehrung', 'together'),
  (x'019a0000000070008000000000000004', 'Countdown', 'together');
INSERT INTO "info_board_state_blocks" ("state_id", "position", "block") VALUES
  (x'019a0000000070008000000000000001', 0, 'break_image'),
  (x'019a0000000070008000000000000001', 1, 'clock'),
  (x'019a0000000070008000000000000002', 0, 'clock'),
  (x'019a0000000070008000000000000003', 0, 'award'),
  (x'019a0000000070008000000000000003', 1, 'break_image'),
  (x'019a0000000070008000000000000003', 2, 'clock'),
  (x'019a0000000070008000000000000004', 0, 'countdown');

-- SQLite can't add a column with a CHECK to filled tables, so both are
-- rebuilt. Dropping "timeplan" would cascade into the slots, so both are
-- stashed; the AUTOINCREMENT counters are kept, so no id is used again.
CREATE TEMP TABLE "stash_timeplan" AS SELECT * FROM "timeplan";
CREATE TEMP TABLE "stash_timeplan_slots" AS SELECT * FROM "timeplan_slots";
CREATE TEMP TABLE "stash_sequence" AS
SELECT "name", "seq" FROM "sqlite_sequence" WHERE "name" IN ('timeplan', 'timeplan_slots');
-- The view reads the slots; it is dropped while they are gone.
DROP VIEW "view_video_playback";
DROP TABLE "timeplan_slots";
DROP TABLE "timeplan";

CREATE TABLE "timeplan" (
  "id" INTEGER PRIMARY KEY AUTOINCREMENT,
  "earliest_start_time" DATETIME,
  "duration_seconds" INTEGER,
  "label" TEXT,
  "category_id" BLOB,
  "started_at" DATETIME,
  "ended_at" DATETIME,
  "position" INTEGER NOT NULL DEFAULT 0,
  "kind" TEXT NOT NULL DEFAULT 'custom' CHECK ("kind" IN ('acts', 'custom')),
  "einfahrzeit_seconds" INTEGER,
  -- Custom entries only, and always: what the info board shows.
  "info_board_state_id" BLOB REFERENCES "info_board_states" ("id"),
  "internal" BOOLEAN NOT NULL DEFAULT false,
  "final_id" BLOB REFERENCES "finals" ("id") ON DELETE CASCADE,
  CHECK (("kind" = 'custom') = ("info_board_state_id" IS NOT NULL)),
  FOREIGN KEY ("category_id") REFERENCES "categories" ("id")
);
CREATE UNIQUE INDEX "timeplan_final" ON "timeplan" ("final_id")
WHERE
  "final_id" IS NOT NULL;

CREATE TABLE "timeplan_slots" (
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
  -- Break slots only, and always: what the info board shows.
  "info_board_state_id" BLOB,
  FOREIGN KEY ("info_board_state_id") REFERENCES "info_board_states" ("id"),
  FOREIGN KEY ("timeplan_id") REFERENCES "timeplan" ("id") ON DELETE CASCADE,
  FOREIGN KEY ("act_id") REFERENCES "acts" ("id") ON DELETE CASCADE,
  FOREIGN KEY ("heat_id") REFERENCES "heats" ("id") ON DELETE CASCADE,
  CONSTRAINT "break_has_info_board_state" CHECK (
    ("label" IS NOT NULL) = ("info_board_state_id" IS NOT NULL)
  ),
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

INSERT INTO "timeplan" (
  "id", "earliest_start_time", "duration_seconds", "label", "category_id", "started_at", "ended_at",
  "position", "kind", "einfahrzeit_seconds", "internal", "final_id", "info_board_state_id"
)
SELECT
  "id", "earliest_start_time", "duration_seconds", "label", "category_id", "started_at", "ended_at",
  "position", "kind", "einfahrzeit_seconds", "internal", "final_id",
  CASE
    WHEN "kind" <> 'custom' THEN NULL
    WHEN "show_photos" THEN x'019a0000000070008000000000000003'
    ELSE x'019a0000000070008000000000000002'
  END
FROM "stash_timeplan";

INSERT INTO "timeplan_slots" (
  "id", "timeplan_id", "position", "act_id", "label", "duration_seconds", "started_at", "ended_at",
  "heat_id", "number", "in_final", "rerun", "music_started_at", "info_board_state_id"
)
SELECT
  "id", "timeplan_id", "position", "act_id", "label", "duration_seconds", "started_at", "ended_at",
  "heat_id", "number", "in_final", "rerun", "music_started_at",
  CASE WHEN "label" IS NOT NULL THEN x'019a0000000070008000000000000004' END
FROM "stash_timeplan_slots";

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

DELETE FROM "sqlite_sequence" WHERE "name" IN ('timeplan', 'timeplan_slots');
INSERT INTO "sqlite_sequence" ("name", "seq") SELECT "name", "seq" FROM "stash_sequence";

CREATE VIEW "view_video_playback" AS
SELECT
  p.act_id,
  p.started_at IS NOT NULL AS playing,
  COALESCE(p.paused_position, MAX(0.0, (julianday('now') - julianday(p.started_at)) * 86400.0)) AS position
FROM video_playback p
JOIN acts a ON a.id = p.act_id AND a.act_format = 'video'
JOIN video_applications v ON v.act_id = a.id AND v.download_state = 'ready'
WHERE (a.started_at IS NOT NULL AND a.ended_at IS NULL)
  OR EXISTS (
    SELECT 1 FROM final_slots s JOIN finals f ON f.id = s.final_id
    WHERE s.act_id = a.id AND s.started_at IS NOT NULL AND s.ended_at IS NULL
      AND f.placement_published
  )
  OR EXISTS (
    SELECT 1 FROM timeplan_slots t
    WHERE t.rerun AND t.started_at IS NOT NULL AND t.ended_at IS NULL
      AND (t.act_id = a.id OR EXISTS (
        SELECT 1 FROM final_slots s JOIN finals f ON f.id = s.final_id
        WHERE s.heat_id = t.heat_id AND s.number = t.number AND s.act_id = a.id
          AND f.placement_published
      ))
  );

DROP TABLE "stash_timeplan";
DROP TABLE "stash_timeplan_slots";
DROP TABLE "stash_sequence";
