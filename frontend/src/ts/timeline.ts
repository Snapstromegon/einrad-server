// Layout of the timeline view: what the flat timeplan (`timeplan_flow`) looks
// like on a time axis. No DOM; times are epoch milliseconds, axis positions
// minutes.
import type { schemas } from "./apiClient";

type Flow = schemas.TimeplanFlow;
type FlowItem = schemas.FlowItem;
type FlowBlock = schemas.FlowBlock;

/** The colour of a clip; "none" for entries and mixed or unknown blocks. */
export type Discipline = "male" | "female" | "pair" | "group" | "none";

export const disciplineNames: Record<Discipline, string> = {
  male: "Einzel männlich",
  female: "Einzel weiblich",
  pair: "Paare",
  group: "Gruppen",
  none: "Sonstiges",
};

/** Of a category or a final. */
export const disciplineOf = (
  of: { act_type: schemas.ActType; is_single_male: boolean } | undefined,
): Discipline => {
  if (!of) {
    return "none";
  }
  if (of.act_type === "single") {
    return of.is_single_male ? "male" : "female";
  }
  return of.act_type === "pair" ? "pair" : "group";
};

export type Status = "planned" | "running" | "ended";

const status = (value: schemas.TimeplanItemStatus): Status =>
  value === "Ended" ? "ended" : value === "Started" ? "running" : "planned";

export interface Span {
  start: number;
  end: number;
}

/** A warm-up, start or break inside a clip. */
export interface Part extends Span {
  item: FlowItem;
  status: Status;
  discipline: Discipline;
  /** Where the judging shown ends: the next part may cut it short. */
  shownEnd: number;
  /** The row of its jury in a clip with `rows`; without one it spans all. */
  row?: number;
}

/** What shows as one thing on the timeline: a start block or an entry. */
export interface Clip extends Span {
  key: string;
  /** The timeplan entry. */
  id: number;
  kind: "block" | "entry";
  /** Start blocks only. */
  block?: FlowBlock;
  title: string;
  discipline: Discipline;
  status: Status;
  internal: boolean;
  /** When it was planned to run. */
  planned: Span;
  parts: Part[];
  /** One per jury where juries alternate, otherwise 1. */
  rows: number;
}

const time = (value: string) => new Date(value).getTime();

/**
 * Gives each jury of a block its own row if one starts while another still
 * judges. Returns the number of rows.
 */
const setRows = (
  parts: Part[],
  heatOf: (categoryId: string) => string | null | undefined,
) => {
  // As the prediction tells juries apart (`act_jury`): a final has its own.
  const juryOf = ({ item }: Part) =>
    item.final_id ??
    (item.category_id ? (heatOf(item.category_id) ?? item.category_id) : null);
  const juries = parts.map(juryOf);
  const alternate = parts.some((part, i) => {
    const next = parts[i + 1];
    return (
      next &&
      next.start < part.shownEnd &&
      juries[i] &&
      juries[i + 1] &&
      juries[i] !== juries[i + 1]
    );
  });
  if (!alternate) {
    return 1;
  }
  const rows = [...new Set(juries.filter((jury) => jury !== null))];
  parts.forEach((part, i) => {
    const jury = juries[i];
    part.row = jury === null ? undefined : rows.indexOf(jury);
  });
  return rows.length;
};

const spanOf = (start: string, end: string): Span => ({
  start: time(start),
  end: Math.max(time(start), time(end)),
});

/**
 * The clips of a stream, in start order. Start blocks without anything to run
 * ("empty", "skipped") show as clips of no length; merged ones don't show.
 * What runs longer than planned reaches to `now`.
 */
export const clips = (
  flow: Flow,
  disciplineByHome: (
    categoryId: string | null | undefined,
    finalId: string | null | undefined,
  ) => Discipline,
  now: number,
  heatOf: (categoryId: string) => string | null | undefined,
): Clip[] => {
  const predicted = (item: FlowItem) => {
    const span = spanOf(item.predicted_start, item.predicted_end);
    return item.status === "Started"
      ? { ...span, end: Math.max(span.end, now) }
      : span;
  };
  const items = flow.streams.find((s) => s.main)?.items ?? [];
  const entries: Clip[] = items
    .filter((i) => i.kind === "entry")
    .map((item) => {
      const span = predicted(item);
      return {
        key: item.id,
        id: item.block_id,
        kind: "entry",
        title: item.label ?? "",
        discipline: "none",
        status: status(item.status),
        internal: item.internal,
        planned: spanOf(item.planned_start, item.planned_end),
        ...span,
        parts: [],
        rows: 1,
      };
    });

  const blockClips: Clip[] = flow.blocks
    .filter((b) => typeof b.merged_into !== "number")
    .map((block) => {
      const list = items.filter(
        (i) => i.kind !== "entry" && i.block_id === block.id,
      );
      const parts: Part[] = list.map((item) => {
        const span = predicted(item);
        const judged = item.judged_until ? time(item.judged_until) : span.end;
        return {
          item,
          status: status(item.status),
          discipline:
            item.kind === "break"
              ? "none"
              : disciplineByHome(
                  item.kind === "finalist" || item.final_id
                    ? null
                    : item.category_id,
                  item.final_id ??
                    (item.kind === "warm_up" ? block.final_id : null),
                ),
          ...span,
          shownEnd: Math.max(span.end, judged),
        };
      });
      const rows = setRows(parts, heatOf);
      parts.forEach((part, index) => {
        const next = parts
          .slice(index + 1)
          .find(
            ({ row }) =>
              row === undefined || part.row === undefined || row === part.row,
          )?.start;
        if (next !== undefined) {
          part.shownEnd = Math.max(part.end, Math.min(part.shownEnd, next));
        }
      });
      const discipline = disciplineByHome(block.category_id, block.final_id);
      for (const part of parts) {
        if (part.item.kind === "warm_up") {
          part.discipline =
            discipline !== "none"
              ? discipline
              : (parts.find((p) => p.item.act_id)?.discipline ?? "none");
        }
      }
      const running = status(block.status) === "running";
      const ended = block.ended_at ? time(block.ended_at) : undefined;
      if (ended !== undefined) {
        for (const part of parts) {
          part.shownEnd = Math.max(part.end, Math.min(part.shownEnd, ended));
        }
      }
      const start = time(block.predicted_start);
      // A block without anything to run has no length.
      const end = parts.length
        ? (ended ??
          Math.max(
            start,
            running ? now : start,
            ...parts.map((p) => p.shownEnd),
          ))
        : start;
      return {
        key: `block:${block.id}`,
        id: block.id,
        kind: "block",
        block,
        title: block.name,
        discipline,
        status: status(block.status),
        internal: false,
        start,
        end,
        planned: spanOf(block.planned_start, block.planned_end),
        parts,
        rows,
      };
    });
  return [...entries, ...blockClips].sort(
    (a, b) => a.start - b.start || a.id - b.id,
  );
};

const HOUR = 3_600_000;
const MINUTE = 60_000;
/** Minutes of room between two days, where the night is cut out. */
export const NIGHT = 30;

/**
 * The time axis: the days next to each other, nights cut out. `offset` is the
 * minute on the axis a segment starts at.
 */
export interface Axis {
  days: (Span & { key: string; offset: number })[];
  /** In minutes. */
  length: number;
}

/** An axis over the clips, each day from its full hour to its full hour. */
export const axis = (
  list: Span[],
  dayOf: (time: number) => string,
  now?: number,
): Axis => {
  const days = new Map<string, Span>();
  for (const clip of list) {
    const key = dayOf(clip.start);
    const day = days.get(key) ?? { start: clip.start, end: clip.end };
    day.start = Math.min(day.start, clip.start);
    day.end = Math.max(day.end, clip.end);
    days.set(key, day);
  }
  // Today's axis reaches to now, so the now line shows.
  const today = now === undefined ? undefined : days.get(dayOf(now));
  if (today && now !== undefined) {
    today.start = Math.min(today.start, now);
    today.end = Math.max(today.end, now);
  }
  const result: Axis["days"] = [];
  let offset = 0;
  for (const [key, day] of [...days].sort((a, b) => a[1].start - b[1].start)) {
    const previous = result.at(-1);
    // What ran past midnight keeps its room: the next day starts behind it.
    const start = Math.max(
      Math.floor(day.start / HOUR) * HOUR,
      previous?.end ?? 0,
    );
    const end = Math.max(start + HOUR, Math.ceil(day.end / HOUR) * HOUR);
    if (previous) {
      offset += (previous.end - previous.start) / MINUTE;
      offset += start > previous.end ? NIGHT : 0;
    }
    result.push({ key, start, end, offset });
  }
  const last = result.at(-1);
  return {
    days: result,
    length: last ? last.offset + (last.end - last.start) / MINUTE : 0,
  };
};

/** The minute of a time on the axis; times in a night sit at its day's end. */
export const minuteOf = (on: Axis, time: number) => {
  const day = on.days.findLast((d) => time >= d.start) ?? on.days[0];
  if (!day) {
    return 0;
  }
  return (
    day.offset +
    (Math.min(Math.max(time, day.start), day.end) - day.start) / MINUTE
  );
};

/** The time at a minute of the axis. */
export const timeAt = (on: Axis, minute: number) => {
  const day = on.days.findLast((d) => minute >= d.offset) ?? on.days[0];
  if (!day) {
    return 0;
  }
  return Math.min(
    day.end,
    day.start + Math.max(0, minute - day.offset) * MINUTE,
  );
};

export const STEPS = [5, 10, 15, 30, 60, 120, 240];

/** The distance of the axis' labels in minutes, at `zoom` pixels per minute. */
export const tickStep = (zoom: number, room: number) =>
  STEPS.find((step) => step * zoom >= room) ?? 480;

export type Level = "event" | "day" | "categories" | "acts";

export const levelNames: Record<Level, string> = {
  event: "Event",
  day: "Tag",
  categories: "Kategorien",
  acts: "Küren",
};

/** Pixels per minute of the two detailed levels. */
export const levelZoom = (level: "categories" | "acts", vertical: boolean) =>
  level === "categories" ? (vertical ? 4 : 6) : vertical ? 12 : 20;

export const MAX_ZOOM = 30;

export const clampZoom = (zoom: number, fit: number) =>
  Math.min(MAX_ZOOM, Math.max(Math.min(fit, MAX_ZOOM), zoom));

/** The level a zoom looks like; `whole` while all days show. */
export const levelOf = (
  zoom: number,
  vertical: boolean,
  whole: boolean,
): Level =>
  zoom >= levelZoom("acts", vertical) * 0.7
    ? "acts"
    : zoom >= levelZoom("categories", vertical) * 0.7
      ? "categories"
      : whole
        ? "event"
        : "day";

/**
 * The scroll position that keeps what is under the pointer in place when
 * the zoom changes; `pointer` is measured from the scroller's edge.
 */
export const scrollAfterZoom = (
  scroll: number,
  pointer: number,
  from: number,
  to: number,
) => Math.max(0, ((scroll + pointer) / from) * to - pointer);

/** "+12 min", "−3 min" or "" below a minute. */
export const lateness = (predicted: number, planned: number) => {
  const minutes = Math.round((predicted - planned) / MINUTE);
  return minutes ? `${minutes > 0 ? "+" : "−"}${Math.abs(minutes)} min` : "";
};

/**
 * Groups what would cover each other: everything starting less than `gap`
 * after a group's first, at the positions `at` gives. In start order.
 */
export const cluster = <T extends { start: number }>(
  items: T[],
  at: (start: number) => number,
  gap: number,
) =>
  items.reduce<T[][]>((groups, item) => {
    const group = groups.at(-1);
    if (group && at(item.start) - at(group[0].start) < gap) {
      group.push(item);
    } else {
      groups.push([item]);
    }
    return groups;
  }, []);

/**
 * What the inspector shows of the selection, the new entry's form or an empty
 * timeplan; `undefined` if it isn't there.
 */
export const inspected = (
  clips: Clip[],
  selected: { clip: string; part?: string } | undefined,
  adding: boolean,
) => {
  const found = clips.find((c) => c.key === selected?.clip);
  const piece = found?.parts.find((p) => p.item.id === selected?.part);
  // A part that is gone closes the panel: it must not turn into its block.
  const clip = selected?.part && !piece ? undefined : found;
  return clip || adding || !clips.length ? { clip, piece } : undefined;
};
