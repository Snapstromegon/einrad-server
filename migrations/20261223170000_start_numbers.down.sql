DROP TRIGGER "final_slots_start_number";
DROP TRIGGER "acts_start_number";
DROP TABLE "start_numbers";
DROP INDEX "final_slots_place";
ALTER TABLE "competition" DROP COLUMN "start_numbers_sealed_at";
