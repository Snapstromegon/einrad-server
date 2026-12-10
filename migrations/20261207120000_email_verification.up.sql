-- Email verification as a status (#474): `skipped` is a user who registered
-- while no SMTP was set, so no mail could be sent. The default only serves
-- the column being added; every insert names the status.
ALTER TABLE "users" ADD COLUMN "email_verification" TEXT NOT NULL DEFAULT 'pending'
  CHECK ("email_verification" IN ('pending', 'verified', 'skipped'));
UPDATE "users" SET "email_verification" = 'verified' WHERE "email_verified";
ALTER TABLE "users" DROP COLUMN "email_verified";
