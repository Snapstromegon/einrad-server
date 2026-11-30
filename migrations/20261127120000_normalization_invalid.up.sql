-- A song that ffmpeg can't read at all (empty, corrupt, no mp3) is 'invalid':
-- it won't play, the club has to upload another file. 'failed' stays for a
-- song whose loudness couldn't be matched but that may play fine (the players
-- use the original). See src/normalize.rs.
--
-- Until now every failure was 'failed', which showed up green. Those rows go
-- back to 'pending': `normalize::resume` runs them again at the next start
-- and sorts them into 'failed' or 'invalid'.
--
-- SQLite can't change a CHECK, and rebuilding `acts` would mean stashing its
-- children, so the column is replaced instead: dropping a column together
-- with its own CHECK is allowed.
ALTER TABLE "acts" ADD COLUMN "normalization_status_new" TEXT
  CHECK ("normalization_status_new" IN ('pending', 'done', 'failed', 'invalid'));
UPDATE "acts" SET "normalization_status_new" =
  CASE WHEN "normalization_status" = 'failed' THEN 'pending' ELSE "normalization_status" END;
ALTER TABLE "acts" DROP COLUMN "normalization_status";
ALTER TABLE "acts" RENAME COLUMN "normalization_status_new" TO "normalization_status";
