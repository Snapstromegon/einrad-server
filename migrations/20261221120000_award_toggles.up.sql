-- Whether replacement riders get a medal like the others, and whether the
-- riders of the single and pair finals get a certificate besides their
-- categories' ones.
ALTER TABLE "competition" ADD COLUMN "replacements_get_medal" BOOLEAN NOT NULL DEFAULT TRUE CHECK ("replacements_get_medal" IN (0, 1));
ALTER TABLE "competition" ADD COLUMN "finals_get_certificates" BOOLEAN NOT NULL DEFAULT TRUE CHECK ("finals_get_certificates" IN (0, 1));
