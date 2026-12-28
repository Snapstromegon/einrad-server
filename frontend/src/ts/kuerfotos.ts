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

/** The act to link photos to unless one is chosen: the running one, else the
 * last finished one. */
export const defaultActId = (timeplan: schemas.Timeplan) => {
  const acts = timeplan.items
    .flatMap((item) => blockOf(item)?.slots ?? [])
    .flatMap((slot) => slotAct(slot) ?? [])
    .filter((act) => act.started_at);
  const running = acts.find((act) => !act.ended_at);
  if (running) return running.id;
  return acts
    .sort((a, b) => Date.parse(a.ended_at!) - Date.parse(b.ended_at!))
    .at(-1)?.id;
};

/** The ids from `anchor` to `end`, both included, in either direction; only
 * `end` if the anchor is gone. */
export const rangeIds = (ids: string[], anchor: string, end: string) => {
  const [from, to] = [ids.indexOf(anchor), ids.indexOf(end)].sort(
    (a, b) => a - b,
  );
  return from < 0 ? [end] : ids.slice(from, to + 1);
};

export interface FolderNode {
  path: string;
  name: string;
  /** In it and below. */
  photos: number;
  children: FolderNode[];
}

/** The tree of the server's flat list; its root is the path `""`. */
export const folderTree = (folders: schemas.PhotoFolder[]): FolderNode => {
  const nodes = new Map<string, FolderNode>();
  const node = (path: string): FolderNode => {
    let found = nodes.get(path);
    if (!found) {
      const slash = path.lastIndexOf("/");
      found = { path, name: path.slice(slash + 1), photos: 0, children: [] };
      nodes.set(path, found);
      if (path) node(path.slice(0, Math.max(slash, 0))).children.push(found);
    }
    return found;
  };
  const root = node("");
  for (const { path, photos } of folders) node(path).photos = photos;
  for (const { children } of nodes.values()) {
    children.sort((a, b) =>
      a.name.localeCompare(b.name, "de", { numeric: true }),
    );
  }
  return root;
};

const isBelow = (path: string, folder: string) => path.startsWith(`${folder}/`);

/** How a folder shows with the chosen ones: ticked itself, included by one
 * above, partly by ones below, or not. */
export const folderState = (
  chosen: string[],
  path: string,
): "chosen" | "included" | "partial" | "none" => {
  if (chosen.includes(path)) return "chosen";
  if (chosen.some((folder) => isBelow(path, folder))) return "included";
  return chosen.some((folder) => isBelow(folder, path)) ? "partial" : "none";
};

/** Ticks or unticks a folder; ticking it covers the ticked ones below. */
export const toggleFolder = (chosen: string[], path: string) =>
  chosen.includes(path)
    ? chosen.filter((folder) => folder !== path)
    : [...chosen.filter((folder) => !isBelow(folder, path)), path];

/** The stored choice without folders that are gone; empty means all. */
export const existingFolders = (
  chosen: string[],
  folders: schemas.PhotoFolder[],
) => chosen.filter((path) => folders.some((folder) => folder.path === path));

/**
 * What an award queue entry offers for its act's Kürfotos on the info board;
 * `blocked`: only while the timeplan is at an award entry.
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
    this.stop();
    if (this.current && urls.includes(this.current)) {
      this.schedule();
      return;
    }
    if (!urls.length) {
      this.current = undefined;
      this.show(undefined);
      return;
    }
    void this.advance();
  }

  stop() {
    this.step++;
    clearTimeout(this.timer);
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
