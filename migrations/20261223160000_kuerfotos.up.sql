-- Kürfotos (#444, ADR 0026): photos linked to acts, fetched and kept by the
-- server. Each row holds exactly one photo: the same photo linked to two acts
-- is two rows with two sets of files.
CREATE TABLE "kuerfotos" (
  "id" BLOB NOT NULL PRIMARY KEY,
  "act_id" BLOB NOT NULL REFERENCES "acts" ("id") ON DELETE CASCADE,
  "source_kind" TEXT NOT NULL CHECK ("source_kind" IN ('photo_source', 'url')),
  -- The photo's location in the photo source (WebDAV href or local path), or
  -- the pasted URL.
  "source" TEXT NOT NULL CHECK ("source" <> ''),
  -- The photo source the location is in: the same location in another source
  -- is another photo.
  "photo_source" TEXT,
  -- Bare names in photos/original and photos/resized under data_path, set
  -- before the fetch so that no file exists without its row knowing it.
  "original_file" TEXT NOT NULL CHECK ("original_file" NOT IN ('', '.', '..') AND "original_file" NOT LIKE '%/%'),
  "resized_file" TEXT NOT NULL CHECK ("resized_file" NOT IN ('', '.', '..') AND "resized_file" NOT LIKE '%/%'),
  -- 'unreachable' (nicht erreichbar) until the photo has been fetched once.
  "status" TEXT NOT NULL CHECK ("status" IN ('available', 'unreachable')),
  -- Why the last fetch failed, for people.
  "error" TEXT,
  "created_at" DATETIME NOT NULL,
  CHECK (("source_kind" = 'photo_source') = ("photo_source" IS NOT NULL)),
  CHECK ("status" = 'unreachable' OR "error" IS NULL)
);

-- An act has a photo once. IFNULL, as NULLs would count as different. Also
-- finds an act's Kürfotos.
CREATE UNIQUE INDEX "kuerfotos_act_photo" ON "kuerfotos" ("act_id", "source", IFNULL("photo_source", ''));

-- Files of deleted Kürfotos, waiting to be removed from disk. A trigger
-- fills it, so deleting an act (which cascades to its Kürfotos) leaves no
-- file behind however the act was deleted; the server empties it.
CREATE TABLE "kuerfoto_trash" (
  "id" INTEGER NOT NULL PRIMARY KEY,
  "original_file" TEXT NOT NULL,
  "resized_file" TEXT NOT NULL
);

CREATE TRIGGER "kuerfotos_trash_files" AFTER DELETE ON "kuerfotos"
BEGIN
  INSERT INTO "kuerfoto_trash" ("original_file", "resized_file")
  VALUES (OLD."original_file", OLD."resized_file");
END;
