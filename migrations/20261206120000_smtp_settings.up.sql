-- SMTP settings in the system settings (ADR 0028, amended by #472). NULL
-- means not set; the three are set together or not at all. A server, user
-- and password from the CLI, the environment or the config file win over
-- these at read time.
ALTER TABLE "system_settings" ADD COLUMN "smtp_server" TEXT;
ALTER TABLE "system_settings" ADD COLUMN "smtp_user" TEXT;
-- Write-only: no response ever carries it.
ALTER TABLE "system_settings" ADD COLUMN "smtp_password" TEXT
  CHECK (("smtp_server" IS NULL) = ("smtp_user" IS NULL)
    AND ("smtp_user" IS NULL) = ("smtp_password" IS NULL));
