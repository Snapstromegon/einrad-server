import { html } from "lit";

import type { schemas } from "./apiClient";
import {
  formatSongDuration,
  rateSongDuration,
  songDurationHint,
} from "./utils";

/**
 * An act's music length, rated against the allowed length of its category;
 * plain while there is nothing to compare it to.
 */
export const songDurationChip = (
  act: Pick<schemas.Act, "song_duration_ms" | "category_id">,
  categories: readonly schemas.Category[],
) => {
  const allowed = categories.find(
    (category) => category.id === act.category_id,
  )?.act_duration_seconds;
  const rating = rateSongDuration(act.song_duration_ms, allowed);
  const length = formatSongDuration(act.song_duration_ms);
  return rating
    ? html`<span
        class="chip ${rating}"
        title=${songDurationHint(act.song_duration_ms!, allowed!)}
        >${length}</span
      >`
    : html`<span class="muted" title="Länge der Musik">${length}</span>`;
};
