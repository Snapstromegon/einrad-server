-- Back to the single mode. System-level profiles and share roots are lost, and
-- an event share root that used a system profile loses its mapping.
ALTER TABLE "video_share_roots" RENAME TO "video_share_roots_new";
ALTER TABLE "nextcloud_profiles" RENAME TO "nextcloud_profiles_new";

CREATE TABLE "nextcloud_profiles" (
  "id" BLOB PRIMARY KEY,
  "name" TEXT NOT NULL UNIQUE CHECK ("name" <> ''),
  "instance_url" TEXT NOT NULL CHECK ("instance_url" <> ''),
  "username" TEXT NOT NULL CHECK ("username" <> ''),
  "app_password" TEXT NOT NULL CHECK ("app_password" <> '')
) STRICT;

INSERT INTO "nextcloud_profiles" ("id", "name", "instance_url", "username", "app_password")
SELECT "id", "name", "instance_url", "username", "app_password"
FROM "nextcloud_profiles_new" WHERE "scope" = 'event';

CREATE TABLE "video_share_roots" (
  "id" BLOB PRIMARY KEY,
  "instance_url" TEXT NOT NULL CHECK ("instance_url" <> ''),
  "share_token" TEXT NOT NULL CHECK ("share_token" <> ''),
  "password" TEXT,
  "profile_id" BLOB REFERENCES "nextcloud_profiles" ("id"),
  "folder_path" TEXT,
  UNIQUE ("instance_url", "share_token"),
  CONSTRAINT "folder_needs_profile" CHECK ("folder_path" IS NULL OR "profile_id" IS NOT NULL),
  CONSTRAINT "profile_needs_folder" CHECK ("profile_id" IS NULL OR "folder_path" IS NOT NULL)
) STRICT;

INSERT INTO "video_share_roots"
  ("id", "instance_url", "share_token", "password", "profile_id", "folder_path")
SELECT "id", "instance_url", "share_token", "password",
  CASE WHEN "profile_scope" = 'event' THEN "profile_id" END,
  CASE WHEN "profile_scope" = 'event' THEN "folder_path" END
FROM "video_share_roots_new" WHERE "scope" = 'event';

DROP TABLE "video_share_roots_new";
DROP TABLE "nextcloud_profiles_new";

ALTER TABLE "video_qualification_settings" RENAME TO "video_qualification_settings_new";

CREATE TABLE "video_qualification_settings" (
  "id" INTEGER NOT NULL PRIMARY KEY CHECK ("id" = 1),
  "mode" TEXT NOT NULL DEFAULT 'off'
    CHECK ("mode" IN ('off', 'link_to_form', 'link_tracking', 'on', 'on_without_rep_mail')),
  "form_source" TEXT DEFAULT 'official' CHECK ("form_source" IN ('bundled', 'official', 'custom', 'uploaded')),
  "form_url" TEXT,
  "form_pdf" TEXT,
  "instructions" TEXT NOT NULL DEFAULT '',
  "eligible_act_types" TEXT NOT NULL DEFAULT '[]'
    CHECK (json_valid("eligible_act_types") AND json_type("eligible_act_types") = 'array'),
  "deadline" TEXT,
  CONSTRAINT "mode_needs_form_source" CHECK ("mode" = 'off' OR "form_source" IS NOT NULL),
  CONSTRAINT "custom_needs_url" CHECK ("form_source" IS NOT 'custom' OR "form_url" IS NOT NULL),
  CONSTRAINT "uploaded_needs_pdf" CHECK ("form_source" IS NOT 'uploaded' OR "form_pdf" IS NOT NULL)
) STRICT;

INSERT INTO "video_qualification_settings"
  ("id", "mode", "form_source", "form_url", "form_pdf", "instructions", "eligible_act_types",
   "deadline")
SELECT
  "id",
  CASE
    WHEN NOT "enabled" THEN 'off'
    WHEN "submission" = 'club_mail' THEN 'link_to_form'
    WHEN "submission" = 'upload_auto_mail'
      AND (SELECT "video_downloads" FROM "system_settings" WHERE "id" = 1) THEN 'on'
    ELSE 'link_tracking'
  END,
  "form_source", "form_url", "form_pdf", "instructions", "eligible_act_types", "deadline"
FROM "video_qualification_settings_new";

DROP TABLE "video_qualification_settings_new";

ALTER TABLE "system_settings" DROP COLUMN "video_downloads";
