import type { schemas } from "./apiClient";
import {
  present,
  seatOffset,
  type SessionSplitBody,
  sessionsOf,
  TASKS,
} from "./jury";
import { type Seat, seatLabel, seatRow, type SeatTask } from "./jury-seats";

type JurySession = schemas.JurySession;
type PlanAssignment = Pick<
  schemas.JuryPlan["assignments"][number],
  "id" | "judge_id" | "session_id" | "task" | "seat" | "reserve" | "absent"
>;
type Judge = Pick<
  schemas.ClubJudge,
  "id" | "firstname" | "lastname" | "club_name" | "is_trained"
>;
type MergeUnit = Omit<Parameters<typeof seatRow>[0], "id"> & {
  sessions?: JurySession[];
};

/** Somebody assigned in one of the Durchgänge that become one. */
export interface MergeJudge {
  id: string;
  name: string;
  club: string;
  is_trained: boolean;
  /** The seats they have now, in the order of the Durchgänge. */
  assignments: PlanAssignment[];
  /** "EMU17 T1, EMU19/EMU21 P2" */
  from: string;
}

/** A Durchgang that receives the Einteilungen of removed ones. */
export interface MergeTarget {
  name: string;
  seats: Seat[];
  /** Everyone to choose from, in the order the seats are filled. */
  judges: MergeJudge[];
  /** Marked as missing in a removed Durchgang: history that is deleted. */
  absent: { id: string; name: string; club: string }[];
}

/** Judge id by `seatKey`; a free seat has no entry. */
export type Seating = ReadonlyMap<string, string>;

export const seatKey = (
  seat: Pick<PlanAssignment, "task" | "reserve"> & { number: number },
) => `${seat.task}:${seat.reserve}:${seat.number}`;

/**
 * The Durchgänge whose jury must be chosen: those that receive the
 * Einteilungen of a Durchgang the split removes (an id not listed in
 * `body.sessions`). They go to the listed group with most of the removed
 * one's categories, the earliest on a tie. Empty for a pure split, and when
 * nobody is assigned in a removed Durchgang.
 */
export const mergeTargets = (
  unit: MergeUnit,
  body: SessionSplitBody,
  assignments: PlanAssignment[],
  judges: Judge[],
): MergeTarget[] => {
  const sessions = sessionsOf(unit);
  const listed = new Set(body.sessions.map((s) => s.id));
  const rowsOf = (session: JurySession) =>
    assignments.filter((a) => a.session_id === session.id);
  const targetOf = (session: JurySession) => {
    const votes = body.sessions.map(
      (group) =>
        session.categories.filter((c) => group.category_ids.includes(c.id))
          .length,
    );
    return votes.indexOf(Math.max(...votes));
  };
  const removed = sessions.filter(
    (s) => !listed.has(s.id) && rowsOf(s).length > 0,
  );
  const categoryName = new Map(
    sessions.flatMap((s) => s.categories).map((c) => [c.id, c.name]),
  );
  const person = (id: string) => {
    const judge = judges.find((j) => j.id === id);
    return {
      name: judge ? `${judge.firstname} ${judge.lastname}` : "?",
      club: judge?.club_name ?? "",
      is_trained: !!judge?.is_trained,
    };
  };
  const indexes = [...new Set(removed.map(targetOf))].sort((a, b) => a - b);
  return indexes.map((index): MergeTarget => {
    const group = body.sessions[index];
    const target = sessions.find((s) => s.id === group.id);
    const sources = sessions.filter(
      (s) => s === target || (removed.includes(s) && targetOf(s) === index),
    );
    // In the order the seats are filled: one Durchgang after the other.
    const merged = sources.flatMap((session) =>
      present(rowsOf(session))
        .sort((a, b) => a.seat - b.seat)
        .map((row) => ({
          row,
          from: `${session.categories.map((c) => c.name).join("/")} ${seatLabel(
            row.task,
            row.seat + (row.reserve ? 0 : seatOffset(session, row.task)),
            row.reserve,
          )}`,
        })),
    );
    return {
      name: group.category_ids.map((id) => categoryName.get(id)).join(", "),
      seats: TASKS.flatMap((task) =>
        seatRow({ ...unit, ...target, id: "merged" }, task, [], 0),
      ),
      judges: [...new Set(merged.map(({ row }) => row.judge_id))].map((id) => {
        const mine = merged.filter(({ row }) => row.judge_id === id);
        return {
          id,
          ...person(id),
          assignments: mine.map(({ row }) => row),
          from: mine.map(({ from }) => from).join(", "),
        };
      }),
      absent: sources
        .filter((s) => s !== target)
        .flatMap(rowsOf)
        .filter((a) => a.absent)
        .map(({ id, judge_id }) => {
          const { name, club } = person(judge_id);
          return { id, name, club };
        }),
    };
  });
};

/**
 * Fills the seats from the first on: one Durchgang after the other, each
 * judge once, for the task (and as the reserve) they are assigned for.
 */
export const fillSeats = ({ seats, judges }: MergeTarget): Seating => {
  const seating = new Map<string, string>();
  for (const judge of judges) {
    const seat = judge.assignments
      .map((a) =>
        seats.find(
          (s) =>
            s.task === a.task &&
            s.reserve === a.reserve &&
            !seating.has(seatKey(s)),
        ),
      )
      .find(Boolean);
    if (seat) {
      seating.set(seatKey(seat), judge.id);
    }
  }
  return seating;
};

/** Untrained people only count dismounts, unless they already do more. */
export const canTake = (judge: MergeJudge, task: SeatTask) =>
  judge.is_trained ||
  task === "dismounts" ||
  judge.assignments.some((a) => a.task === task);

/**
 * Puts a judge on a seat, or frees it (null). If they sat on another seat of
 * the same task, the two change seats; else their old seat becomes free.
 */
export const chooseSeat = (
  { seats }: MergeTarget,
  seating: Seating,
  key: string,
  judgeId: string | null,
): Seating => {
  const next = new Map(seating);
  const occupant = seating.get(key);
  next.delete(key);
  if (judgeId === null) {
    return next;
  }
  const old = seats.find((s) => seating.get(seatKey(s)) === judgeId);
  if (old) {
    next.delete(seatKey(old));
    const task = seats.find((s) => seatKey(s) === key)?.task;
    if (occupant && occupant !== judgeId && old.task === task) {
      next.set(seatKey(old), occupant);
    }
  }
  return next.set(key, judgeId);
};

/** Who has no seat, and loses the Einteilung. */
export const unseated = ({ judges }: MergeTarget, seating: Seating) => {
  const seated = new Set(seating.values());
  return judges.filter((j) => !seated.has(j.id));
};

/**
 * What to send: each seated judge keeps one Einteilung (the one for the
 * chosen task, if there is one), every other one is deleted.
 */
export const mergeBody = (
  choices: { target: MergeTarget; seating: Seating }[],
): {
  keep_assignments: schemas.KeepAssignment[];
  delete_assignments: schemas.DeleteAssignment[];
} => {
  const keep_assignments = choices.flatMap(({ target, seating }) =>
    target.seats.flatMap((seat) => {
      const { task, reserve, number } = seat;
      const rows = target.judges.find(
        (j) => j.id === seating.get(seatKey(seat)),
      )?.assignments;
      const row = rows?.find((a) => a.task === task) ?? rows?.[0];
      return row ? [{ id: row.id, task, reserve, seat: number }] : [];
    }),
  );
  const kept = new Set(keep_assignments.map((k) => k.id));
  const delete_assignments = choices.flatMap(({ target }) => [
    ...target.judges
      .flatMap((j) => j.assignments)
      .filter((a) => !kept.has(a.id))
      .map(({ id }) => ({ id, absent: false })),
    ...target.absent.map(({ id }) => ({ id, absent: true })),
  ]);
  return { keep_assignments, delete_assignments };
};
