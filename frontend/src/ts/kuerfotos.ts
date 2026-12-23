// Pure helpers for Kürfotos, so the unit tests can import them without a DOM.
import type { schemas } from "./apiClient";
import { blockOf, slotAct } from "./utils";

/** The same image as a small copy, for grids. */
export const thumbnailUrl = (url: string) =>
  `${url}${url.includes("?") ? "&" : "?"}thumbnail=true`;

export interface TimeRange {
  from: number;
  /** `Infinity` while the act runs. */
  to: number;
}

/** When an act ran: twice if it also ran in a final. */
export const actRanges = (
  timeplan: schemas.Timeplan,
  actId: string,
): TimeRange[] =>
  timeplan.items.flatMap((item) =>
    (blockOf(item)?.slots ?? []).flatMap((slot) => {
      const act = slotAct(slot);
      return act?.id === actId && act.started_at
        ? [
            {
              from: Date.parse(act.started_at),
              to: act.ended_at ? Date.parse(act.ended_at) : Infinity,
            },
          ]
        : [];
    }),
  );

/** Whether a photo of this time was taken while the act ran. */
export const takenDuring = (modified: string, ranges: TimeRange[]) => {
  const at = Date.parse(modified);
  return ranges.some(({ from, to }) => at >= from && at <= to);
};
