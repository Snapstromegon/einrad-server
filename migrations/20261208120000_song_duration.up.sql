-- The length of the original song in milliseconds, measured by ffmpeg (see
-- src/normalize.rs). NULL without a song, while it is measured, and for an
-- invalid file.
ALTER TABLE "acts" ADD COLUMN "song_duration_ms" INTEGER CHECK ("song_duration_ms" > 0);
