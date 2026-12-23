// Double jury (Doppeljury, ADR 0027): sessions that share one table and one
// set of seat numbers. Pure helpers, so the unit tests can import them
// without a DOM.
import type { schemas } from "./apiClient";
import { neededFor, overrideValue, sessionLabel, TASKS } from "./jury";
import type { PlanBlock } from "./jury-blocks";

type Task = (typeof TASKS)[number];

interface LinkSession {
  id: string;
  categories: { id: string; name: string }[];
  needed_technical: number;
  needed_performance: number;
  needed_dismounts: number;
  day?: string | null;
  double_jury?: schemas.SessionDoubleJury | null;
}

interface LinkUnit {
  name: string;
  day?: string | null;
  sessions?: LinkSession[];
}

export interface Member<U extends LinkUnit = LinkUnit> {
  unit: U;
  session: NonNullable<U["sessions"]>[number];
}

const allSessions = <U extends LinkUnit>(units: U[]): Member<U>[] =>
  units.flatMap((unit) =>
    (unit.sessions ?? []).map((session) => ({ unit, session })),
  );

export const linkMembers = <U extends LinkUnit>(units: U[], id: string) =>
  allSessions(units)
    .filter((m) => m.session.double_jury?.id === id)
    .sort(
      (a, b) =>
        a.session.double_jury!.position - b.session.double_jury!.position,
    );

/** What a session of a link is called: its label, or the unsplit unit's name. */
export const memberName = ({ unit, session }: Member) =>
  sessionLabel(unit, session) || unit.name;

/** The names of a link's sessions, in seat order. */
export const linkNames = (units: LinkUnit[], id: string) =>
  linkMembers(units, id).map(memberName);

/**
 * What's wrong with the double juries (#479): sessions of two units whose
 * starts alternate (within one block, a start of one lies between two of the
 * other) without being linked, and links whose sessions moved to different
 * days. A final counts as a whole, as its finalist slots name no session.
 */
export const linkWarnings = (
  units: (LinkUnit & {
    id: string;
    kind: "heat" | "final";
    skipped: boolean;
  })[],
  blocks: Pick<PlanBlock, "title" | "starts">[],
) => {
  const judged = units.filter((unit) => !unit.skipped);
  const sides = judged.flatMap((unit) =>
    unit.kind === "final"
      ? [
          {
            unit,
            name: unit.name,
            sessions: unit.sessions ?? [],
            has: (start: PlanBlock["starts"][number]) =>
              start.final && start.id === unit.id,
          },
        ]
      : (unit.sessions ?? []).map((session) => ({
          unit,
          name: memberName({ unit, session }),
          sessions: [session],
          has: (start: PlanBlock["starts"][number]) =>
            !start.final && session.categories.some((c) => c.id === start.id),
        })),
  );
  const lines: string[] = [];
  sides.forEach((a, i) => {
    const links = new Set(
      a.sessions.flatMap((s) => (s.double_jury ? [s.double_jury.id] : [])),
    );
    for (const b of sides.slice(i + 1)) {
      if (
        a.unit === b.unit ||
        b.sessions.some((s) => s.double_jury && links.has(s.double_jury.id))
      ) {
        continue;
      }
      const found = blocks.find((block) => {
        const order = block.starts.flatMap((start) =>
          a.has(start) ? [a] : b.has(start) ? [b] : [],
        );
        return order.filter((side, n) => n && side !== order[n - 1]).length > 1;
      });
      if (found) {
        lines.push(
          `${a.name} und ${b.name} wechseln sich in ${found.title} ab, sind aber keine Doppeljury`,
        );
      }
    }
  });
  const linkIds = new Set(
    allSessions(judged).flatMap((m) =>
      m.session.double_jury ? [m.session.double_jury.id] : [],
    ),
  );
  for (const id of linkIds) {
    const days = new Set(
      linkMembers(judged, id).flatMap((m) =>
        m.session.day ? [m.session.day] : [],
      ),
    );
    if (days.size > 1) {
      lines.push(
        `Doppeljury ${linkNames(judged, id).join(" + ")}: die Durchgänge laufen nicht mehr am selben Tag`,
      );
    }
  }
  return lines;
};

/**
 * The seat table's rows: each session alone, except that a link shows once,
 * where its first member appears, with its members of `shown` in seat order.
 */
export const seatGroups = <U extends LinkUnit>(shown: U[], units: U[]) => {
  const visible = new Set(allSessions(shown).map((m) => m.session.id));
  const done = new Set<string>();
  const groups: {
    day: string | null;
    link: string | null;
    members: Member<U>[];
  }[] = [];
  for (const member of allSessions(shown)) {
    const link = member.session.double_jury?.id ?? null;
    if (link && done.has(link)) {
      continue;
    }
    if (link) {
      done.add(link);
    }
    groups.push({
      day: member.unit.day ?? null,
      link,
      members: link
        ? linkMembers(units, link).filter((m) => visible.has(m.session.id))
        : [member],
    });
  }
  return groups;
};

export interface DoubleJuryDraft {
  /** The link being edited; absent for a new one. */
  id?: string;
  /** In seat order; a blank offset is left to the server. */
  members: { session_id: string; offsets: Record<Task, string> }[];
}

const blank = (): Record<Task, string> => ({
  technical: "",
  performance: "",
  dismounts: "",
});

/** A new link, or the current order and offsets of the link `id`. */
export const draftFor = (units: LinkUnit[], id?: string): DoubleJuryDraft => ({
  ...(id ? { id } : {}),
  members: (id ? linkMembers(units, id) : []).map(({ session }) => ({
    session_id: session.id,
    offsets: {
      technical: String(session.double_jury!.offset_technical),
      performance: String(session.double_jury!.offset_performance),
      dismounts: String(session.double_jury!.offset_dismounts),
    },
  })),
});

/** The draft's members with their unit and session. */
export const draftMembers = <U extends LinkUnit>(
  units: U[],
  draft: DoubleJuryDraft,
) => {
  const all = allSessions(units);
  return draft.members.flatMap((m) => {
    const found = all.find((x) => x.session.id === m.session_id);
    return found ? [{ ...found, offsets: m.offsets }] : [];
  });
};

/** The sessions that can join: planned on the link's day and in no other link. */
export const candidates = <U extends LinkUnit>(
  units: U[],
  draft: DoubleJuryDraft,
) => {
  const day = draftMembers(units, draft)[0]?.session.day;
  const taken = new Set(draft.members.map((m) => m.session_id));
  return allSessions(units).filter(
    ({ session }) =>
      !!session.day &&
      (!day || session.day === day) &&
      !taken.has(session.id) &&
      (!session.double_jury || session.double_jury.id === draft.id),
  );
};

export const addMember = (
  draft: DoubleJuryDraft,
  session_id: string,
): DoubleJuryDraft => ({
  ...draft,
  members: [...draft.members, { session_id, offsets: blank() }],
});

/** Offsets belong to an order, so a new order starts from the automatic ones. */
const reorder = (
  draft: DoubleJuryDraft,
  members: DoubleJuryDraft["members"],
): DoubleJuryDraft => ({
  ...draft,
  members: members.map((m) => ({ ...m, offsets: blank() })),
});

export const removeMember = (draft: DoubleJuryDraft, index: number) =>
  reorder(
    draft,
    draft.members.filter((_, i) => i !== index),
  );

/** Swaps a member with its neighbour (`by` -1 or 1). */
export const moveMember = (
  draft: DoubleJuryDraft,
  index: number,
  by: number,
) => {
  const members = [...draft.members];
  const other = index + by;
  if (!members[index] || !members[other]) {
    return draft;
  }
  [members[index], members[other]] = [members[other], members[index]];
  return reorder(draft, members);
};

export const setOffset = (
  draft: DoubleJuryDraft,
  index: number,
  task: Task,
  value: string,
): DoubleJuryDraft => ({
  ...draft,
  members: draft.members.map((m, i) =>
    i === index ? { ...m, offsets: { ...m.offsets, [task]: value } } : m,
  ),
});

/** What the server fills into a blank offset: the judges needed before it. */
export const defaultOffsets = (units: LinkUnit[], draft: DoubleJuryDraft) => {
  const next = { technical: 0, performance: 0, dismounts: 0 };
  return draftMembers(units, draft).map(({ session }) => {
    const own = { ...next };
    for (const task of TASKS) {
      next[task] += neededFor(session, task);
    }
    return own;
  });
};

/** The `save_double_jury` request of a draft. */
export const doubleJuryBody = (
  draft: DoubleJuryDraft,
): schemas.SaveDoubleJuryBody => ({
  ...(draft.id ? { id: draft.id } : {}),
  sessions: draft.members.map(({ session_id, offsets }) => {
    const member: schemas.DoubleJuryMember = { session_id };
    for (const task of TASKS) {
      const value = overrideValue(offsets[task]);
      if (value !== null) {
        member[`offset_${task}`] = value;
      }
    }
    return member;
  }),
});
