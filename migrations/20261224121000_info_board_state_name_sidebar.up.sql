-- Info board states (ADR 0041): whether the entry's name and the sidebar show.
ALTER TABLE "info_board_states" ADD COLUMN "show_name" BOOLEAN NOT NULL DEFAULT TRUE
  CHECK ("show_name" IN (0, 1));
ALTER TABLE "info_board_states" ADD COLUMN "show_sidebar" BOOLEAN NOT NULL DEFAULT TRUE
  CHECK ("show_sidebar" IN (0, 1));
