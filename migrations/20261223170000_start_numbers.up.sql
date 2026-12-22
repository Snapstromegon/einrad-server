-- Event-wide start numbers (#470, ADR 0040). A number is handed out once:
-- AUTOINCREMENT never reuses one, and it stays taken when its act is deleted.
CREATE TABLE "start_numbers" (
  "number" INTEGER PRIMARY KEY AUTOINCREMENT CHECK ("number" > 0),
  "act_id" BLOB UNIQUE REFERENCES "acts" ("id") ON DELETE SET NULL
);

-- Publishing numbers every act there is; this covers each later one, however it
-- is created.
CREATE TRIGGER "acts_start_number" AFTER INSERT ON "acts"
WHEN EXISTS (SELECT 1 FROM "competition" WHERE "startlist_published_at" IS NOT NULL)
BEGIN
  INSERT INTO "start_numbers" ("act_id") VALUES (NEW."id");
END;

-- Backfill for an already published start list, in the planned order of
-- `timeplan::load`: blocks by position; in a block started acts, then the
-- hand-ordered ones, then the rest by category and act order. Acts in no block
-- (incomplete, withdrawn, no block of their category) come last. Ties between
-- equal category or act orders may break differently.
INSERT INTO "start_numbers" ("act_id")
WITH "direct" AS (
  -- The final an act starts in directly, as its heat's Vorlauf is skipped.
  SELECT a."id" AS "act_id", (
    SELECT fs."final_id"
    FROM "final_slots" fs
    JOIN "finals" f ON f."id" = fs."final_id"
    JOIN "timeplan" t ON t."final_id" = f."id" AND t."kind" = 'acts'
    WHERE fs."heat_id" = h."id"
    ORDER BY f."order", f."name"
    LIMIT 1
  ) AS "final_id"
  FROM "view_act" a
  JOIN "categories" c ON c."id" = a."category_id"
  JOIN "heats" h ON h."id" = c."heat_id" AND h."skip"
),
"planned" AS (
  SELECT
    a."id" AS "act_id",
    COALESCE(
      (
        SELECT s."timeplan_id" FROM "timeplan_slots" s
        WHERE s."act_id" = a."id" AND s."in_final" = (d."final_id" IS NOT NULL)
      ),
      (SELECT t."id" FROM "timeplan" t WHERE t."final_id" = d."final_id" AND t."kind" = 'acts'),
      (
        SELECT t."id" FROM "timeplan" t
        WHERE d."final_id" IS NULL AND t."category_id" = a."category_id" AND t."kind" = 'acts'
        ORDER BY t."started_at" IS NULL, t."position", t."id"
        LIMIT 1
      )
    ) AS "block_id",
    (
      SELECT s."position" FROM "timeplan_slots" s
      WHERE s."act_id" = a."id" AND s."in_final" = (d."final_id" IS NOT NULL)
    ) AS "slot_position"
  FROM "view_act" a
  LEFT JOIN "direct" d ON d."act_id" = a."id"
  WHERE a."category_id" IS NOT NULL AND a."withdrawn_at" IS NULL
)
SELECT a."id"
FROM "view_act" a
LEFT JOIN "planned" p ON p."act_id" = a."id"
LEFT JOIN "timeplan" t ON t."id" = p."block_id"
LEFT JOIN "categories" c ON c."id" = a."category_id"
WHERE EXISTS (SELECT 1 FROM "competition" WHERE "startlist_published_at" IS NOT NULL)
ORDER BY
  t."id" IS NULL, t."position", t."id",
  a."started_at" IS NULL,
  p."slot_position" IS NULL, p."slot_position",
  c."order" IS NULL, c."order", a."order", a."created_at", a."id";
