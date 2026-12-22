-- Every start block can hold a final's starts, so the block no longer tells
-- whether an act is placed there for its Vorlauf or, when that is skipped,
-- for its start in the final. A place counts only for the one it was made for.
ALTER TABLE "timeplan_slots" ADD COLUMN "in_final" BOOLEAN NOT NULL DEFAULT FALSE CHECK ("in_final" IN (0, 1) AND ("in_final" = 0 OR "act_id" IS NOT NULL));

UPDATE "timeplan_slots" SET "in_final" = TRUE
WHERE "act_id" IS NOT NULL
  AND "timeplan_id" IN (SELECT "id" FROM "timeplan" WHERE "final_id" IS NOT NULL);
