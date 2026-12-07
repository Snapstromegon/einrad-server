-- The award ceremony queue survives a restart (#515). One position per entry;
-- an entry goes with its act.
CREATE TABLE "award_queue_entries" (
  "id" BLOB PRIMARY KEY,
  "act_id" BLOB NOT NULL,
  "position" INTEGER NOT NULL UNIQUE,
  "original" BOOLEAN NOT NULL CHECK ("original" IN (0, 1)),
  "label" TEXT NOT NULL,
  "state" TEXT NOT NULL DEFAULT 'queued' CHECK ("state" IN ('queued', 'playing', 'paused', 'played')),
  FOREIGN KEY ("act_id") REFERENCES "acts" ("id") ON DELETE CASCADE
);

-- At most one entry plays or is paused.
CREATE UNIQUE INDEX "award_queue_one_active" ON "award_queue_entries" ((1)) WHERE "state" IN ('playing', 'paused');
