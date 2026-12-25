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

/**
 * What an award queue entry offers for its act's Kürfotos on the info board;
 * `blocked`: only while the info board shows the ceremony.
 */
export const boardAction = (
  actId: string,
  shown: string | null | undefined,
  atAward: boolean,
  photos: number,
) =>
  shown === actId ? "hide" : !photos ? undefined : atAward ? "show" : "blocked";

/** How long the info board shows each Kürfoto, in ms. */
export const SLIDE_MS = 5000;

/**
 * Cycles through photos: each is loaded before it replaces the one shown, so
 * nothing flashes in between, and one that fails to load is left out. Shows
 * `undefined` while there is nothing to show.
 */
export class Slideshow<T> {
  private urls: string[] = [];
  private current?: string;
  private timer?: ReturnType<typeof setTimeout>;
  /** Outdates the loads of an earlier step. */
  private step = 0;

  constructor(
    private load: (url: string) => Promise<T>,
    private show: (photo?: T) => void,
  ) {}

  set(urls: string[]) {
    if (urls.join("\n") === this.urls.join("\n")) return;
    this.urls = urls;
    if (!urls.length) {
      this.stop();
      this.current = undefined;
      this.show(undefined);
      return;
    }
    this.resume();
  }

  stop() {
    this.step++;
    clearTimeout(this.timer);
  }

  /** Goes on with the photo shown, or loads one if there is none yet. */
  resume() {
    this.stop();
    if (this.current && this.urls.includes(this.current)) {
      this.schedule();
    } else if (this.urls.length) {
      void this.advance();
    }
  }

  private schedule() {
    this.timer = setTimeout(() => void this.advance(), SLIDE_MS);
  }

  private async advance() {
    const step = ++this.step;
    const { urls, current } = this;
    const start = current ? urls.indexOf(current) + 1 : 0;
    let loaded = false;
    for (let i = 0; i < urls.length; i++) {
      const url = urls[(start + i) % urls.length]!;
      // Back at the one on screen: it stays.
      if (url === current) {
        loaded = true;
        break;
      }
      try {
        const photo = await this.load(url);
        if (step !== this.step) return;
        this.current = url;
        this.show(photo);
        loaded = true;
        break;
      } catch {
        if (step !== this.step) return;
      }
    }
    if (!loaded) {
      this.current = undefined;
      this.show(undefined);
    }
    this.schedule();
  }
}
