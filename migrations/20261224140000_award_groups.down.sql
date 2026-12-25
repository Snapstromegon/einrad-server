ALTER TABLE "competition" DROP COLUMN "award_show_details";
ALTER TABLE "competition" DROP COLUMN "award_show_photos";
DROP TABLE "award_display";

-- Rebuilt: SQLite drops no column with a foreign key. Every entry stays.
CREATE TABLE "award_queue_entries_old" (
  "id" BLOB PRIMARY KEY,
  "act_id" BLOB NOT NULL,
  "position" INTEGER NOT NULL UNIQUE,
  "original" BOOLEAN NOT NULL CHECK ("original" IN (0, 1)),
  "label" TEXT NOT NULL,
  "state" TEXT NOT NULL DEFAULT 'queued' CHECK ("state" IN ('queued', 'playing', 'paused', 'played')),
  FOREIGN KEY ("act_id") REFERENCES "acts" ("id") ON DELETE CASCADE
);
INSERT INTO "award_queue_entries_old"
SELECT "id", "act_id", "position", "original", "label", "state" FROM "award_queue_entries";
DROP TABLE "award_queue_entries";
ALTER TABLE "award_queue_entries_old" RENAME TO "award_queue_entries";
CREATE UNIQUE INDEX "award_queue_one_active" ON "award_queue_entries" ((1)) WHERE "state" IN ('playing', 'paused');

DROP TABLE "award_groups";
