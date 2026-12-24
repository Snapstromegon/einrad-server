ALTER TABLE "system_settings" ADD COLUMN "ffmpeg_max_jobs" INTEGER
  CHECK ("ffmpeg_max_jobs" IS NULL OR "ffmpeg_max_jobs" > 0);
