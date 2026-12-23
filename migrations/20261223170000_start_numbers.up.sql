-- Event-wide start numbers (#470, ADR 0040). A number belongs to a start: an
-- act in its own run, or a finalist slot by heat and number. Rows exist only
-- while the numbers are sealed and are never deleted on their own, so the next
-- number (highest plus one) is never a reused one.
ALTER TABLE "competition" ADD COLUMN "start_numbers_sealed_at" DATETIME;

-- A final must not reserve the same place of a heat twice, as the pair names
-- the start. Slots count per heat, also across a final's groups.
UPDATE "final_slots" SET "number" = (
  SELECT COUNT(*) FROM "final_slots" o
  WHERE o."heat_id" = "final_slots"."heat_id"
    AND (o."final_id", o."position") <= ("final_slots"."final_id", "final_slots"."position")
)
WHERE "heat_id" IS NOT NULL;
CREATE UNIQUE INDEX "final_slots_place" ON "final_slots" ("heat_id", "number");

CREATE TABLE "start_numbers" (
  "number" INTEGER PRIMARY KEY CHECK ("number" > 0),
  "act_id" BLOB UNIQUE REFERENCES "acts" ("id") ON DELETE SET NULL,
  "heat_id" BLOB REFERENCES "heats" ("id") ON DELETE SET NULL,
  "finalist_number" INTEGER,
  UNIQUE ("heat_id", "finalist_number"),
  -- A row of a deleted act or heat stays and keeps its number taken.
  CHECK ("act_id" IS NULL OR "finalist_number" IS NULL),
  CHECK ("heat_id" IS NULL OR "finalist_number" IS NOT NULL)
);

-- Sealing numbers every start there is; these cover each later one, however
-- it is created.
CREATE TRIGGER "acts_start_number" AFTER INSERT ON "acts"
WHEN EXISTS (SELECT 1 FROM "competition" WHERE "start_numbers_sealed_at" IS NOT NULL)
BEGIN
  INSERT INTO "start_numbers" ("act_id") VALUES (NEW."id");
END;

-- Editing a final deletes and reinserts its slots: a known place keeps its
-- number.
CREATE TRIGGER "final_slots_start_number" AFTER INSERT ON "final_slots"
WHEN NEW."heat_id" IS NOT NULL
  AND EXISTS (SELECT 1 FROM "competition" WHERE "start_numbers_sealed_at" IS NOT NULL)
  AND NOT EXISTS (
    SELECT 1 FROM "start_numbers"
    WHERE "heat_id" = NEW."heat_id" AND "finalist_number" = NEW."number"
  )
BEGIN
  INSERT INTO "start_numbers" ("heat_id", "finalist_number")
  VALUES (NEW."heat_id", NEW."number");
END;
