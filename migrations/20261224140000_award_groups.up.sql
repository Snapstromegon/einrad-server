-- Award groups (ADR 0043): the ceremony's groups, the places of their acts and
-- what the info board's ceremony screen shows.
CREATE TABLE "award_groups" (
  "id" BLOB PRIMARY KEY NOT NULL,
  "name" TEXT NOT NULL CHECK (trim("name") <> ''),
  "position" INTEGER NOT NULL UNIQUE,
  -- What a default group was taken from, so taking over again adds no copy.
  "category_id" BLOB UNIQUE REFERENCES "categories" ("id") ON DELETE SET NULL,
  "final_id" BLOB UNIQUE REFERENCES "finals" ("id") ON DELETE SET NULL,
  -- Its last place was shown: "Weiter" passes it.
  "done" BOOLEAN NOT NULL DEFAULT FALSE CHECK ("done" IN (0, 1)),
  CHECK ("category_id" IS NULL OR "final_id" IS NULL)
);

ALTER TABLE "award_queue_entries" ADD COLUMN "group_id" BLOB
  REFERENCES "award_groups" ("id") ON DELETE CASCADE;
ALTER TABLE "award_queue_entries" ADD COLUMN "place" INTEGER
  CHECK ("place" IS NULL OR ("place" > 0 AND "group_id" IS NOT NULL));
CREATE UNIQUE INDEX "award_queue_act_per_group" ON "award_queue_entries" ("group_id", "act_id");
-- For the foreign key of the screen: a shown entry belongs to the shown group.
CREATE UNIQUE INDEX "award_queue_entry_group" ON "award_queue_entries" ("id", "group_id");

-- What the ceremony screen shows, in the running custom entry or break it was
-- chosen in; no row is "Siegerehrung".
CREATE TABLE "award_display" (
  "timeplan_id" INTEGER NOT NULL REFERENCES "timeplan" ("id") ON DELETE CASCADE,
  "slot_id" INTEGER REFERENCES "timeplan_slots" ("id") ON DELETE CASCADE,
  "group_id" BLOB NOT NULL REFERENCES "award_groups" ("id") ON DELETE CASCADE,
  -- NULL: the group's title.
  "entry_id" BLOB,
  FOREIGN KEY ("entry_id", "group_id")
    REFERENCES "award_queue_entries" ("id", "group_id") ON DELETE CASCADE
);
-- At most one row.
CREATE UNIQUE INDEX "award_display_single" ON "award_display" ((1));

ALTER TABLE "competition" ADD COLUMN "award_show_photos" BOOLEAN NOT NULL DEFAULT TRUE
  CHECK ("award_show_photos" IN (0, 1));
ALTER TABLE "competition" ADD COLUMN "award_show_details" BOOLEAN NOT NULL DEFAULT TRUE
  CHECK ("award_show_details" IN (0, 1));
