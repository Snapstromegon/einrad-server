-- The database refuses what the code never writes (#419): a booking of 0, a
-- date that is none, and log JSON that is none. The code still checks first,
-- for its German messages.
--
-- Nothing references `bookings` or `booking_log` (no foreign keys into them,
-- no views, no triggers), so dropping them runs no ON DELETE action, which
-- matters because sqlx's migration transaction can't switch foreign keys off.
-- `bookings` itself still points to `clubs`.

CREATE TABLE "bookings_new" (
  "id" BLOB PRIMARY KEY,
  -- Negative for money going out, e.g. a refund.
  "amount" REAL NOT NULL CHECK ("amount" <> 0),
  "date" DATE NOT NULL CHECK ("date" IS date("date")),
  "note" TEXT NOT NULL DEFAULT '',
  -- Set: a payment of this club. NULL: unassigned, or ignored.
  "club_id" BLOB REFERENCES "clubs" ("id"),
  "ignored" BOOLEAN NOT NULL DEFAULT false,
  CHECK (NOT ("ignored" AND "club_id" IS NOT NULL))
);

INSERT INTO "bookings_new" ("id", "amount", "date", "note", "club_id", "ignored")
SELECT "id", "amount", "date", "note", "club_id", "ignored" FROM "bookings" ORDER BY "rowid";

DROP TABLE "bookings";
ALTER TABLE "bookings_new" RENAME TO "bookings";
CREATE INDEX "bookings_club_id" ON "bookings" ("club_id");

CREATE TABLE "booking_log_new" (
  "id" INTEGER PRIMARY KEY AUTOINCREMENT,
  "booking_id" BLOB,
  "at" DATETIME NOT NULL,
  "user_id" BLOB,
  "user_name" TEXT,
  "roles" TEXT NOT NULL DEFAULT '[]' CHECK (json_valid("roles")),
  "action" TEXT NOT NULL CHECK ("action" IN (
    'created', 'edited', 'assigned', 'unassigned', 'ignored', 'deleted', 'taken_over',
    'waived', 'waiver_revoked'
  )),
  "before" TEXT CHECK ("before" IS NULL OR json_valid("before")),
  "after" TEXT CHECK ("after" IS NULL OR json_valid("after")),
  "waiver" TEXT CHECK ("waiver" IS NULL OR json_valid("waiver")),
  CHECK (("booking_id" IS NULL) = ("waiver" IS NOT NULL))
);

INSERT INTO "booking_log_new"
  ("id", "booking_id", "at", "user_id", "user_name", "roles", "action", "before", "after", "waiver")
SELECT "id", "booking_id", "at", "user_id", "user_name", "roles", "action", "before", "after", "waiver"
FROM "booking_log";

DROP TABLE "booking_log";
ALTER TABLE "booking_log_new" RENAME TO "booking_log";
