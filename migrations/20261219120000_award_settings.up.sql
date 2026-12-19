-- Which places of a final, and of a group category, get a trophy: only the
-- winner (1) or the podium (3); and whether trophy winners also get a
-- medal. Groups always get a trophy per start plus a medal per rider.
ALTER TABLE "competition" ADD COLUMN "trophy_places" INTEGER NOT NULL DEFAULT 3 CHECK ("trophy_places" IN (1, 3));
ALTER TABLE "competition" ADD COLUMN "trophy_winners_get_medal" BOOLEAN NOT NULL DEFAULT FALSE CHECK ("trophy_winners_get_medal" IN (0, 1));
