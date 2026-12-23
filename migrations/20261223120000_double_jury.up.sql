-- Double jury (Doppeljury, ADR 0027): Jury sessions that share one table and
-- one set of seat numbers. A link is the rows with the same `double_jury_id`;
-- its offsets are added to the stored (local) seat numbers for display.
CREATE TABLE "double_jury_sessions" (
  -- The primary key: a session is in at most one link.
  "session_id" BLOB PRIMARY KEY NOT NULL REFERENCES "jury_sessions" ("id") ON DELETE CASCADE,
  "double_jury_id" BLOB NOT NULL,
  "position" INTEGER NOT NULL CHECK ("position" >= 1),
  "offset_technical" INTEGER NOT NULL CHECK ("offset_technical" >= 0),
  "offset_performance" INTEGER NOT NULL CHECK ("offset_performance" >= 0),
  "offset_dismounts" INTEGER NOT NULL CHECK ("offset_dismounts" >= 0),
  UNIQUE ("double_jury_id", "position")
);

-- A link left with one session is dissolved, however the other one left
-- (dissolve, merge, deleted unit).
CREATE TRIGGER "double_jury_needs_two" AFTER DELETE ON "double_jury_sessions"
WHEN (SELECT COUNT(*) FROM "double_jury_sessions" WHERE "double_jury_id" = OLD."double_jury_id") = 1
BEGIN
  DELETE FROM "double_jury_sessions" WHERE "double_jury_id" = OLD."double_jury_id";
END;

-- A judge sits in one session of a link; absent rows don't count (ADR 0029).
CREATE TRIGGER "double_jury_judge_on_insert" BEFORE INSERT ON "jury_assignments"
WHEN NOT NEW."absent" AND EXISTS (
  SELECT 1 FROM "double_jury_sessions" own
  JOIN "double_jury_sessions" other
    ON other."double_jury_id" = own."double_jury_id" AND other."session_id" != own."session_id"
  JOIN "jury_assignments" a ON a."session_id" = other."session_id"
  WHERE own."session_id" = NEW."session_id" AND a."judge_id" = NEW."judge_id"
    AND NOT a."absent" AND a."id" IS NOT NEW."id"
)
BEGIN
  SELECT RAISE(ABORT, 'double_jury_judge');
END;

CREATE TRIGGER "double_jury_judge_on_update" BEFORE UPDATE OF "session_id", "judge_id", "absent" ON "jury_assignments"
WHEN NOT NEW."absent" AND EXISTS (
  SELECT 1 FROM "double_jury_sessions" own
  JOIN "double_jury_sessions" other
    ON other."double_jury_id" = own."double_jury_id" AND other."session_id" != own."session_id"
  JOIN "jury_assignments" a ON a."session_id" = other."session_id"
  WHERE own."session_id" = NEW."session_id" AND a."judge_id" = NEW."judge_id"
    AND NOT a."absent" AND a."id" != NEW."id"
)
BEGIN
  SELECT RAISE(ABORT, 'double_jury_judge');
END;

CREATE TRIGGER "double_jury_judge_on_link" BEFORE INSERT ON "double_jury_sessions"
WHEN EXISTS (
  SELECT 1 FROM "jury_assignments" a
  JOIN "jury_assignments" b ON b."judge_id" = a."judge_id"
  JOIN "double_jury_sessions" other ON other."session_id" = b."session_id"
  WHERE a."session_id" = NEW."session_id" AND b."session_id" != NEW."session_id"
    AND other."double_jury_id" = NEW."double_jury_id" AND NOT a."absent" AND NOT b."absent"
)
BEGIN
  SELECT RAISE(ABORT, 'double_jury_judge');
END;

-- Pairs of linked sessions whose regular seats of a task share a displayed
-- number. Counts are inherited and editable, so no constraint can hold this:
-- every command that changes a count or an offset refuses when a row shows up.
-- Reserve seats are not part of it.
CREATE VIEW "view_double_jury_overlap" AS
WITH "ranges" AS (
  SELECT d."double_jury_id", d."session_id", 'technical' AS "task", d."offset_technical" AS "from",
    COALESCE(s."needed_technical", u."needed_technical") AS "count"
  FROM "double_jury_sessions" d
  JOIN "jury_sessions" s ON s."id" = d."session_id"
  JOIN "view_jury_unit" u ON u."id" = s."unit_id"
  UNION ALL
  SELECT d."double_jury_id", d."session_id", 'performance', d."offset_performance",
    COALESCE(s."needed_performance", u."needed_performance")
  FROM "double_jury_sessions" d
  JOIN "jury_sessions" s ON s."id" = d."session_id"
  JOIN "view_jury_unit" u ON u."id" = s."unit_id"
  UNION ALL
  SELECT d."double_jury_id", d."session_id", 'dismounts', d."offset_dismounts",
    COALESCE(s."needed_dismounts", u."needed_dismounts")
  FROM "double_jury_sessions" d
  JOIN "jury_sessions" s ON s."id" = d."session_id"
  JOIN "view_jury_unit" u ON u."id" = s."unit_id"
)
SELECT a."double_jury_id", a."task"
FROM "ranges" a
JOIN "ranges" b
  ON b."double_jury_id" = a."double_jury_id" AND b."task" = a."task" AND b."session_id" > a."session_id"
WHERE a."count" > 0 AND b."count" > 0
  AND a."from" < b."from" + b."count" AND b."from" < a."from" + a."count";
