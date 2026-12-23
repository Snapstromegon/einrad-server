-- What the server works on in the background, for list_work_queues.

-- When the song was queued for normalizing: a new upload ('pending') or a
-- replacement for a copy that stays in use ('done'). NULL without open work.
ALTER TABLE "acts" ADD COLUMN "normalization_queued_at" DATETIME
  CHECK ("normalization_queued_at" IS NULL OR "song_file" IS NOT NULL);
-- When the work on it began; NULL while it waits.
ALTER TABLE "acts" ADD COLUMN "normalization_started_at" DATETIME
  CHECK ("normalization_started_at" IS NULL OR "normalization_queued_at" IS NOT NULL);
-- When the server began to send the mail; NULL while it waits.
ALTER TABLE "club_mail_messages" ADD COLUMN "sending_started_at" DATETIME
  CHECK ("sending_started_at" IS NULL OR "status" = 'pending');
