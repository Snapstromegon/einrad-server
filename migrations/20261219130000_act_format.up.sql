-- The act format (#590): live on the floor, or a video played back. Not the
-- `act_type` (single, pair, group). `video` is set by a confirmed video
-- application (#412) or by an organizer; the name leaves room for more formats.
ALTER TABLE "acts" ADD COLUMN "act_format" TEXT NOT NULL DEFAULT 'live'
  CHECK ("act_format" IN ('live', 'video'));
