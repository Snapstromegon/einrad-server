-- Deleted applications have no URL; the old table needs one.
CREATE TEMP TABLE "stash_history" AS SELECT * FROM "video_application_history";
DELETE FROM "video_application_history";
CREATE TABLE "video_applications_old" (
  "id" BLOB PRIMARY KEY,
  "act_id" BLOB NOT NULL UNIQUE REFERENCES "acts" ("id") ON DELETE CASCADE,
  "video_url" TEXT NOT NULL CHECK ("video_url" <> ''),
  "share_password" TEXT CHECK ("share_password" IS NULL OR "share_password" <> ''),
  "status" TEXT NOT NULL DEFAULT 'pending' CHECK ("status" IN ('pending', 'confirmed', 'denied')),
  "public_note" TEXT NOT NULL DEFAULT '',
  "pdf_file" TEXT,
  "submitted_by" BLOB REFERENCES "users" ("id") ON DELETE SET NULL,
  "submitted_at" TEXT NOT NULL,
  "updated_at" TEXT NOT NULL
) STRICT;
INSERT INTO "video_applications_old"
SELECT "id", "act_id", COALESCE("video_url", 'about:deleted'), "share_password", "status",
  "public_note", "pdf_file", "submitted_by", "submitted_at", "updated_at"
FROM "video_applications";
DROP TABLE "video_applications";
ALTER TABLE "video_applications_old" RENAME TO "video_applications";
INSERT INTO "video_application_history" SELECT * FROM "stash_history";
DROP TABLE "stash_history";
