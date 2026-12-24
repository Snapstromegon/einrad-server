-- A video the organizer uploaded for a video act, e.g. when the download of
-- the submitted link doesn't work. It wins over a downloaded copy.
CREATE TABLE "act_video_uploads" (
  "act_id" BLOB NOT NULL PRIMARY KEY REFERENCES "acts" ("id") ON DELETE CASCADE,
  -- Bare name in video_uploads under data_path.
  "file" TEXT NOT NULL UNIQUE CHECK (length("file") = 36 AND "file" NOT LIKE '%/%'),
  "size" INTEGER NOT NULL CHECK ("size" > 0),
  "content_type" TEXT NOT NULL CHECK ("content_type" LIKE 'video/%'),
  "uploaded_at" DATETIME NOT NULL
);

-- Files of replaced or deleted uploads, waiting to be removed from disk, as
-- for the Kürfotos: however the act was deleted, no file stays behind.
CREATE TABLE "act_video_upload_trash" (
  "id" INTEGER NOT NULL PRIMARY KEY,
  "file" TEXT NOT NULL
);

CREATE TRIGGER "act_video_uploads_trash_deleted" AFTER DELETE ON "act_video_uploads"
BEGIN
  INSERT INTO "act_video_upload_trash" ("file") VALUES (OLD."file");
END;

CREATE TRIGGER "act_video_uploads_trash_replaced" AFTER UPDATE OF "file" ON "act_video_uploads"
WHEN OLD."file" <> NEW."file"
BEGIN
  INSERT INTO "act_video_upload_trash" ("file") VALUES (OLD."file");
END;

-- The video of each act that has one on the server: the upload, else the
-- downloaded copy.
CREATE VIEW "view_act_video" AS
SELECT act_id, file, content_type, TRUE AS uploaded
FROM act_video_uploads
UNION ALL
SELECT act_id, video_file, video_content_type, FALSE
FROM video_applications
WHERE video_file IS NOT NULL
  AND act_id NOT IN (SELECT act_id FROM act_video_uploads);

DROP VIEW "view_video_playback";

-- The playback while it applies: a running video act (also in a rerun) with a
-- video on the server.
CREATE VIEW "view_video_playback" AS
SELECT
  p.act_id,
  p.started_at IS NOT NULL AS playing,
  COALESCE(p.paused_position, MAX(0.0, (julianday('now') - julianday(p.started_at)) * 86400.0)) AS position,
  v.file AS version
FROM video_playback p
JOIN acts a ON a.id = p.act_id AND a.act_format = 'video'
JOIN view_act_video v ON v.act_id = a.id
WHERE (a.started_at IS NOT NULL AND a.ended_at IS NULL)
  OR EXISTS (
    SELECT 1 FROM final_slots s JOIN finals f ON f.id = s.final_id
    WHERE s.act_id = a.id AND s.started_at IS NOT NULL AND s.ended_at IS NULL
      AND f.placement_published
  )
  OR EXISTS (
    SELECT 1 FROM timeplan_slots t
    WHERE t.rerun AND t.started_at IS NOT NULL AND t.ended_at IS NULL
      AND (t.act_id = a.id OR EXISTS (
        SELECT 1 FROM final_slots s JOIN finals f ON f.id = s.final_id
        WHERE s.heat_id = t.heat_id AND s.number = t.number AND s.act_id = a.id
          AND f.placement_published
      ))
  );
