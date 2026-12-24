-- The photo source can be a saved Nextcloud login and a folder in it, instead
-- of a typed `photos_source`.
ALTER TABLE "competition" ADD COLUMN "photos_profile_id" BLOB REFERENCES "nextcloud_profiles" ("id");
ALTER TABLE "competition" ADD COLUMN "photos_folder" TEXT
  CONSTRAINT "photos_folder_with_profile" CHECK (("photos_folder" IS NULL) = ("photos_profile_id" IS NULL))
  CONSTRAINT "photos_login_or_source" CHECK ("photos_profile_id" IS NULL OR "photos_source" IS NULL);
