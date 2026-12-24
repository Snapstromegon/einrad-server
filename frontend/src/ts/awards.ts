// Pure helpers of the award ceremony (ADR 0043), so the unit tests can import
// them without a DOM.
import type { schemas } from "./apiClient";

/** What a step of the ceremony screen shows, in words. */
export const stepText = (
  awards: Pick<schemas.Awards, "groups" | "queue">,
  step: schemas.AwardStep | null | undefined,
) => {
  if (!step) {
    return "„Siegerehrung“";
  }
  const group = awards.groups.find((g) => g.id === step.group_id)?.name;
  const entry = awards.queue.find((e) => e.id === step.entry_id);
  return entry
    ? `${group}: ${entry.place}. Platz ${entry.label}`
    : `${group}: Titel`;
};

/** The song "Nächster" plays: the first open one outside the groups. */
export const nextFreeSong = (queue: readonly schemas.QueueEntry[]) =>
  queue.find((entry) => !entry.group_id && entry.state === "queued");

/**
 * How much the ceremony screen shrinks the texts beside the photos, so that
 * long pair names and act names still fit: by their area, for long ones only.
 */
export const textScale = (texts: readonly string[]) =>
  Math.max(0.5, Math.min(1, Math.sqrt(100 / texts.join("").length)));

/**
 * Whether the cued song is the award queue's doing, so that the music control
 * doesn't warn of a wrong song. A group's act counts only once its song is in
 * use: the groups hold nearly every act.
 */
export const isAwardSong = (
  queue: readonly schemas.QueueEntry[],
  actId: string | undefined,
) =>
  queue.some(
    (entry) =>
      entry.act_id === actId && (!entry.group_id || entry.state !== "queued"),
  );
