-- The federation's official video qualification form URL (#415), a system
-- setting (ADR 0028). NULL means the server's built-in default.
ALTER TABLE "system_settings" ADD COLUMN "official_video_form_url" TEXT;
