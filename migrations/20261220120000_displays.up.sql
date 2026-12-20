-- Paired displays (#591): venue screens that show the info board without a
-- login. The device token and the pairing secret are only stored as SHA-256
-- hashes. A display is valid until revoked or the current competition's last
-- day plus one; that is derived, not stored.
CREATE TABLE "displays" (
  "id" BLOB PRIMARY KEY,
  "name" TEXT NOT NULL CHECK (trim("name") <> ''),
  "token_hash" BLOB NOT NULL UNIQUE,
  -- UTC timestamp: when the pairing code was confirmed.
  "paired_at" TEXT NOT NULL,
  "paired_by" BLOB REFERENCES "users" ("id") ON DELETE SET NULL,
  "last_seen_at" TEXT,
  "revoked_at" TEXT
) STRICT;

-- A code the board shows (and its QR code links to) until a user confirms it;
-- the board's next poll turns the confirmed code into a display.
CREATE TABLE "display_pairing_codes" (
  "id" BLOB PRIMARY KEY,
  "pin" TEXT NOT NULL UNIQUE CHECK ("pin" GLOB '[0-9][0-9][0-9][0-9][0-9][0-9]'),
  "claim_hash" BLOB NOT NULL UNIQUE,
  -- UTC timestamp: created + 24 h.
  "expires_at" TEXT NOT NULL,
  -- Set with the confirmation.
  "name" TEXT CHECK ("name" IS NULL OR trim("name") <> ''),
  "confirmed_by" BLOB REFERENCES "users" ("id") ON DELETE SET NULL,
  -- UTC timestamp.
  "confirmed_at" TEXT,
  CHECK (("name" IS NULL) = ("confirmed_at" IS NULL))
) STRICT;
