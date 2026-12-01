-- Reserve and absent rows are deleted; the regular assignments stay.
DELETE FROM "jury_assignments" WHERE "reserve" OR "absent";
DROP INDEX "jury_assignments_unique";
DROP INDEX "jury_assignments_seat";
ALTER TABLE "jury_assignments" DROP COLUMN "reserve";
ALTER TABLE "jury_assignments" DROP COLUMN "absent";
CREATE UNIQUE INDEX "jury_assignments_unique" ON "jury_assignments" ("judge_id", "session_id");
CREATE UNIQUE INDEX "jury_assignments_seat" ON "jury_assignments" ("session_id", "task", "seat");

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
  "jury_needed_dismounts" AS "needed_dismounts"
FROM "heats"
UNION ALL
SELECT
  "id", 'final', "name", "code", "description", "jury_registrable", "jury_registrable", FALSE,
  "jury_deployments", "jury_needed_technical", "jury_needed_performance", "jury_needed_dismounts"
FROM "finals";

ALTER TABLE "jury_sessions" DROP COLUMN "reserve_technical";
ALTER TABLE "jury_sessions" DROP COLUMN "reserve_performance";
ALTER TABLE "jury_sessions" DROP COLUMN "reserve_dismounts";
ALTER TABLE "finals" DROP COLUMN "jury_reserve_technical";
ALTER TABLE "finals" DROP COLUMN "jury_reserve_performance";
ALTER TABLE "finals" DROP COLUMN "jury_reserve_dismounts";
ALTER TABLE "heats" DROP COLUMN "jury_reserve_technical";
ALTER TABLE "heats" DROP COLUMN "jury_reserve_performance";
ALTER TABLE "heats" DROP COLUMN "jury_reserve_dismounts";
