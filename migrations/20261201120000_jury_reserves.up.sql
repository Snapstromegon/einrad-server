-- Reserve judges and absences (#497, ADR 0029). A jury unit plans reserve
-- judges per task (default 1 each), a Durchgang may override the count, like
-- the needed counts. Reserves sit on reserve seats, numbered apart from the
-- regular ones; an assignment can be marked absent, which frees its seat and
-- its judge but stays as history.
ALTER TABLE "heats" ADD COLUMN "jury_reserve_technical" INTEGER NOT NULL DEFAULT 1 CHECK ("jury_reserve_technical" >= 0);
ALTER TABLE "heats" ADD COLUMN "jury_reserve_performance" INTEGER NOT NULL DEFAULT 1 CHECK ("jury_reserve_performance" >= 0);
ALTER TABLE "heats" ADD COLUMN "jury_reserve_dismounts" INTEGER NOT NULL DEFAULT 1 CHECK ("jury_reserve_dismounts" >= 0);
ALTER TABLE "finals" ADD COLUMN "jury_reserve_technical" INTEGER NOT NULL DEFAULT 1 CHECK ("jury_reserve_technical" >= 0);
ALTER TABLE "finals" ADD COLUMN "jury_reserve_performance" INTEGER NOT NULL DEFAULT 1 CHECK ("jury_reserve_performance" >= 0);
ALTER TABLE "finals" ADD COLUMN "jury_reserve_dismounts" INTEGER NOT NULL DEFAULT 1 CHECK ("jury_reserve_dismounts" >= 0);

-- NULL inherits the unit's count.
ALTER TABLE "jury_sessions" ADD COLUMN "reserve_technical" INTEGER CHECK ("reserve_technical" IS NULL OR "reserve_technical" >= 0);
ALTER TABLE "jury_sessions" ADD COLUMN "reserve_performance" INTEGER CHECK ("reserve_performance" IS NULL OR "reserve_performance" >= 0);
ALTER TABLE "jury_sessions" ADD COLUMN "reserve_dismounts" INTEGER CHECK ("reserve_dismounts" IS NULL OR "reserve_dismounts" >= 0);

DROP VIEW "view_jury_unit";
CREATE VIEW "view_jury_unit" AS
SELECT
  "id", 'heat' AS "kind", "name", "code", "description",
  ("jury_registrable" AND NOT "skip") AS "registrable",
  "jury_registrable" AS "registrable_setting",
  "skip" AS "skipped",
  "jury_deployments" AS "deployments",
  "jury_needed_technical" AS "needed_technical",
  "jury_needed_performance" AS "needed_performance",
  "jury_needed_dismounts" AS "needed_dismounts",
  "jury_reserve_technical" AS "reserve_technical",
  "jury_reserve_performance" AS "reserve_performance",
  "jury_reserve_dismounts" AS "reserve_dismounts"
FROM "heats"
UNION ALL
SELECT
  "id", 'final', "name", "code", "description", "jury_registrable", "jury_registrable", FALSE,
  "jury_deployments", "jury_needed_technical", "jury_needed_performance", "jury_needed_dismounts",
  "jury_reserve_technical", "jury_reserve_performance", "jury_reserve_dismounts"
FROM "finals";

-- A reserve seat is numbered apart from the regular seats of its task. An
-- absent row keeps its seat number but no longer occupies the seat or its
-- judge, so both uniqueness rules only cover rows that are not absent.
ALTER TABLE "jury_assignments" ADD COLUMN "reserve" BOOLEAN NOT NULL DEFAULT FALSE;
ALTER TABLE "jury_assignments" ADD COLUMN "absent" BOOLEAN NOT NULL DEFAULT FALSE;
DROP INDEX "jury_assignments_unique";
DROP INDEX "jury_assignments_seat";
CREATE UNIQUE INDEX "jury_assignments_unique" ON "jury_assignments" ("judge_id", "session_id") WHERE NOT "absent";
CREATE UNIQUE INDEX "jury_assignments_seat" ON "jury_assignments" ("session_id", "task", "reserve", "seat") WHERE NOT "absent";
