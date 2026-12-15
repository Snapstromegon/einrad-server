-- Federation representatives (Verbandsvertreter) and groups of them, kept by
-- system admins for all events (#415). A person is stored once and can be in
-- several groups. An event's video qualification references the groups it
-- uses; their members are its representatives as the groups stand.
CREATE TABLE "federation_representatives" (
  "id" BLOB PRIMARY KEY,
  "name" TEXT NOT NULL CHECK ("name" <> ''),
  "email" TEXT NOT NULL UNIQUE COLLATE NOCASE CHECK ("email" <> ''),
  -- E.g. the federation the representative belongs to.
  "label" TEXT NOT NULL DEFAULT ''
) STRICT;

CREATE TABLE "federation_representative_groups" (
  "id" BLOB PRIMARY KEY,
  "name" TEXT NOT NULL UNIQUE CHECK ("name" <> '')
) STRICT;

-- Deleting a person or a group removes their memberships.
CREATE TABLE "federation_representative_group_members" (
  "group_id" BLOB NOT NULL
    REFERENCES "federation_representative_groups" ("id") ON DELETE CASCADE,
  "representative_id" BLOB NOT NULL
    REFERENCES "federation_representatives" ("id") ON DELETE CASCADE,
  PRIMARY KEY ("group_id", "representative_id")
) STRICT;

-- The groups the competition's video qualification uses. A group in use can't
-- be deleted.
CREATE TABLE "video_federation_representative_groups" (
  "group_id" BLOB PRIMARY KEY
    REFERENCES "federation_representative_groups" ("id")
) STRICT;
