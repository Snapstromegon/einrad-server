-- Before, only a final's own block held its starts, and nothing else but
-- breaks. Places that don't fit that go; their starts return to their home
-- blocks.
DELETE FROM "timeplan_slots"
WHERE "act_id" IS NOT NULL
  AND "in_final" != ("timeplan_id" IN (SELECT "id" FROM "timeplan" WHERE "final_id" IS NOT NULL));
DELETE FROM "timeplan_slots"
WHERE "heat_id" IS NOT NULL
  AND "timeplan_id" NOT IN (SELECT "id" FROM "timeplan" WHERE "final_id" IS NOT NULL);

ALTER TABLE "timeplan_slots" DROP COLUMN "in_final";
