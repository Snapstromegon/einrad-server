import type { schemas } from "./apiClient";
import {
  neededFor,
  reserveFor,
  seatOffset,
  type SessionSplitBody,
  sessionsOf,
} from "./jury";
import { seatLabel, type SeatTask } from "./jury-seats";

type PlanAssignment = Pick<
  schemas.JuryPlan["assignments"][number],
  "id" | "judge_id" | "session_id" | "task" | "seat" | "reserve" | "absent"
>;

type Counts = Parameters<typeof neededFor>[0] &
  Parameters<typeof reserveFor>[0];

type MergeUnit = Counts & { sessions?: schemas.JurySession[] };

/** An Einteilung of a Durchgang that is merged away, or of its target. */
export interface MergeRow {
  assignment_id: string;
  judge_id: string;
  judge_name: string;
  club_name: string;
  task: SeatTask;
  reserve: boolean;
  /** The seat it has now, in its Durchgang. */
  seat: number;
  /** Where it sits now, e.g. "EMU17 · T1". */
  from: string;
  /** Index in `body.sessions` of the Durchgang it ends up in. */
  target_index: number;
  /** The seats that Durchgang has for this task. */
  seat_count: number;
  /** Already sits in the target, and keeps its seat there. */
  stays: boolean;
  /** Marked as missing: the history can't move, only be deleted. */
  absent: boolean;
}

/**
 * Everyone a merge touches: the Einteilungen of every Durchgang the split
 * removes (an id not listed in `body.sessions`) and of the Durchgang they go
 * to, the listed group receiving most of the removed one's categories, the
 * earliest on a tie. Those who stay come first, the others by their seat.
 * Absences of a removed Durchgang are listed too, as they are deleted. Empty
 * for a pure split.
 */
export const mergeRows = (
  unit: MergeUnit,
  body: SessionSplitBody,
  assignments: PlanAssignment[],
  judges: {
    id: string;
    firstname: string;
    lastname: string;
    club_name: string;
  }[],
): MergeRow[] => {
  const sessions = sessionsOf(unit);
  const kept = new Set(body.sessions.map((s) => s.id).filter(Boolean));
  const judgeById = new Map(judges.map((j) => [j.id, j]));
  const targetOf = new Map<string, number>();
  for (const session of sessions.filter((s) => !kept.has(s.id))) {
    const votes = body.sessions.map(
      (group) =>
        session.categories.filter((c) => group.category_ids.includes(c.id))
          .length,
    );
    targetOf.set(session.id, votes.indexOf(Math.max(...votes)));
  }
  const rowsOf = (session: schemas.JurySession, target_index: number) => {
    const target = sessions.find(
      (s) => s.id === body.sessions[target_index].id,
    );
    const stays = target === session;
    const name = session.categories.map((c) => c.name).join(", ");
    return assignments
      .filter((a) => a.session_id === session.id && !(stays && a.absent))
      .map((a): MergeRow => {
        const judge = judgeById.get(a.judge_id);
        const shown = a.seat + (a.reserve ? 0 : seatOffset(session, a.task));
        return {
          assignment_id: a.id,
          judge_id: a.judge_id,
          judge_name: judge ? `${judge.firstname} ${judge.lastname}` : "?",
          club_name: judge?.club_name ?? "",
          task: a.task,
          reserve: a.reserve,
          seat: a.seat,
          from: `${name} · ${seatLabel(a.task, shown, a.reserve)}`,
          target_index,
          seat_count: (a.reserve ? reserveFor : neededFor)(
            target ?? unit,
            a.task,
          ),
          stays,
          absent: a.absent,
        };
      });
  };
  const staying = [...new Set(targetOf.values())].flatMap((index) => {
    const target = sessions.find((s) => s.id === body.sessions[index].id);
    return target ? rowsOf(target, index) : [];
  });
  const moving = sessions.flatMap((session) => {
    const index = targetOf.get(session.id);
    return index === undefined ? [] : rowsOf(session, index);
  });
  return [...staying, ...moving.sort((a, b) => a.seat - b.seat)];
};

/** Whether the jury lead must be asked: somebody moves or is deleted. */
export const mergeAsks = (rows: MergeRow[]) => rows.some((row) => !row.stays);

/** What a merge does with a row. Without a `seat` it is deleted. */
export interface MergeSeat {
  /** Ticked by the jury lead (everyone at first). */
  wanted: boolean;
  seat: number | null;
  /** Why a wanted row gets no seat, and can't be ticked. */
  blocked: "absent" | "duplicate" | "full" | null;
}

export type MergeState = Map<string, MergeSeat>;

/**
 * Seats the wanted rows in order: who stays keeps the seat, the others get
 * their old seat if it is free, else the lowest free one. A judge gets one
 * seat per Durchgang.
 */
const seatRows = (rows: MergeRow[], wants: (id: string) => boolean) => {
  const result: MergeState = new Map();
  const judges = new Set<string>();
  const taken = new Set<string>();
  for (const row of rows) {
    const { target_index, task, reserve } = row;
    const judge = `${target_index}:${row.judge_id}`;
    const key = (seat: number) => `${target_index}:${task}:${reserve}:${seat}`;
    const place = (): Omit<MergeSeat, "wanted"> => {
      if (row.absent) {
        return { seat: null, blocked: "absent" };
      }
      if (!wants(row.assignment_id)) {
        return { seat: null, blocked: null };
      }
      if (judges.has(judge)) {
        return { seat: null, blocked: "duplicate" };
      }
      const seat = row.stays
        ? row.seat
        : [row.seat, ...Array.from({ length: row.seat_count }, (_, i) => i + 1)]
            .filter((n) => n <= row.seat_count)
            .find((n) => !taken.has(key(n)));
      return seat === undefined
        ? { seat: null, blocked: "full" }
        : { seat, blocked: null };
    };
    const placed = place();
    if (placed.seat !== null) {
      judges.add(judge);
      taken.add(key(placed.seat));
    }
    result.set(row.assignment_id, {
      wanted: wants(row.assignment_id),
      ...placed,
    });
  }
  return result;
};

/** Everybody wanted. */
export const initialMerge = (rows: MergeRow[]): MergeState =>
  seatRows(rows, () => true);

/** Ticks or unticks a row (not a blocked one) and seats everybody again. */
export const toggleMerge = (
  state: MergeState,
  rows: MergeRow[],
  id: string,
): MergeState =>
  state.get(id)?.blocked
    ? state
    : seatRows(rows, (other) => state.get(other)!.wanted !== (other === id));

/** Who stays or moves, and where, for `keep_assignments`. */
export const keeps = (state: MergeState): schemas.KeepAssignment[] =>
  [...state].flatMap(([id, { seat }]) => (seat === null ? [] : [{ id, seat }]));

/** Who gets no seat and why, for `delete_assignments`. */
export const deletions = (state: MergeState): schemas.DeleteAssignment[] =>
  [...state]
    .filter(([, { seat }]) => seat === null)
    .map(([id, { blocked }]) => ({ id, reason: blocked ?? "unwanted" }));

/** "2 bleiben, 1 kommt dazu, 1 wird gelöscht." */
export const mergeSummary = (rows: MergeRow[], state: MergeState): string => {
  const seated = rows.filter((r) => state.get(r.assignment_id)!.seat !== null);
  const staying = seated.filter((r) => r.stays).length;
  const moving = seated.length - staying;
  const deleted = rows.length - seated.length;
  const parts = [
    staying && `${staying} ${staying === 1 ? "bleibt" : "bleiben"}`,
    moving && `${moving} ${moving === 1 ? "kommt" : "kommen"} dazu`,
    deleted && `${deleted} ${deleted === 1 ? "wird" : "werden"} gelöscht`,
  ].filter(Boolean);
  return parts.length ? `${parts.join(", ")}.` : "";
};
