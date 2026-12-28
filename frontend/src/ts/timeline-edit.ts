/**
 * What an edit in the timeline means as commands. Pure: an intent is applied
 * to the timeplan as loaded right before sending, never to what is on screen.
 */
import type { schemas } from "./apiClient";
import type { Clip, Span } from "./timeline";
import {
  type ActsEntry,
  blockOf,
  dayKey,
  lockedCount,
  slotInput,
  slotItem,
  slotStart,
} from "./utils";

const HOUR = 3_600_000;

type Entry = schemas.TimeplanListEntry;
type Slot = schemas.TimeplanSlot;
type SlotInput = schemas.BlockSlotInput;

/** `list_timeplan` and `predict_timeplan`, loaded together. */
export interface Loaded {
  entries: Entry[];
  items: schemas.TimeplanItem[];
}

/** The fields of an entry the timeline changes. */
export interface Changes {
  label?: string | null;
  duration_seconds?: number | null;
  internal?: boolean;
}

export type NewEntry = Omit<schemas.AddTimeplanEntryBody, "after_id">;

export type Intent =
  /**
   * Puts an entry in front of another one, or at the end. In front of a day's
   * first entry it goes to the end of the day before, unless it `opens` that
   * day.
   */
  | { type: "move"; id: number; before: number | null; opens?: boolean }
  | { type: "add"; after: number | null; entry: NewEntry }
  | { type: "edit"; id: number; changes: Changes }
  /** `null`: the block takes its home's warm-up again. */
  | { type: "warmup"; id: number; seconds: number | null }
  | { type: "delete"; id: number }
  /** Puts a start or break in front of one of block `to`, or at its end. */
  | {
      type: "move-slot";
      from: number;
      slot: string;
      to: number;
      before: string | null;
    }
  | {
      type: "edit-break";
      block: number;
      slot: string;
      label: string;
      seconds: number;
    }
  | { type: "delete-break"; block: number; slot: string };

export type Step =
  | { command: "addTimeplanEntry"; body: schemas.AddTimeplanEntryBody }
  | { command: "editTimeplanEntry"; body: schemas.EditTimeplanEntryBody }
  | { command: "deleteTimeplanEntry"; body: { id: number } }
  | { command: "moveTimeplanUp"; body: { id: number } }
  | { command: "moveTimeplanDown"; body: { id: number } }
  | { command: "setBlockWarmup"; body: schemas.SetBlockWarmupBody }
  | { command: "setBlockOrder"; body: schemas.SetBlockOrderBody };

/** The commands to send in order, or why the edit isn't possible. */
export type Planned = { steps: Step[] } | { refusal: string };

const GONE = "Der Eintrag ist nicht mehr da.";
const FIXED = "Begonnenes bleibt, wo es ist.";

/** The id of a slot's item in `timeplan_flow`. */
export const flowId = (slot: Slot) => {
  if ("Break" in slot) {
    return `break:${slot.Break.id}`;
  }
  const rerun = slotStart(slot)?.rerun;
  if (rerun) {
    return `rerun:${rerun}`;
  }
  return "Act" in slot
    ? `act:${slot.Act.id}`
    : `finalist:${slot.Finalist.heat_id}:${slot.Finalist.number}`;
};

/**
 * Every field of an entry `edit_timeplan_entry` overwrites; left out, the info
 * board state stays.
 */
const entryBody = (entry: Entry): schemas.EditTimeplanEntryBody => ({
  id: entry.id,
  earliest_start_time: entry.earliest_start_time ?? null,
  category_id: entry.category_id ?? null,
  final_id: entry.final_id ?? null,
  label: entry.label ?? null,
  duration_seconds: entry.duration_seconds ?? null,
  kind: entry.kind,
  einfahrzeit_seconds: entry.einfahrzeit_seconds ?? null,
  internal: entry.internal,
});

const itemOf = (data: Loaded, id: number) =>
  data.items.find((item) => item.id === id);

/** The entries as they move: blocks combined into another one go with it. */
export const movable = (
  entries: Entry[],
  blocks: { id: number; merged_into?: number | null }[],
) => {
  const merged = new Set(
    blocks.filter((b) => typeof b.merged_into === "number").map((b) => b.id),
  );
  return entries.filter((e) => !merged.has(e.id));
};

/** The block an entry is combined into. */
const mergedInto = (data: Loaded, entry: Entry | undefined) =>
  entry && blockOf(itemOf(data, entry.id))?.merged_into;

const movableOf = (data: Loaded) =>
  movable(
    data.entries,
    data.entries.map((e) => ({ id: e.id, merged_into: mergedInto(data, e) })),
  );

const fixed = (data: Loaded, entry: Entry) =>
  !!entry.started_at ||
  (itemOf(data, entry.id)?.status ?? "Planned") !== "Planned";

/** Whether the entry's earliest start is the one its day begins with. */
const opensDay = (entries: Entry[], index: number) => {
  const start = entries[index]?.earliest_start_time;
  return (
    !!start &&
    !entries
      .slice(0, index)
      .some(
        (e) =>
          e.earliest_start_time &&
          dayKey(e.earliest_start_time) === dayKey(start),
      )
  );
};

/** The earliest start that holds for what follows `entries`. */
const startAfter = (entries: Entry[]) =>
  entries.findLast((e) => e.earliest_start_time)?.earliest_start_time ?? null;

/**
 * The earliest start the moved entry has at its new place, behind `ahead`:
 * the day's if it opens one, else its own only on the same day.
 */
const movedStart = (
  entry: Entry,
  ahead: Entry[],
  behind: Entry | undefined,
  opens: boolean,
) => {
  const own = entry.earliest_start_time ?? null;
  if (opens && behind?.earliest_start_time) {
    return behind.earliest_start_time;
  }
  if (!ahead.length) {
    // The first entry needs a start, or nothing has a time; a later one than
    // the first had would shift the whole event.
    const starts = [own, behind?.earliest_start_time].filter((s) => s != null);
    return starts.sort((a, b) => Date.parse(a) - Date.parse(b))[0] ?? null;
  }
  const day = startAfter(ahead);
  return own && day && dayKey(new Date(own)) === dayKey(new Date(day))
    ? own
    : null;
};

const move = (
  data: Loaded,
  { id, before, opens }: Intent & { type: "move" },
): Planned => {
  const entries = movableOf(data);
  const from = entries.findIndex((e) => e.id === id);
  let to =
    before === null
      ? entries.length - 1
      : entries.findIndex((e) => e.id === before);
  if (from < 0 || to < 0) {
    return { refusal: GONE };
  }
  if (before !== null && from < to) {
    to--;
  }
  const passed = entries.slice(Math.min(from, to), Math.max(from, to) + 1);
  if (from !== to && passed.some((e) => fixed(data, e))) {
    return { refusal: FIXED };
  }
  const entry = entries[from];
  // Its day's start stays where it was: the next one takes it over.
  const next = entries[from + 1];
  const handed =
    opensDay(entries, from) && next && !next.earliest_start_time
      ? { ...next, earliest_start_time: entry.earliest_start_time }
      : undefined;
  const rest = entries
    .filter((e) => e !== entry)
    .map((e) => (e.id === handed?.id ? handed : e));
  const behind = rest[to];
  const newDay =
    !!opens &&
    opensDay(
      entries,
      entries.findIndex((e) => e.id === behind?.id),
    );
  // Staying in place, a day's first entry only leaves it when asked to.
  if (from === to && !newDay && opensDay(entries, from)) {
    return { steps: [] };
  }
  const own = entry.earliest_start_time ?? null;
  // A start handed on is no longer the entry's own.
  const start = movedStart(
    handed ? { ...entry, earliest_start_time: null } : entry,
    rest.slice(0, to),
    behind,
    newDay,
  );
  if (from === to && start === own) {
    return { steps: [] };
  }
  if (fixed(data, entry)) {
    return { refusal: FIXED };
  }
  const down = to > from;
  const moves: Step[] = Array.from({ length: Math.abs(to - from) }, () => ({
    command: down ? "moveTimeplanDown" : "moveTimeplanUp",
    body: { id },
  }));
  const handOver: Step[] = handed
    ? [{ command: "editTimeplanEntry", body: entryBody(handed) }]
    : [];
  const restart: Step[] =
    start === own
      ? []
      : [
          {
            command: "editTimeplanEntry",
            body: { ...entryBody(entry), earliest_start_time: start },
          },
        ];
  // Each command stands on its own, so no step may leave a later day's start in
  // an earlier day, or the first entry without one: going down the entry takes
  // its new start after the moves, going up before them.
  return {
    steps: [
      ...handOver,
      ...(down ? [...moves, ...restart] : [...restart, ...moves]),
    ],
  };
};

const blockWith = (data: Loaded, id: number): ActsEntry | undefined =>
  blockOf(itemOf(data, id));

const order = (timeplan_id: number, slots: SlotInput[]): Planned => ({
  steps: [{ command: "setBlockOrder", body: { timeplan_id, slots } }],
});

const moveSlot = (
  data: Loaded,
  { from, slot, to, before }: Intent & { type: "move-slot" },
): Planned => {
  const source = blockWith(data, from);
  const target = blockWith(data, to);
  const moved = source?.slots.find((s) => flowId(s) === slot);
  if (!source || !target || !moved) {
    return { refusal: "Der Start ist nicht mehr da." };
  }
  if (slotItem(moved).status !== "Planned") {
    return { refusal: FIXED };
  }
  if ("Break" in moved && from !== to) {
    return { refusal: "Pausen bleiben in ihrem Block." };
  }
  if (itemOf(data, to)?.status === "Ended") {
    return { refusal: "Der Block ist schon vorbei." };
  }
  if (before === slot) {
    return { steps: [] };
  }
  const rest = target.slots.filter((s) => flowId(s) !== slot);
  const at =
    before === null ? rest.length : rest.findIndex((s) => flowId(s) === before);
  if (at < 0) {
    return { refusal: "Das Ziel ist nicht mehr da." };
  }
  if (at < lockedCount({ ...target, slots: rest })) {
    return { refusal: FIXED };
  }
  if (from === to && target.slots.indexOf(moved) === at) {
    return { steps: [] };
  }
  const slots = rest.map(slotInput);
  slots.splice(at, 0, slotInput(moved));
  return order(to, slots);
};

const changeBreak = (
  data: Loaded,
  id: number,
  slot: string,
  change: { label: string; duration_seconds: number } | null,
): Planned => {
  const block = blockWith(data, id);
  const found = block?.slots.find((s) => flowId(s) === slot);
  if (!block || !found || !("Break" in found)) {
    return { refusal: "Die Pause ist nicht mehr da." };
  }
  if (found.Break.status !== "Planned") {
    return { refusal: FIXED };
  }
  return order(
    id,
    block.slots.flatMap((s) => {
      if (s !== found) {
        return [slotInput(s)];
      }
      return change ? [{ Break: { id: found.Break.id, ...change } }] : [];
    }),
  );
};

/** What is dragged: a whole entry, or one of a block's starts and breaks. */
export interface Dragged {
  clip: string;
  part?: string;
}

/** The timeplan entry a clip stands for. */
export const entryOf = (clip: { key: string }) =>
  Number(clip.key.split(":")[1]);

/**
 * Where a drop at `time` lands: in front of the first thing whose middle is
 * later. `at` is where to show it. `undefined` where nothing can be dropped.
 */
export const dropAt = (
  clips: Clip[],
  dragged: Dragged,
  time: number,
): { intent: Intent; at: number } | undefined => {
  const source = clips.find((c) => c.key === dragged.clip);
  if (!source) {
    return undefined;
  }
  const later = (span: Span) => (span.start + span.end) / 2 > time;
  if (dragged.part === undefined) {
    const others = clips.filter((c) => c !== source);
    const index = others.findIndex(later);
    const next = others[index];
    const previous = index < 0 ? others.at(-1) : others[index - 1];
    if (!next && !previous) {
      return undefined;
    }
    // Whether the pointer is in the next one's part of the axis, which starts
    // at its full hour, behind what comes before. Not by the date: a day may
    // run past midnight.
    const opens =
      !!next &&
      time >= Math.max(previous?.end ?? 0, next.start - (next.start % HOUR));
    return {
      intent: {
        type: "move",
        id: entryOf(source),
        before: next ? entryOf(next) : null,
        opens,
      },
      at: opens ? next.start : (previous?.end ?? next?.start ?? 0),
    };
  }
  const target = clips.find(
    (c) => c.kind === "block" && time >= c.start && time < c.end,
  );
  if (!target) {
    return undefined;
  }
  const others = target.parts.filter(
    (p) => p.item.id !== dragged.part && p.item.kind !== "warm_up",
  );
  const next = others.find(later);
  return {
    intent: {
      type: "move-slot",
      from: entryOf(source),
      slot: dragged.part,
      to: entryOf(target),
      before: next?.item.id ?? null,
    },
    at: next ? next.start : (others.at(-1)?.end ?? target.end),
  };
};

const add = (intent: Intent & { type: "add" }): Planned => ({
  steps: [
    {
      command: "addTimeplanEntry",
      body: { ...intent.entry, after_id: intent.after },
    },
  ],
});

const remove = (data: Loaded, entry: Entry): Planned => {
  // Blocks combined into it show again once it is gone.
  const staying = data.entries.filter((e) => {
    const into = mergedInto(data, e);
    return typeof into !== "number" || into === entry.id;
  });
  const index = staying.indexOf(entry);
  let first = index;
  while (first > 0 && mergedInto(data, staying[first - 1]) === entry.id) {
    first--;
  }
  // If its day began with it, the first of its partners in front of it takes
  // the start over, else whatever follows.
  const heir = staying[first < index ? first : index + 1];
  const handOn: Step[] =
    opensDay(staying, index) && heir && !heir.earliest_start_time
      ? [
          {
            command: "editTimeplanEntry",
            body: {
              ...entryBody(heir),
              earliest_start_time: entry.earliest_start_time ?? null,
            },
          },
        ]
      : [];
  return {
    steps: [
      ...handOn,
      { command: "deleteTimeplanEntry", body: { id: entry.id } },
    ],
  };
};

export const plan = (intent: Intent, data: Loaded): Planned => {
  switch (intent.type) {
    case "move":
      return move(data, intent);
    case "move-slot":
      return moveSlot(data, intent);
    case "edit-break":
      return changeBreak(data, intent.block, intent.slot, {
        label: intent.label,
        duration_seconds: intent.seconds,
      });
    case "delete-break":
      return changeBreak(data, intent.block, intent.slot, null);
    case "add": {
      if (intent.after === null) {
        return add(intent);
      }
      const entries = movableOf(data);
      const index = entries.findIndex((e) => e.id === intent.after);
      if (index < 0) {
        return { refusal: GONE };
      }
      return entries.slice(index + 1).some((e) => fixed(data, e))
        ? { refusal: "Dahinter hat schon etwas begonnen." }
        : add(intent);
    }
    default: {
      const entry = data.entries.find((e) => e.id === intent.id);
      if (!entry) {
        return { refusal: GONE };
      }
      if (intent.type === "edit") {
        return {
          steps: [
            {
              command: "editTimeplanEntry",
              body: { ...entryBody(entry), ...intent.changes },
            },
          ],
        };
      }
      if (intent.type === "warmup") {
        return {
          steps: [
            {
              command: "setBlockWarmup",
              body: {
                timeplan_id: entry.id,
                einfahrzeit_seconds: intent.seconds,
              },
            },
          ],
        };
      }
      if (fixed(data, entry)) {
        return { refusal: FIXED };
      }
      return remove(data, entry);
    }
  }
};
