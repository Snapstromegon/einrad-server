-- Reverse order: a column can't be dropped while another column's CHECK
-- names it.
ALTER TABLE "system_settings" DROP COLUMN "video_storage_cap_gib";
ALTER TABLE "system_settings" DROP COLUMN "video_max_size_gib";
ALTER TABLE "video_applications" DROP COLUMN "download_generation";
ALTER TABLE "video_applications" DROP COLUMN "pdf_deleted_at";
ALTER TABLE "video_applications" DROP COLUMN "video_deleted_at";
ALTER TABLE "video_applications" DROP COLUMN "downloaded_at";
ALTER TABLE "video_applications" DROP COLUMN "video_content_type";
ALTER TABLE "video_applications" DROP COLUMN "video_size";
ALTER TABLE "video_applications" DROP COLUMN "video_file";
ALTER TABLE "video_applications" DROP COLUMN "download_error";
ALTER TABLE "video_applications" DROP COLUMN "download_state";
