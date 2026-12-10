ALTER TABLE "users" ADD COLUMN "email_verified" BOOLEAN NOT NULL DEFAULT false;
UPDATE "users" SET "email_verified" = true WHERE "email_verification" = 'verified';
ALTER TABLE "users" DROP COLUMN "email_verification";
