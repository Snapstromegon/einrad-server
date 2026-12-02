-- Video qualification settings (#415): one row per competition database
-- (ADR 0001), the named Nextcloud WebDAV profiles and the public share roots.
-- Secrets (app passwords, share passwords) are stored in clear text for now;
-- encryption at rest is deferred (ADR 0030). They are write-only in the API.
CREATE TABLE "video_qualification_settings" (
  "id" INTEGER NOT NULL PRIMARY KEY CHECK ("id" = 1),
  "mode" TEXT NOT NULL DEFAULT 'off'
    CHECK ("mode" IN ('off', 'link_to_form', 'link_tracking', 'on', 'on_without_rep_mail')),
  -- Where the form comes from; every mode but `off` shows it, so one must be chosen.
  "form_source" TEXT CHECK ("form_source" IN ('bundled', 'official', 'custom', 'uploaded')),
  "form_url" TEXT,
  -- Bare file name in the data folder `video_forms` (ADR 0026).
  "form_pdf" TEXT,
  "instructions" TEXT NOT NULL DEFAULT '',
  "public_event_contact" TEXT NOT NULL DEFAULT '',
  "public_representative_contact" TEXT NOT NULL DEFAULT '',
  -- JSON arrays of text.
  "event_recipients" TEXT NOT NULL DEFAULT '[]'
    CHECK (json_valid("event_recipients") AND json_type("event_recipients") = 'array'),
  "representative_recipients" TEXT NOT NULL DEFAULT '[]'
    CHECK (json_valid("representative_recipients") AND json_type("representative_recipients") = 'array'),
  "eligible_act_types" TEXT NOT NULL DEFAULT '[]'
    CHECK (json_valid("eligible_act_types") AND json_type("eligible_act_types") = 'array'),
  -- RFC 3339; submissions close at or after it.
  "deadline" TEXT,
  CONSTRAINT "mode_needs_form_source" CHECK ("mode" = 'off' OR "form_source" IS NOT NULL),
  CONSTRAINT "custom_needs_url" CHECK ("form_source" IS NOT 'custom' OR "form_url" IS NOT NULL),
  CONSTRAINT "uploaded_needs_pdf" CHECK ("form_source" IS NOT 'uploaded' OR "form_pdf" IS NOT NULL)
) STRICT;

INSERT INTO "video_qualification_settings" ("id") VALUES (1);

CREATE TABLE "nextcloud_profiles" (
  "id" BLOB PRIMARY KEY,
  "name" TEXT NOT NULL UNIQUE CHECK ("name" <> ''),
  "instance_url" TEXT NOT NULL CHECK ("instance_url" <> ''),
  "username" TEXT NOT NULL CHECK ("username" <> ''),
  "app_password" TEXT NOT NULL CHECK ("app_password" <> '')
) STRICT;

CREATE TABLE "video_share_roots" (
  "id" BLOB PRIMARY KEY,
  "instance_url" TEXT NOT NULL CHECK ("instance_url" <> ''),
  "share_token" TEXT NOT NULL CHECK ("share_token" <> ''),
  "password" TEXT,
  -- For a share that disallows downloads: the WebDAV profile's user folder
  -- the share maps to.
  "profile_id" BLOB REFERENCES "nextcloud_profiles" ("id"),
  "folder_path" TEXT,
  UNIQUE ("instance_url", "share_token"),
  CONSTRAINT "folder_needs_profile" CHECK ("folder_path" IS NULL OR "profile_id" IS NOT NULL),
  CONSTRAINT "profile_needs_folder" CHECK ("profile_id" IS NULL OR "folder_path" IS NOT NULL)
) STRICT;
