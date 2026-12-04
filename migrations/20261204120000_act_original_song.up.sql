-- The original upload plays instead of the normalized copy (#516). FALSE
-- plays the normalized copy.
ALTER TABLE "acts" ADD COLUMN "use_original_song" BOOLEAN NOT NULL DEFAULT FALSE CHECK ("use_original_song" IN (0, 1));
