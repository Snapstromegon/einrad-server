-- The player state (ADR 0045): what a restart would otherwise lose. Whether a
-- player is connected is not stored; that is its open socket.
CREATE TABLE "hub" (
  "id" INTEGER PRIMARY KEY CHECK ("id" = 1),
  "volume" REAL NOT NULL DEFAULT 1 CHECK ("volume" BETWEEN 0 AND 1)
);
INSERT INTO "hub" ("id") VALUES (1);

CREATE TABLE "players" (
  "id" BLOB PRIMARY KEY NOT NULL,
  "kind" TEXT NOT NULL CHECK ("kind" IN ('web', 'server', 'cli')),
  "name" TEXT NOT NULL,
  "active" BOOLEAN NOT NULL DEFAULT FALSE CHECK ("active" IN (0, 1)),
  "state" TEXT NOT NULL
    CHECK ("state" IN ('idle', 'loading', 'ready', 'playing', 'paused', 'ended', 'error')),
  -- At "position_at"; while it plays, it moves on from there.
  "position" REAL NOT NULL CHECK ("position" >= 0),
  "position_at" TEXT NOT NULL,
  "duration" REAL,
  "file" TEXT,
  "error" TEXT,
  "unlocked" BOOLEAN NOT NULL CHECK ("unlocked" IN (0, 1))
);
CREATE UNIQUE INDEX "players_one_active" ON "players" ("active") WHERE "active";

-- The song on the active player, and the one waiting for it to stop.
CREATE TABLE "hub_songs" (
  "slot" TEXT PRIMARY KEY NOT NULL CHECK ("slot" IN ('cue', 'pending')),
  "act_id" BLOB REFERENCES "acts" ("id") ON DELETE CASCADE,
  "file" TEXT,
  "original" BOOLEAN NOT NULL DEFAULT FALSE CHECK ("original" IN (0, 1)),
  CHECK (("act_id" IS NULL) = ("file" IS NULL)),
  -- A waiting row without a song: unload once the music stops.
  CHECK ("act_id" IS NOT NULL OR "slot" = 'pending')
);

-- What music controls play in their own browser, by their connection.
CREATE TABLE "local_playback" (
  "connection_id" BLOB PRIMARY KEY NOT NULL,
  "act_id" BLOB REFERENCES "acts" ("id") ON DELETE SET NULL,
  "original" BOOLEAN NOT NULL CHECK ("original" IN (0, 1)),
  "state" TEXT NOT NULL
    CHECK ("state" IN ('idle', 'loading', 'ready', 'playing', 'paused', 'ended', 'error')),
  "position" REAL NOT NULL CHECK ("position" >= 0),
  "position_at" TEXT NOT NULL,
  "duration" REAL
);
