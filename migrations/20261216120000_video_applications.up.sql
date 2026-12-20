-- Video qualification applications (#416): one per act, with the history of
-- submissions and decisions. The share password is stored in clear text for
-- now (encryption at rest is deferred, ADR 0030) and is write-only in the API.
CREATE TABLE "video_applications" (
  "id" BLOB PRIMARY KEY,
  "act_id" BLOB NOT NULL UNIQUE REFERENCES "acts" ("id") ON DELETE CASCADE,
  "video_url" TEXT NOT NULL CHECK ("video_url" <> ''),
  -- Only for an unmatched Nextcloud public share, supplied by the club.
  "share_password" TEXT CHECK ("share_password" IS NULL OR "share_password" <> ''),
  "status" TEXT NOT NULL DEFAULT 'pending' CHECK ("status" IN ('pending', 'confirmed', 'denied')),
  "public_note" TEXT NOT NULL DEFAULT '',
  -- Bare file name `<uuid>.pdf` in the data folder `video_applications` (ADR 0026).
  "pdf_file" TEXT,
  "submitted_by" BLOB REFERENCES "users" ("id") ON DELETE SET NULL,
  -- UTC timestamp of the first submission, never overwritten.
  "submitted_at" TEXT NOT NULL,
  "updated_at" TEXT NOT NULL
) STRICT;

CREATE TABLE "video_application_history" (
  "id" BLOB PRIMARY KEY,
  "application_id" BLOB NOT NULL REFERENCES "video_applications" ("id") ON DELETE CASCADE,
  -- UTC timestamp.
  "at" TEXT NOT NULL,
  "kind" TEXT NOT NULL CHECK ("kind" IN ('submitted', 'resubmitted', 'password_updated', 'url_corrected', 'decided')),
  -- The status after the entry.
  "status" TEXT NOT NULL CHECK ("status" IN ('pending', 'confirmed', 'denied')),
  "public_note" TEXT NOT NULL DEFAULT '',
  "video_url" TEXT NOT NULL,
  "has_pdf" INTEGER NOT NULL CHECK ("has_pdf" IN (0, 1)),
  "user_id" BLOB REFERENCES "users" ("id") ON DELETE SET NULL
) STRICT;

CREATE INDEX "video_application_history_application" ON "video_application_history" ("application_id", "at");
