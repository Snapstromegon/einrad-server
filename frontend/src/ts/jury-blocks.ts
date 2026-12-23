// Ride warnings (#385): where a linked judge rides relative to the block of
// a Durchgang. Pure helpers over the predicted timeplan, so the unit tests
// can import them without a DOM.
import type { schemas } from "./apiClient";
import { dayKey, formatTime } from "./utils";

type TimeplanItem = schemas.TimeplanItem;

/** A position in the plan: a start block or a custom entry. */
export interface PlanBlock {
  /** Index after dropping skipped and empty start blocks. */
  position: number;
  /** The local day of `start`, as the timeplan view groups by. */
  day: string;
  /** What people read: the block's description, or the custom entry's label. */
  title: string;
  isCustom: boolean;
  categoryIds: string[];
  /** The finals whose starts run in the block. */
  finalIds: string[];
  /** Ids of the `Act` slots of the block. */
  actIds: string[];
  /**
   * The acts and finalist slots in start order, each by the category whose
   * Vorlauf it is, or by the final it starts in.
   */
  starts: { id: string; final: boolean }[];
  start: string;
}

/**
 * The timeplan as positions. Empty start blocks (no act and no finalist
 * slot, e.g. of a skipped Vorlauf) are dropped, so their neighbours become
 * adjacent; custom entries stay and break adjacency.
 */
export const planBlocks = (items: TimeplanItem[]): PlanBlock[] => {
  const blocks: PlanBlock[] = [];
  for (const item of items) {
    const entry = item.timeplan_entry;
    const day = dayKey(item.planned_start);
    if ("Custom" in entry) {
      blocks.push({
        position: blocks.length,
        day,
        title: entry.Custom.label,
        isCustom: true,
        categoryIds: [],
        finalIds: [],
        actIds: [],
        starts: [],
        start: item.planned_start,
      });
      continue;
    }
    const block = entry.Acts;
    const slots = block.slots ?? [];
    if (!slots.some((slot) => "Act" in slot || "Finalist" in slot)) {
      continue;
    }
    // Where the starts are, not the block's home: several categories and
    // finals can interleave in one block. An act that starts directly in a
    // final counts for that.
    const starts = slots.flatMap((slot) => {
      if ("Finalist" in slot) {
        return [{ id: slot.Finalist.final_id, final: true }];
      }
      if ("Act" in slot) {
        const { final_id, category_id } = slot.Act;
        return [
          final_id
            ? { id: final_id, final: true }
            : { id: category_id, final: false },
        ];
      }
      return [];
    });
    const ids = (final: boolean) => [
      ...new Set(starts.filter((s) => s.final === final).map((s) => s.id)),
    ];
    blocks.push({
      position: blocks.length,
      day,
      title: block.description,
      isCustom: false,
      categoryIds: ids(false),
      finalIds: ids(true),
      starts,
      actIds: slots.flatMap((slot) => ("Act" in slot ? [slot.Act.id] : [])),
      start: item.planned_start,
    });
  }
  return blocks;
};

/** Same block is red, the directly previous or next one amber. */
export type RideLevel = "same" | "adjacent";

/**
 * How close a ride is to a Durchgang, both as positions: "same" for one
 * block, "adjacent" for neighbours on the same day, else null.
 */
export const rideLevel = (
  blocks: PlanBlock[],
  jury: number,
  ride: number,
): RideLevel | null => {
  if (jury === ride) {
    return "same";
  }
  const a = blocks[jury];
  const b = blocks[ride];
  return Math.abs(jury - ride) === 1 && a && b && a.day === b.day
    ? "adjacent"
    : null;
};

/** Structural subset of `schemas.Act`. */
export interface RideActs {
  id: string;
  category_id?: string | null;
  participants: { id: string; is_replacement: boolean }[];
}

export interface RideBlock {
  position: number;
  /** Only ever a replacement in this block. */
  replacement: boolean;
}

/** What decides who may ride in a final's block. */
export interface FinalInfo {
  id: string;
  /** The categories of the heats feeding the final. */
  categoryIds: string[];
  /** Acts placed in any slot, published or not. */
  placedActIds: string[];
  /** Every slot of a non-skipped heat has an act. */
  allSlotsFilled: boolean;
}

/**
 * The finals' rider-relevant data. A final's id is its jury unit's id; slots
 * of a skipped heat can never be filled and don't count for "all filled".
 */
export const finalInfos = (
  finals: {
    id: string;
    slots: { heat_id: string; act_id?: string | null }[];
  }[],
  units: {
    id: string;
    skipped?: boolean;
    sessions?: { categories: { id: string }[] }[];
  }[],
): FinalInfo[] =>
  finals.map((final) => {
    const unit = units.find((u) => u.id === final.id);
    const skipped = new Set(units.filter((u) => u.skipped).map((u) => u.id));
    return {
      id: final.id,
      categoryIds: [
        ...new Set(
          (unit?.sessions ?? []).flatMap((s) => s.categories.map((c) => c.id)),
        ),
      ],
      placedActIds: final.slots.flatMap((s) => (s.act_id ? [s.act_id] : [])),
      allSlotsFilled: final.slots
        .filter((s) => !skipped.has(s.heat_id))
        .every((s) => !!s.act_id),
    };
  });

/**
 * The positions each rider rides in (members and replacements of an act),
 * built once per render. In a final's block also the riders of placed acts,
 * and, while a slot is open, of acts that could still qualify.
 */
export const rideIndex = (
  blocks: PlanBlock[],
  acts: RideActs[],
  finals: FinalInfo[],
): Map<string, RideBlock[]> => {
  const index = new Map<string, RideBlock[]>();
  const add = (riderId: string, position: number, replacement: boolean) => {
    const list = index.get(riderId) ?? [];
    const own = list.find((b) => b.position === position);
    if (own) {
      own.replacement = own.replacement && replacement;
    } else {
      list.push({ position, replacement });
    }
    index.set(riderId, list);
  };
  for (const block of blocks) {
    const running = finals.filter((f) => block.finalIds.includes(f.id));
    for (const act of acts) {
      const rides =
        block.actIds.includes(act.id) ||
        running.some(
          (final) =>
            final.placedActIds.includes(act.id) ||
            (!final.allSlotsFilled &&
              !!act.category_id &&
              final.categoryIds.includes(act.category_id)),
        );
      if (!rides) {
        continue;
      }
      for (const p of act.participants) {
        add(p.id, block.position, p.is_replacement);
      }
    }
  }
  for (const list of index.values()) {
    list.sort((a, b) => a.position - b.position);
  }
  return index;
};

/** The blocks with an act of a heat's categories, or with a final's starts. */
const sessionBlocks = (
  unit: { id: string; kind: "heat" | "final" },
  session: { categories: { id: string }[] },
  blocks: PlanBlock[],
) => {
  const ids = new Set(session.categories.map((c) => c.id));
  return blocks.filter((b) =>
    unit.kind === "final"
      ? b.finalIds.includes(unit.id)
      : b.categoryIds.some((id) => ids.has(id)),
  );
};

/**
 * The block position of a Durchgang, as a list of none or one: the first of
 * its blocks, like the jury plan.
 */
export const sessionPositions = (
  unit: { id: string; kind: "heat" | "final" },
  session: { categories: { id: string }[] },
  blocks: PlanBlock[],
): number[] =>
  sessionBlocks(unit, session, blocks)
    .slice(0, 1)
    .map((b) => b.position);

export interface RideConflict {
  level: RideLevel;
  blockTitle: string;
  blockStart: string;
  replacement: boolean;
  /** Position of the block the rider rides in. */
  position: number;
  text: string;
}

/**
 * The strongest conflict of a rider with a Durchgang at `positions`: same
 * beats adjacent, a real ride beats a replacement ride, then the earliest.
 */
export const rideConflict = (
  index: Map<string, RideBlock[]>,
  riderId: string | null | undefined,
  positions: number[],
  blocks: PlanBlock[],
): RideConflict | null => {
  if (!riderId) {
    return null;
  }
  let best: { level: RideLevel; ride: RideBlock } | null = null;
  const rank = (level: RideLevel, ride: RideBlock) =>
    (level === "same" ? 0 : 2) + (ride.replacement ? 1 : 0);
  for (const ride of index.get(riderId) ?? []) {
    for (const jury of positions) {
      const level = rideLevel(blocks, jury, ride.position);
      if (!level) {
        continue;
      }
      if (
        !best ||
        rank(level, ride) < rank(best.level, best.ride) ||
        (rank(level, ride) === rank(best.level, best.ride) &&
          ride.position < best.ride.position)
      ) {
        best = { level, ride };
      }
    }
  }
  if (!best) {
    return null;
  }
  const block = blocks[best.ride.position];
  return {
    level: best.level,
    blockTitle: block.title,
    blockStart: block.start,
    replacement: best.ride.replacement,
    position: best.ride.position,
    text: `fährt in ${block.title} (${formatTime(block.start)})${
      best.ride.replacement ? " als Ersatzfahrer" : ""
    }`,
  };
};

/**
 * The conflicts of the linked judges with a Durchgang, by judge id. In a
 * double jury pass all sessions of the link: its judges sit through all.
 */
export const judgeConflicts = (
  judges: { id: string; rider_id?: string | null }[],
  sessions: {
    unit: { id: string; kind: "heat" | "final" };
    session: { categories: { id: string }[] };
  }[],
  index: Map<string, RideBlock[]>,
  blocks: PlanBlock[],
): Map<string, RideConflict> => {
  // A link's judges sit through all of its blocks, not only the first ones.
  const positions = sessions.flatMap(({ unit, session }) =>
    sessions.length > 1
      ? sessionBlocks(unit, session, blocks).map((b) => b.position)
      : sessionPositions(unit, session, blocks),
  );
  const result = new Map<string, RideConflict>();
  for (const judge of judges) {
    const conflict = rideConflict(index, judge.rider_id, positions, blocks);
    if (conflict) {
      result.set(judge.id, conflict);
    }
  }
  return result;
};
