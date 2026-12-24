/**
 * What an edit in the timeline means as commands. Pure: an intent is applied
 * to the timeplan as loaded right before sending, never to what is on screen.
 */
import type { schemas } from "./apiClient";
import type { Clip, Span } from "./timeline";
import { type ActsEntry, blockOf, dayKey, slotItem, slotStart } from "./utils";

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
  /** Puts an entry in front of another one, or at the end. */
  | { type: "move"; id: number; before: number | null }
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

/** A slot as `set_block_order` takes it back. */
const slotInput = (slot: Slot): SlotInput => {
  if ("Break" in slot) {
    const { id, label, duration_seconds } = slot.Break;
    return { Break: { id, label, duration_seconds } };
  }
  const rerun = slotStart(slot)?.rerun;
  if (rerun) {
    return { Rerun: { id: rerun } };
  }
  return "Act" in slot
    ? { Act: { act_id: slot.Act.id } }
    : {
        Finalist: {
          heat_id: slot.Finalist.heat_id,
          number: slot.Finalist.number,
        },
      };
};

/** Every field of an entry: `edit_timeplan_entry` overwrites them all. */
const entryBody = (entry: Entry): schemas.EditTimeplanEntryBody => ({
  id: entry.id,
  earliest_start_time: entry.earliest_start_time ?? null,
  category_id: entry.category_id ?? null,
  final_id: entry.final_id ?? null,
  label: entry.label ?? null,
  duration_seconds: entry.duration_seconds ?? null,
  kind: entry.kind,
  einfahrzeit_seconds: entry.einfahrzeit_seconds ?? null,
  show_photos: entry.show_photos,
  internal: entry.internal,
});

const itemOf = (data: Loaded, id: number) =>
  data.items.find((item) => item.id === id);

/** The entries as they move: blocks combined into another one go with it. */
export const movable = (data: Loaded) =>
  data.entries.filter(
    (e) => typeof blockOf(itemOf(data, e.id))?.merged_into !== "number",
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

/**
 * The entry at `index` leaves its place: if its day began with it, the next
 * one takes its earliest start over. Returns whether it did.
 */
const handOn = (entries: Entry[], index: number): Step[] => {
  const next = entries[index + 1];
  return opensDay(entries, index) && next && !next.earliest_start_time
    ? [
        {
          command: "editTimeplanEntry",
          body: {
            ...entryBody(next),
            earliest_start_time: entries[index].earliest_start_time ?? null,
          },
        },
      ]
    : [];
};

const move = (data: Loaded, id: number, before: number | null): Planned => {
  const entries = movable(data);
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
  if (from === to) {
    return { steps: [] };
  }
  const passed = entries.slice(Math.min(from, to), Math.max(from, to) + 1);
  if (passed.some((e) => fixed(data, e))) {
    return { refusal: FIXED };
  }
  const entry = entries[from];
  const handed = handOn(entries, from);
  let start = handed.length ? null : (entry.earliest_start_time ?? null);
  // The new first entry needs the earliest start the old one had.
  if (to === 0 && !start) {
    const first = handed.length && from === 0 ? entries[1] : entries[0];
    start = first.earliest_start_time ?? entries[0].earliest_start_time ?? null;
  }
  const steps: Step[] = [...handed];
  if (start !== (entry.earliest_start_time ?? null)) {
    steps.push({
      command: "editTimeplanEntry",
      body: { ...entryBody(entry), earliest_start_time: start },
    });
  }
  const command = to > from ? "moveTimeplanDown" : "moveTimeplanUp";
  for (let i = Math.abs(to - from); i > 0; i--) {
    steps.push({ command, body: { id } });
  }
  return { steps };
};

const blockWith = (data: Loaded, id: number): ActsEntry | undefined =>
  blockOf(itemOf(data, id));

/** The first position a slot may be put at: behind what has begun. */
const locked = (block: ActsEntry) => {
  const index = block.slots.findIndex((s) => slotItem(s).status === "Planned");
  return index < 0 ? block.slots.length : index;
};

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
  if (at < locked({ ...target, slots: rest })) {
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
    const next = others.find(later);
    const at = next ? next.start : others.at(-1)?.end;
    return at === undefined
      ? undefined
      : {
          intent: {
            type: "move",
            id: entryOf(source),
            before: next ? entryOf(next) : null,
          },
          at,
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

export const plan = (intent: Intent, data: Loaded): Planned => {
  switch (intent.type) {
    case "move":
      return move(data, intent.id, intent.before);
    case "move-slot":
      return moveSlot(data, intent);
    case "edit-break":
      return changeBreak(data, intent.block, intent.slot, {
        label: intent.label,
        duration_seconds: intent.seconds,
      });
    case "delete-break":
      return changeBreak(data, intent.block, intent.slot, null);
    case "add":
      return intent.after !== null &&
        !data.entries.some((e) => e.id === intent.after)
        ? { refusal: GONE }
        : {
            steps: [
              {
                command: "addTimeplanEntry",
                body: { ...intent.entry, after_id: intent.after },
              },
            ],
          };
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
      const entries = movable(data);
      const index = entries.findIndex((e) => e.id === entry.id);
      return {
        steps: [
          ...(index < 0 ? [] : handOn(entries, index)),
          { command: "deleteTimeplanEntry", body: { id: entry.id } },
        ],
      };
    }
  }
};
