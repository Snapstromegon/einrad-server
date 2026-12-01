-- Back to the tables without the new CHECKs; the data stays.
CREATE TABLE "bookings_old" (
  "id" BLOB PRIMARY KEY,
  "amount" REAL NOT NULL,
  "date" DATE NOT NULL,
  "note" TEXT NOT NULL DEFAULT '',
  "club_id" BLOB REFERENCES "clubs" ("id"),
  "ignored" BOOLEAN NOT NULL DEFAULT false,
  CHECK (NOT ("ignored" AND "club_id" IS NOT NULL))
);
INSERT INTO "bookings_old" SELECT "id", "amount", "date", "note", "club_id", "ignored" FROM "bookings" ORDER BY "rowid";
DROP TABLE "bookings";
ALTER TABLE "bookings_old" RENAME TO "bookings";
CREATE INDEX "bookings_club_id" ON "bookings" ("club_id");

CREATE TABLE "booking_log_old" (
  "id" INTEGER PRIMARY KEY AUTOINCREMENT,
  "booking_id" BLOB,
  "at" DATETIME NOT NULL,
  "user_id" BLOB,
  "user_name" TEXT,
  "roles" TEXT NOT NULL DEFAULT '[]',
  "action" TEXT NOT NULL CHECK ("action" IN (
    'created', 'edited', 'assigned', 'unassigned', 'ignored', 'deleted', 'taken_over',
    'waived', 'waiver_revoked'
  )),
  "before" TEXT,
  "after" TEXT,
  "waiver" TEXT,
  CHECK (("booking_id" IS NULL) = ("waiver" IS NOT NULL))
);
INSERT INTO "booking_log_old" SELECT "id", "booking_id", "at", "user_id", "user_name", "roles", "action", "before", "after", "waiver" FROM "booking_log";
DROP TABLE "booking_log";
ALTER TABLE "booking_log_old" RENAME TO "booking_log";
