-- When the server began the work that is running now, for the list of
-- background tasks (list_work_queues). NULL while it waits; the CHECKs make
-- every result clear it.
ALTER TABLE "acts" ADD COLUMN "normalization_started_at" DATETIME
  CHECK ("normalization_started_at" IS NULL OR "normalization_status" IS 'pending');
ALTER TABLE "club_mail_messages" ADD COLUMN "sending_started_at" DATETIME
  CHECK ("sending_started_at" IS NULL OR "status" = 'pending');
