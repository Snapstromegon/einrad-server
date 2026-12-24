-- The rack in the hall is in charge (ADR 0044): the row's existence is the
-- switch, on the server that receives the rack's public plan.
CREATE TABLE "rack_takeover" (
  "id" INTEGER PRIMARY KEY CHECK ("id" = 1),
  -- What the rack pushed last: the public plan as JSON, `null` while its
  -- start list is unpublished.
  "plan" TEXT CHECK ("plan" IS NULL OR json_valid("plan")),
  -- When the rack made it and when it arrived, Unix milliseconds.
  "made_at" INTEGER,
  "received_at" INTEGER,
  CHECK (("plan" IS NULL) = ("made_at" IS NULL)),
  CHECK (("plan" IS NULL) = ("received_at" IS NULL))
);
