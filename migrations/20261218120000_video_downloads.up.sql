-- Video downloads and per-file deletion (#414, ADR 0035).
--
-- The download state of an application, the downloaded copy, the deletion
-- marks of the video copy and of the PDF, and the size limits of the system.
-- Rules are column CHECKs on the added columns; each only names columns that
-- already exist at that point, so the order below matters.
ALTER TABLE "video_applications" ADD COLUMN "download_state" TEXT NOT NULL DEFAULT 'queued'
  -- `disabled` (downloads off) is derived, never stored. `deleted`: an admin
  -- removed the downloaded copy; it is fetched again only by a retry.
  CHECK ("download_state" IN ('queued', 'downloading', 'ready', 'failed', 'needs_password', 'deleted'));
-- Why the last attempt failed; never contains a URL or a secret.
ALTER TABLE "video_applications" ADD COLUMN "download_error" TEXT;
-- Bare file name `<uuid>` in the data folder `video_downloads` (ADR 0026).
ALTER TABLE "video_applications" ADD COLUMN "video_file" TEXT
  CHECK (("download_state" = 'ready') = ("video_file" IS NOT NULL));
ALTER TABLE "video_applications" ADD COLUMN "video_size" INTEGER
  CHECK (("video_file" IS NULL) = ("video_size" IS NULL) AND ("video_size" IS NULL OR "video_size" >= 0));
ALTER TABLE "video_applications" ADD COLUMN "video_content_type" TEXT;
ALTER TABLE "video_applications" ADD COLUMN "downloaded_at" TEXT;
ALTER TABLE "video_applications" ADD COLUMN "video_deleted_at" TEXT
  CHECK (("download_state" = 'deleted') = ("video_deleted_at" IS NOT NULL));
-- Set while the PDF is deleted; a new PDF clears it.
ALTER TABLE "video_applications" ADD COLUMN "pdf_deleted_at" TEXT
  CHECK ("pdf_deleted_at" IS NULL OR "pdf_file" IS NULL);
-- Bumped by every change that makes a running download obsolete (new URL or
-- password, retry, deletion); a result is stored only for the generation it
-- started with.
ALTER TABLE "video_applications" ADD COLUMN "download_generation" INTEGER NOT NULL DEFAULT 0;

-- Size limits in GiB. NULL: the built-in 10 GiB per video, and no total cap.
ALTER TABLE "system_settings" ADD COLUMN "video_max_size_gib" INTEGER
  CHECK ("video_max_size_gib" IS NULL OR "video_max_size_gib" > 0);
ALTER TABLE "system_settings" ADD COLUMN "video_storage_cap_gib" INTEGER
  CHECK ("video_storage_cap_gib" IS NULL OR "video_storage_cap_gib" > 0);
