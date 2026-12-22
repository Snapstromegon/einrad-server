import { seatOffset } from "./jury";

export const juryPlanUnavailableText = "Juryplan noch nicht veröffentlicht.";

export interface PublicJuryPlanAssignment {
  id: string;
  judge_id: string;
  session_id: string;
  unit_kind: "heat" | "final";
  unit_id: string;
  unit_name: string;
  session_label: string;
  task: "technical" | "performance" | "dismounts";
  seat: number;
  /** A reserve seat (Ersatz), numbered apart from the regular ones. */
  reserve?: boolean;
  seat_label: string;
  day?: string | null;
  block_title?: string | null;
  starts_at?: string | null;
}

export interface PublicJuryPlanEntry {
  judge_name: string;
  club_name?: string;
  assignment: PublicJuryPlanAssignment;
}

export interface PublicJuryPlanSeat {
  label: string;
  judgeName: string | null;
  /** The judge's club, printed below the name. */
  clubName?: string | null;
  seat: number;
  /** A reserve seat: listed after the regular seats of the task. */
  reserve?: boolean;
}

export interface PublicJuryPlanSession {
  unit_id: string;
  session_id: string;
  unit_name: string;
  session_label: string;
  /** The day and start of the session's planned block, when known. */
  day?: string | null;
  starts_at?: string | null;
  needed_technical: number;
  needed_performance: number;
  needed_dismounts: number;
  reserve_technical?: number;
  reserve_performance?: number;
  reserve_dismounts?: number;
  /** The double jury the session is in (ADR 0027). */
  double_jury?: {
    id: string;
    position: number;
    offset_technical: number;
    offset_performance: number;
    offset_dismounts: number;
  } | null;
}

export interface PublicJuryPlanTask {
  key: "technical" | "performance" | "dismounts";
  name: string;
  seats: PublicJuryPlanSeat[];
}

export interface PublicJuryPlanSection {
  key: string;
  name: string;
  sessionLabel: string;
  day: string | null;
  blockTitle: string | null;
  startsAt: string | null;
  /** In a double jury: the names of the other sessions, in seat order. */
  doubleJury?: string[];
  tasks: PublicJuryPlanTask[];
}

const taskNames: PublicJuryPlanTask["name"][] = [
  "Technik",
  "Performance",
  "Abstieg",
];

export const publicJuryPlanSections = (
  entries: PublicJuryPlanEntry[],
  sessions: PublicJuryPlanSession[] = [],
): PublicJuryPlanSection[] => {
  const sections = new Map<
    string,
    {
      key: string;
      name: string;
      sessionLabel: string;
      day: string | null;
      blockTitle: string | null;
      startsAt: string | null;
      seats: Map<PublicJuryPlanTask["key"], Map<number, PublicJuryPlanSeat>>;
      reserves: Map<PublicJuryPlanTask["key"], Map<number, PublicJuryPlanSeat>>;
    }
  >();
  const emptySeats = () =>
    new Map<PublicJuryPlanTask["key"], Map<number, PublicJuryPlanSeat>>([
      ["technical", new Map()],
      ["performance", new Map()],
      ["dismounts", new Map()],
    ]);
  for (const session of sessions) {
    const key = `${session.unit_id}:${session.session_id}`;
    sections.set(key, {
      key,
      name: session.unit_name,
      sessionLabel: session.session_label,
      day: session.day ?? null,
      blockTitle: null,
      startsAt: session.starts_at ?? null,
      seats: emptySeats(),
      reserves: emptySeats(),
    });
  }
  for (const entry of entries) {
    const assignment = entry.assignment;
    const key = `${assignment.unit_id}:${assignment.session_id}`;
    let section = sections.get(key);
    if (!section) {
      const created = {
        key,
        name: assignment.unit_name,
        sessionLabel: assignment.session_label,
        day: assignment.day ?? null,
        blockTitle: assignment.block_title ?? null,
        startsAt: assignment.starts_at ?? null,
        seats: emptySeats(),
        reserves: emptySeats(),
      };
      sections.set(key, created);
      section = created;
    } else {
      // The sessions carry no block data, so the first assignment supplies it.
      section.day ??= assignment.day ?? null;
      section.blockTitle ??= assignment.block_title ?? null;
      section.startsAt ??= assignment.starts_at ?? null;
    }
    (assignment.reserve ? section.reserves : section.seats)
      .get(assignment.task)!
      .set(assignment.seat, {
        label: assignment.seat_label,
        judgeName: entry.judge_name,
        clubName: entry.club_name ?? null,
        seat: assignment.seat,
        reserve: !!assignment.reserve || undefined,
      });
  }

  const keys: PublicJuryPlanTask["key"][] = [
    "technical",
    "performance",
    "dismounts",
  ];
  return [...sections.values()]
    .map((section) => {
      const [unitId, sessionId] = section.key.split(":");
      const session = sessions.find(
        (candidate) =>
          candidate.unit_id === unitId && candidate.session_id === sessionId,
      );
      const link = session?.double_jury;
      const doubleJury = link
        ? sessions
            .filter(
              (other) => other !== session && other.double_jury?.id === link.id,
            )
            .sort((a, b) => a.double_jury!.position - b.double_jury!.position)
            .map((other) => other.session_label || other.unit_name)
        : undefined;
      return {
        key: section.key,
        name: section.name,
        sessionLabel: section.sessionLabel,
        ...(doubleJury ? { doubleJury } : {}),
        day: section.day,
        blockTitle: section.blockTitle,
        startsAt: section.startsAt,
        tasks: keys.map((key, index) => {
          const occupied = section.seats.get(key)!;
          const needed =
            key === "technical"
              ? (session?.needed_technical ?? 0)
              : key === "performance"
                ? (session?.needed_performance ?? 0)
                : (session?.needed_dismounts ?? 0);
          const highest = occupied.size ? Math.max(...occupied.keys()) : 0;
          const length = Math.max(needed, highest);
          const letter =
            key === "technical" ? "T" : key === "performance" ? "P" : "A";
          const offset = session ? seatOffset(session, key) : 0;
          const regular = Array.from({ length }, (_, i) => {
            const seat = i + 1;
            return (
              occupied.get(seat) ?? {
                label: `${letter}${seat + offset}`,
                judgeName: null,
                seat,
              }
            );
          });
          // The reserves follow, numbered apart, shown as "Ersatz T1".
          const reserved = section.reserves.get(key)!;
          const planned =
            (key === "technical"
              ? session?.reserve_technical
              : key === "performance"
                ? session?.reserve_performance
                : session?.reserve_dismounts) ?? 0;
          const highestReserve = reserved.size
            ? Math.max(...reserved.keys())
            : 0;
          const reserves = Array.from(
            { length: Math.max(planned, highestReserve) },
            (_, i): PublicJuryPlanSeat => {
              const seat = i + 1;
              return (
                reserved.get(seat) ?? {
                  label: `Ersatz ${letter}${seat}`,
                  judgeName: null,
                  seat,
                  reserve: true,
                }
              );
            },
          );
          const seats = [...regular, ...reserves];
          return {
            key,
            name: taskNames[index],
            seats,
          };
        }),
      };
    })
    .sort(
      (a, b) =>
        (a.startsAt ? Date.parse(a.startsAt) : Number.POSITIVE_INFINITY) -
          (b.startsAt ? Date.parse(b.startsAt) : Number.POSITIVE_INFINITY) ||
        a.name.localeCompare(b.name, "de") ||
        a.sessionLabel.localeCompare(b.sessionLabel, "de"),
    );
};

export type PublicJuryPlanCell =
  | { kind: "seat"; seat: PublicJuryPlanSeat }
  /** A seat this task does not have in the block, shown hatched. */
  | { kind: "none" };

export interface PublicJuryPlanMatrixTask {
  key: PublicJuryPlanTask["key"];
  name: string;
  /** Exactly one cell per seat column of the day. */
  cells: PublicJuryPlanCell[];
  reserves: PublicJuryPlanSeat[];
}

export interface PublicJuryPlanMatrixBlock {
  key: string;
  name: string;
  sessionLabel: string;
  blockTitle: string | null;
  startsAt: string | null;
  doubleJury?: string[];
  tasks: PublicJuryPlanMatrixTask[];
}

export interface PublicJuryPlanMatrixDay {
  day: string | null;
  /** The highest seat count of the day's blocks, per task. */
  seatCounts: Record<PublicJuryPlanTask["key"], number>;
  blocks: PublicJuryPlanMatrixBlock[];
}

/**
 * Shapes the sections into one matrix per day for the printed plan: every
 * block has the same seat columns, so seats a block lacks become "none" cells.
 * Reserve seats stay out of the numbered columns.
 */
export const publicJuryPlanMatrix = (
  sections: PublicJuryPlanSection[],
): PublicJuryPlanMatrixDay[] => {
  const days = new Map<string | null, PublicJuryPlanSection[]>();
  for (const section of sections) {
    const items = days.get(section.day) ?? [];
    items.push(section);
    days.set(section.day, items);
  }
  const regular = (task: PublicJuryPlanTask) =>
    task.seats.filter((seat) => !seat.reserve);
  // Days in date order, the blocks without a day last.
  const ordered = [...days.entries()].sort(([a], [b]) =>
    a === b ? 0 : a === null ? 1 : b === null ? -1 : a < b ? -1 : 1,
  );
  return ordered.map(([day, items]) => {
    const seatCounts = { technical: 0, performance: 0, dismounts: 0 };
    for (const section of items) {
      for (const task of section.tasks) {
        seatCounts[task.key] = Math.max(
          seatCounts[task.key],
          regular(task).length,
        );
      }
    }
    return {
      day,
      seatCounts,
      blocks: items.map((section) => ({
        key: section.key,
        name: section.name,
        sessionLabel: section.sessionLabel,
        ...(section.doubleJury ? { doubleJury: section.doubleJury } : {}),
        blockTitle: section.blockTitle,
        startsAt: section.startsAt,
        tasks: section.tasks.map((task) => {
          const seats = regular(task);
          return {
            key: task.key,
            name: task.name,
            cells: Array.from(
              { length: seatCounts[task.key] },
              (_, i): PublicJuryPlanCell =>
                seats[i] ? { kind: "seat", seat: seats[i] } : { kind: "none" },
            ),
            reserves: task.seats.filter((seat) => seat.reserve),
          };
        }),
      })),
    };
  });
};

/** What the admin view's data holds that the printed plan needs. */
interface AdminUnit {
  id: string;
  name: string;
  day?: string | null;
  sessions: {
    id: string;
    needed_technical: number;
    needed_performance: number;
    needed_dismounts: number;
    reserve_technical: number;
    reserve_performance: number;
    reserve_dismounts: number;
    categories: { name: string }[];
    double_jury?: PublicJuryPlanSession["double_jury"];
  }[];
}
interface AdminJudge {
  id: string;
  firstname: string;
  lastname: string;
  club_name: string;
}

/**
 * The sections of the admin view's Juryplan (units, judges, plan), shaped like
 * the public plan so the print matrix is shared. Absent judges leave their seat
 * free, as in the public plan. Only the units in `shown` get a section; a double
 * jury's partners are named from all `units`.
 */
export const adminJuryPlanSections = (
  units: AdminUnit[],
  judges: AdminJudge[],
  plan: { assignments: (PublicJuryPlanAssignment & { absent?: boolean })[] },
  shown: AdminUnit[] = units,
): PublicJuryPlanSection[] => {
  const byId = new Map(judges.map((judge) => [judge.id, judge]));
  const sessions = units.flatMap((unit) =>
    unit.sessions.map((session) => ({
      unit_id: unit.id,
      session_id: session.id,
      unit_name: unit.name,
      session_label:
        unit.sessions.length > 1
          ? session.categories.map((category) => category.name).join(", ")
          : "",
      day: unit.day ?? null,
      needed_technical: session.needed_technical,
      needed_performance: session.needed_performance,
      needed_dismounts: session.needed_dismounts,
      reserve_technical: session.reserve_technical,
      reserve_performance: session.reserve_performance,
      reserve_dismounts: session.reserve_dismounts,
      double_jury: session.double_jury,
    })),
  );
  const unitIds = new Set(shown.map((unit) => unit.id));
  const entries = plan.assignments
    .filter(
      (assignment) => !assignment.absent && unitIds.has(assignment.unit_id),
    )
    .map((assignment) => {
      const judge = byId.get(assignment.judge_id);
      return {
        judge_name: judge ? `${judge.firstname} ${judge.lastname}` : "?",
        club_name: judge?.club_name,
        assignment,
      };
    });
  return publicJuryPlanSections(entries, sessions).filter((section) =>
    unitIds.has(section.key.split(":")[0]),
  );
};
