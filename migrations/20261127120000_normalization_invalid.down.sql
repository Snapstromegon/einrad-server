ALTER TABLE "acts" ADD COLUMN "normalization_status_old" TEXT
  CHECK ("normalization_status_old" IN ('pending', 'done', 'failed'));
UPDATE "acts" SET "normalization_status_old" =
  CASE WHEN "normalization_status" = 'invalid' THEN 'failed' ELSE "normalization_status" END;
ALTER TABLE "acts" DROP COLUMN "normalization_status";
ALTER TABLE "acts" RENAME COLUMN "normalization_status_old" TO "normalization_status";
