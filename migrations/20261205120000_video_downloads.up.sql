-- Video downloads and media deletion (#414, ADR 0032).
--
-- The download state of an application, the downloaded copy, and room for a
-- deleted application: `video_url` may now be NULL (the admin deleted the
-- media and its source URL). That needs a rebuilt table, because a CHECK
-- can't be dropped. Runs in sqlx's migration transaction, which can't switch
-- foreign keys off, so dropping `video_applications` would cascade into the
-- history (see 20261119120000_uuid_primary_keys): the history is stashed and
-- restored around the rebuild.
CREATE TEMP TABLE "stash_history" AS SELECT * FROM "video_application_history";
DELETE FROM "video_application_history";

CREATE TABLE "video_applications_new" (
  "id" BLOB PRIMARY KEY,
  "act_id" BLOB NOT NULL UNIQUE REFERENCES "acts" ("id") ON DELETE CASCADE,
  -- NULL after an admin deleted the media.
  "video_url" TEXT CHECK ("video_url" IS NULL OR "video_url" <> ''),
  "share_password" TEXT CHECK ("share_password" IS NULL OR "share_password" <> ''),
  "status" TEXT NOT NULL DEFAULT 'pending' CHECK ("status" IN ('pending', 'confirmed', 'denied')),
  "public_note" TEXT NOT NULL DEFAULT '',
  "pdf_file" TEXT,
  "submitted_by" BLOB REFERENCES "users" ("id") ON DELETE SET NULL,
  "submitted_at" TEXT NOT NULL,
  "updated_at" TEXT NOT NULL,
  -- The download worker's state. `disabled` (deployment flag off) is derived,
  -- never stored. `deleted`: an admin removed the media.
  "download_state" TEXT NOT NULL DEFAULT 'queued'
    CHECK ("download_state" IN ('queued', 'downloading', 'ready', 'failed', 'needs_password', 'deleted')),
  -- Why the last attempt failed; never contains a URL or a secret.
  "download_error" TEXT,
  -- Bare file name `<uuid>` in the data folder `video_downloads` (ADR 0026).
  "video_file" TEXT,
  "video_size" INTEGER CHECK ("video_size" IS NULL OR "video_size" >= 0),
  "video_content_type" TEXT,
  "downloaded_at" TEXT,
  "media_deleted_at" TEXT,
  -- Bumped by every change that makes a running download obsolete (new URL or
  -- password, retry, deletion); a result is stored only for the generation it
  -- started with.
  "download_generation" INTEGER NOT NULL DEFAULT 0,
  CONSTRAINT "ready_has_file" CHECK (("download_state" = 'ready') = ("video_file" IS NOT NULL)),
  CONSTRAINT "file_has_size" CHECK (("video_file" IS NULL) = ("video_size" IS NULL)),
  CONSTRAINT "deleted_has_no_url" CHECK (("download_state" = 'deleted') = ("video_url" IS NULL))
) STRICT;

INSERT INTO "video_applications_new"
  ("id", "act_id", "video_url", "share_password", "status", "public_note", "pdf_file",
   "submitted_by", "submitted_at", "updated_at")
SELECT "id", "act_id", "video_url", "share_password", "status", "public_note", "pdf_file",
   "submitted_by", "submitted_at", "updated_at"
FROM "video_applications";

DROP TABLE "video_applications";
ALTER TABLE "video_applications_new" RENAME TO "video_applications";

INSERT INTO "video_application_history" SELECT * FROM "stash_history";
DROP TABLE "stash_history";
