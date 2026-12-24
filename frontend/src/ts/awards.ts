// Pure helpers of the award ceremony (ADR 0042), so the unit tests can import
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
