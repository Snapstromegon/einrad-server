-- Video qualification rework (#416): the single `mode` becomes separate
-- settings, video downloads move to the system settings, and Nextcloud
-- profiles and share roots exist at system and at event level.
--
-- SQLite can't change CHECKs, UNIQUEs or foreign keys, so the tables are
-- rebuilt; the old ones are renamed out of the way first.

ALTER TABLE "system_settings"
  ADD COLUMN "video_downloads" INTEGER NOT NULL DEFAULT 0 CHECK ("video_downloads" IN (0, 1));

-- The old modes `on` and `on_without_rep_mail` were what started downloads.
UPDATE "system_settings" SET "video_downloads" = 1
WHERE EXISTS (
  SELECT 1 FROM "video_qualification_settings"
  WHERE "mode" IN ('on', 'on_without_rep_mail')
);

ALTER TABLE "video_qualification_settings" RENAME TO "video_qualification_settings_old";

CREATE TABLE "video_qualification_settings" (
  "id" INTEGER NOT NULL PRIMARY KEY CHECK ("id" = 1),
  "enabled" INTEGER NOT NULL DEFAULT 0 CHECK ("enabled" IN (0, 1)),
  -- How clubs submit: `club_mail` the video URL in the app and the mail sent
  -- by the club itself, `upload_club_mail` also the completed PDF in the app,
  -- `upload_auto_mail` the app mails the Verbandsvertreter and the contacts.
  "submission" TEXT NOT NULL DEFAULT 'upload_auto_mail'
    CHECK ("submission" IN ('club_mail', 'upload_club_mail', 'upload_auto_mail')),
  -- Whether clubs see the status and history and get decision mails.
  "club_tracking" INTEGER NOT NULL DEFAULT 0 CHECK ("club_tracking" IN (0, 1)),
  -- Where the form comes from; an enabled feature shows it, so one must be
  -- chosen. New events link the federation's official form.
  "form_source" TEXT DEFAULT 'official' CHECK ("form_source" IN ('bundled', 'official', 'custom', 'uploaded')),
  "form_url" TEXT,
  -- Bare file name in the data folder `video_forms` (ADR 0026).
  "form_pdf" TEXT,
  "instructions" TEXT NOT NULL DEFAULT '',
  -- JSON array of act types.
  "eligible_act_types" TEXT NOT NULL DEFAULT '[]'
    CHECK (json_valid("eligible_act_types") AND json_type("eligible_act_types") = 'array'),
  -- RFC 3339; submissions close at or after it.
  "deadline" TEXT,
  CONSTRAINT "enabled_needs_form_source" CHECK ("enabled" = 0 OR "form_source" IS NOT NULL),
  CONSTRAINT "custom_needs_url" CHECK ("form_source" IS NOT 'custom' OR "form_url" IS NOT NULL),
  CONSTRAINT "uploaded_needs_pdf" CHECK ("form_source" IS NOT 'uploaded' OR "form_pdf" IS NOT NULL)
) STRICT;

INSERT INTO "video_qualification_settings"
  ("id", "enabled", "submission", "club_tracking", "form_source", "form_url", "form_pdf",
   "instructions", "eligible_act_types", "deadline")
SELECT
  "id",
  "mode" <> 'off',
  CASE "mode" WHEN 'link_to_form' THEN 'club_mail' ELSE 'upload_auto_mail' END,
  "mode" IN ('link_tracking', 'on', 'on_without_rep_mail'),
  "form_source", "form_url", "form_pdf", "instructions", "eligible_act_types", "deadline"
FROM "video_qualification_settings_old";

DROP TABLE "video_qualification_settings_old";

ALTER TABLE "video_share_roots" RENAME TO "video_share_roots_old";
ALTER TABLE "nextcloud_profiles" RENAME TO "nextcloud_profiles_old";

-- `system` ones are kept by the system admins for all events, `event` ones by
-- the event.
CREATE TABLE "nextcloud_profiles" (
  "id" BLOB PRIMARY KEY,
  "scope" TEXT NOT NULL DEFAULT 'event' CHECK ("scope" IN ('system', 'event')),
  "name" TEXT NOT NULL CHECK ("name" <> ''),
  "instance_url" TEXT NOT NULL CHECK ("instance_url" <> ''),
  "username" TEXT NOT NULL CHECK ("username" <> ''),
  "app_password" TEXT NOT NULL CHECK ("app_password" <> ''),
  UNIQUE ("scope", "name"),
  -- The target of the share roots' composite foreign key.
  UNIQUE ("id", "scope")
) STRICT;

INSERT INTO "nextcloud_profiles" ("id", "name", "instance_url", "username", "app_password")
SELECT "id", "name", "instance_url", "username", "app_password" FROM "nextcloud_profiles_old";

CREATE TABLE "video_share_roots" (
  "id" BLOB PRIMARY KEY,
  "scope" TEXT NOT NULL DEFAULT 'event' CHECK ("scope" IN ('system', 'event')),
  "instance_url" TEXT NOT NULL CHECK ("instance_url" <> ''),
  "share_token" TEXT NOT NULL CHECK ("share_token" <> ''),
  "password" TEXT,
  -- For a share that disallows downloads: the WebDAV profile's user folder
  -- the share maps to.
  "profile_id" BLOB,
  "profile_scope" TEXT,
  "folder_path" TEXT,
  UNIQUE ("instance_url", "share_token"),
  FOREIGN KEY ("profile_id", "profile_scope") REFERENCES "nextcloud_profiles" ("id", "scope"),
  CONSTRAINT "profile_scope_with_profile" CHECK (("profile_id" IS NULL) = ("profile_scope" IS NULL)),
  -- A system share root must not depend on an event's profile.
  CONSTRAINT "system_root_uses_system_profile" CHECK ("scope" = 'event' OR "profile_scope" IS NULL OR "profile_scope" = 'system'),
  CONSTRAINT "folder_needs_profile" CHECK ("folder_path" IS NULL OR "profile_id" IS NOT NULL),
  CONSTRAINT "profile_needs_folder" CHECK ("profile_id" IS NULL OR "folder_path" IS NOT NULL)
) STRICT;

INSERT INTO "video_share_roots"
  ("id", "instance_url", "share_token", "password", "profile_id", "profile_scope", "folder_path")
SELECT "id", "instance_url", "share_token", "password", "profile_id",
  CASE WHEN "profile_id" IS NOT NULL THEN 'event' END, "folder_path"
FROM "video_share_roots_old";

DROP TABLE "video_share_roots_old";
DROP TABLE "nextcloud_profiles_old";
