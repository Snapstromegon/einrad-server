-- The video act Music Control plays in the hall; no row means stopped. The
-- paired info boards read it with their poll.
CREATE TABLE "video_playback" (
  "id" INTEGER PRIMARY KEY NOT NULL CHECK ("id" = 1),
  "act_id" BLOB NOT NULL REFERENCES "acts" ("id") ON DELETE CASCADE,
  -- While playing: the moment the video would have started from 0.
  "started_at" TEXT,
  -- While paused: the position in seconds.
  "paused_position" REAL CHECK ("paused_position" >= 0),
  CHECK (("started_at" IS NULL) <> ("paused_position" IS NULL))
);

-- The playback while it applies: a running video act (also in a rerun) with a
-- downloaded copy. After the reruns' migration, which rebuilds timeplan_slots.
CREATE VIEW "view_video_playback" AS
SELECT
  p.act_id,
  p.started_at IS NOT NULL AS playing,
  COALESCE(p.paused_position, MAX(0.0, (julianday('now') - julianday(p.started_at)) * 86400.0)) AS position
FROM video_playback p
JOIN acts a ON a.id = p.act_id AND a.act_format = 'video'
JOIN video_applications v ON v.act_id = a.id AND v.download_state = 'ready'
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
