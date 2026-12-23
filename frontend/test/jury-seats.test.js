import assert from "node:assert/strict";
import { describe, test } from "vite-plus/test";
import { assignedDeployments } from "../src/ts/jury.ts";
import { formatTime } from "../src/ts/utils.ts";
import {
  canSubstitute,
  emptyReserveSeats,
  emptySeats,
  formatLongDay,
  formatWeekday,
  sessionBlockLine,
  pickerGroups,
  reserveColumns,
  reserveCount,
  rideDetail,
  seatColumns,
  seatCount,
  seatLabel,
  seatOutcomeMessage,
  seatRow,
  seatTab,
  warningSummary,
} from "../src/ts/jury-seats.ts";

const session = (id, t, p, a) => ({
  id,
  categories: [{ id: `c-${id}`, name: `K${id}` }],
  needed_technical: t,
  needed_performance: p,
  needed_dismounts: a,
});
const seated = (session_id, task, seat, judge_id = `j${task}${seat}`) => ({
  id: `a-${session_id}-${task}-${seat}`,
  judge_id,
  session_id,
  unit_id: "u",
  task,
  seat,
  seat_label: seatLabel(task, seat),
});

describe("jury seats: grid", () => {
  test("seatLabel is the task letter and the number", () => {
    assert.equal(seatLabel("technical", 3), "T3");
    assert.equal(seatLabel("performance", 1), "P1");
    assert.equal(seatLabel("dismounts", 12), "A12");
  });

  test("seatCount is the needed count, or the highest occupied seat", () => {
    const s = session("s", 5, 2, 0);
    assert.equal(
      seatCount(s, "technical", [
        seated("s", "technical", 1),
        seated("s", "technical", 3),
      ]),
      5,
    );
    assert.equal(
      seatCount(s, "performance", [seated("s", "performance", 4)]),
      4,
    );
    assert.equal(seatCount(s, "dismounts", []), 0);
    // Seats of another Durchgang or task do not count.
    assert.equal(
      seatCount(s, "dismounts", [seated("other", "dismounts", 9)]),
      0,
    );
    assert.equal(seatCount(s, "dismounts", [seated("s", "technical", 9)]), 0);
  });

  test("seatColumns is the widest row, at least one", () => {
    const a = session("a", 5, 6, 3);
    const b = session("b", 3, 5, 2);
    const units = [{ sessions: [a] }, { sessions: [b] }];
    assert.equal(seatColumns(units, []), 6);
    assert.equal(seatColumns([], []), 1);
    assert.equal(seatColumns([{ sessions: [session("z", 0, 0, 0)] }], []), 1);
    assert.equal(seatColumns(units, [seated("b", "technical", 7)]), 7);
  });

  test("seatRow marks filled, free and off seats", () => {
    const s = session("s", 5, 6, 3);
    const p = [1, 2, 4].map((n) => seated("s", "performance", n));
    const row = seatRow(s, "performance", p, 6);
    assert.deepEqual(
      row.map((x) => x.state),
      ["filled", "filled", "free", "filled", "free", "free"],
    );
    assert.deepEqual(
      row.map((x) => x.label),
      ["P1", "P2", "P3", "P4", "P5", "P6"],
    );
    assert.ok(row.every((x) => !x.extra && x.task === "performance"));
    assert.equal(row[0].assignment, p[0]);
    assert.equal(row[2].assignment, null);
    assert.deepEqual(
      seatRow(s, "dismounts", [], 6).map((x) => x.state),
      ["free", "free", "free", "off", "off", "off"],
    );
  });

  test("a migrated seat beyond the count is filled and extra", () => {
    const s = session("s", 2, 0, 0);
    const row = seatRow(s, "technical", [seated("s", "technical", 4)], 4);
    assert.deepEqual(
      row.map((x) => x.state),
      ["free", "free", "off", "filled"],
    );
    assert.deepEqual(
      row.map((x) => x.extra),
      [false, false, false, true],
    );
  });

  test("a row is at least as long as its own seats", () => {
    const s = session("s", 2, 0, 0);
    assert.equal(
      seatRow(s, "technical", [seated("s", "technical", 4)], 2).length,
      4,
    );
  });

  test("emptySeats lists the free seats in task order", () => {
    const s = session("s", 2, 1, 0);
    assert.deepEqual(
      emptySeats(s, [seated("s", "technical", 1)]).map((x) => x.label),
      ["T2", "P1"],
    );
  });
});

const conflict = (level, replacement = false) => ({
  level,
  blockTitle: "Block 4",
  blockStart: "2027-04-01T13:30:00",
  replacement,
  position: 3,
  text: "fährt in Block 4",
});

describe("jury seats: tab states", () => {
  const time = formatTime("2027-04-01T13:30:00");
  const erika = { id: "e", max_deployments: 4 };

  test("over max is amber with the load as detail", () => {
    const load = new Map([["e", 6]]);
    assert.deepEqual(seatTab(erika, load, undefined), {
      level: "amber",
      details: ["Über max. Einsätze: 6 / max. 4"],
    });
  });

  test("a ride in the same block is red, a neighbour amber", () => {
    const load = new Map([["e", 2]]);
    assert.deepEqual(seatTab(erika, load, conflict("same")), {
      level: "red",
      details: [`Fährt im selben Block (Block 4 (${time}))`],
    });
    assert.deepEqual(seatTab(erika, load, conflict("adjacent")), {
      level: "amber",
      details: [`Fährt im Nachbarblock (Block 4 (${time}))`],
    });
  });

  test("red wins and lists the ride first", () => {
    const tab = seatTab(erika, new Map([["e", 6]]), conflict("same"));
    assert.equal(tab.level, "red");
    assert.equal(tab.details.length, 2);
    assert.match(tab.details[0], /^Fährt im selben Block/);
    assert.equal(tab.details[1], "Über max. Einsätze: 6 / max. 4");
  });

  test("nothing to warn about is none", () => {
    assert.deepEqual(seatTab(erika, new Map([["e", 4]]), undefined), {
      level: "none",
      details: [],
    });
    assert.deepEqual(seatTab({ id: "x" }, new Map([["x", 99]]), undefined), {
      level: "none",
      details: [],
    });
  });

  test("a replacement ride says so", () => {
    assert.match(rideDetail(conflict("same", true)), / als Ersatzfahrer$/);
    assert.doesNotMatch(rideDetail(conflict("same")), /Ersatzfahrer/);
  });

  test("a judge in two seats of one unit counts once for over max", () => {
    const units = [{ id: "u", deployments: 2 }];
    const load = assignedDeployments(units, [
      { judge_id: "e", unit_id: "u", session_id: "s1", task: "technical" },
      { judge_id: "e", unit_id: "u", session_id: "s2", task: "performance" },
    ]);
    assert.deepEqual(
      seatTab({ id: "e", max_deployments: 2 }, load, undefined),
      {
        level: "none",
        details: [],
      },
    );
  });
});

describe("jury seats: picker", () => {
  const judge = (id, firstname, lastname, extra = {}) => ({
    id,
    firstname,
    lastname,
    club_name: "RSV Beispiel",
    is_trained: true,
    registrations: [{ unit_id: "u", task: "performance" }],
    ...extra,
  });
  const max = judge("max", "Max", "Müller");
  const erika = judge("erika", "Erika", "Mustermann");
  const anna = judge("anna", "Anna", "Beispiel");
  const s1 = {
    ...session("s1", 2, 3, 2),
    categories: [{ id: "c1", name: "U11" }],
  };
  const s2 = {
    ...session("s2", 2, 3, 2),
    categories: [{ id: "c2", name: "U13" }],
  };
  const unit = { id: "u", kind: "heat", deployments: 2, sessions: [s1, s2] };
  const args = (over = {}) => ({
    unit,
    session: s1,
    task: "performance",
    seat: 1,
    judges: [max, erika, anna],
    assignments: [],
    load: new Map(),
    conflicts: new Map(),
    query: "",
    ...over,
  });
  const ids = (entries) => entries.map((e) => e.judge.id);

  test("unseated judges split into registered and not registered", () => {
    const stranger = judge("x", "Zoe", "Zander", { registrations: [] });
    const groups = pickerGroups(args({ judges: [max, stranger] }));
    assert.deepEqual(ids(groups.registered), ["max"]);
    assert.deepEqual(ids(groups.others), ["x"]);
    assert.deepEqual(groups.otherSeat, []);
    assert.equal(groups.registered[0].registered, true);
    assert.equal(groups.others[0].registered, false);
  });

  test("a judge seated in this Durchgang is offered on another seat only", () => {
    const groups = pickerGroups(
      args({ assignments: [seated("s1", "performance", 2, "max")] }),
    );
    assert.deepEqual(ids(groups.otherSeat), ["max"]);
    assert.equal(groups.otherSeat[0].seatLabel, "P2");
    assert.ok(!ids(groups.registered).includes("max"));
    assert.ok(!ids(groups.others).includes("max"));
  });

  test("the occupant of the clicked seat is in no group", () => {
    const groups = pickerGroups(
      args({ assignments: [seated("s1", "performance", 1, "erika")] }),
    );
    const all = [...groups.registered, ...groups.otherSeat, ...groups.others];
    assert.ok(!ids(all).includes("erika"));
  });

  test("an untrained judge is only offered for dismounts", () => {
    const untrained = judge("u1", "Uwe", "Unger", {
      is_trained: false,
      registrations: [{ unit_id: "u", task: "dismounts" }],
    });
    const tech = pickerGroups(args({ task: "technical", judges: [untrained] }));
    assert.deepEqual(
      [...tech.registered, ...tech.others, ...tech.otherSeat],
      [],
    );
    const dis = pickerGroups(args({ task: "dismounts", judges: [untrained] }));
    assert.deepEqual(ids(dis.registered), ["u1"]);
  });

  test("moving onto an empty seat verschiebt", () => {
    const groups = pickerGroups(
      args({ assignments: [seated("s1", "technical", 1, "max")] }),
    );
    const entry = groups.otherSeat[0];
    assert.equal(entry.outcome, "move");
    assert.equal(entry.hint, "verschiebt");
  });

  test("an occupant registered for the old task swaps", () => {
    const groups = pickerGroups(
      args({
        judges: [
          max,
          judge("erika", "Erika", "Mustermann", {
            registrations: [
              { unit_id: "u", task: "performance" },
              { unit_id: "u", task: "technical" },
            ],
          }),
        ],
        assignments: [
          seated("s1", "technical", 1, "max"),
          seated("s1", "performance", 1, "erika"),
        ],
      }),
    );
    assert.equal(groups.otherSeat[0].outcome, "swap");
    assert.equal(groups.otherSeat[0].hint, "tauscht");
  });

  test("the same task swaps without a registration", () => {
    const groups = pickerGroups(
      args({
        assignments: [
          seated("s1", "performance", 2, "max"),
          seated("s1", "performance", 1, "erika"),
        ],
      }),
    );
    assert.equal(groups.otherSeat[0].outcome, "swap");
  });

  test("an occupant who cannot follow is removed", () => {
    const groups = pickerGroups(
      args({
        assignments: [
          seated("s1", "technical", 1, "max"),
          seated("s1", "performance", 1, "erika"),
        ],
      }),
    );
    assert.equal(groups.otherSeat[0].outcome, "move_remove");
    assert.equal(
      groups.otherSeat[0].hint,
      "verschiebt, Erika Mustermann wird entfernt",
    );
  });

  test("an untrained occupant who cannot follow is removed", () => {
    const untrained = judge("anna", "Anna", "Beispiel", {
      is_trained: false,
      registrations: [
        { unit_id: "u", task: "dismounts" },
        { unit_id: "u", task: "technical" },
      ],
    });
    const groups = pickerGroups(
      args({
        task: "dismounts",
        judges: [max, untrained],
        assignments: [
          seated("s1", "technical", 1, "max"),
          seated("s1", "dismounts", 1, "anna"),
        ],
      }),
    );
    assert.equal(groups.otherSeat[0].outcome, "move_remove");
  });

  test("an untrained judge on a dismount seat is blocked from a technical seat", () => {
    const untrained = judge("anna", "Anna", "Beispiel", {
      is_trained: false,
      registrations: [{ unit_id: "u", task: "dismounts" }],
    });
    const groups = pickerGroups(
      args({
        task: "technical",
        judges: [untrained],
        assignments: [seated("s1", "dismounts", 1, "anna")],
      }),
    );
    assert.equal(groups.otherSeat.length, 1);
    assert.equal(
      groups.otherSeat[0].blocked,
      "Nicht geschulte Personen können nur Abstiege zählen.",
    );
    assert.equal(groups.otherSeat[0].hint, null);
  });

  test("a judge seated in another Durchgang is tagged and still offered", () => {
    const groups = pickerGroups(
      args({ assignments: [seated("s2", "technical", 1, "max")] }),
    );
    assert.deepEqual(ids(groups.registered), ["anna", "max", "erika"]);
    const entry = groups.registered.find((e) => e.judge.id === "max");
    assert.equal(entry.elsewhere, "U13");
  });

  test("search matches name or club, ignoring case", () => {
    const other = judge("o", "Olga", "Ost", { club_name: "TSV Rsv-frei" });
    assert.deepEqual(
      ids(
        pickerGroups(args({ judges: [max, erika], query: "mül" })).registered,
      ),
      ["max"],
    );
    assert.deepEqual(
      ids(
        pickerGroups(args({ judges: [max, other], query: "rsv" })).registered,
      ),
      ["max", "o"],
    );
  });

  test("each group is sorted by last, then first name", () => {
    const groups = pickerGroups(
      args({
        judges: [max, erika, anna, judge("b", "Bea", "Beispiel")],
      }),
    );
    assert.deepEqual(ids(groups.registered), ["anna", "b", "max", "erika"]);
  });

  test("every entry carries the warnings of its judge and its load", () => {
    const groups = pickerGroups(
      args({
        judges: [{ ...max, max_deployments: 2 }],
        load: new Map([["max", 6]]),
        conflicts: new Map([["max", conflict("same")]]),
      }),
    );
    const entry = groups.registered[0];
    assert.equal(entry.tab.level, "red");
    assert.deepEqual(entry.load, { assigned: 6, max: 2, over: true });
    assert.equal(
      pickerGroups(args({ judges: [anna] })).registered[0].load,
      null,
    );
  });
});

describe("jury seats: summary and days", () => {
  test("warningSummary counts the lines", () => {
    assert.equal(warningSummary(["a"]), "1 Hinweis");
    assert.equal(warningSummary(["a", "b", "c"]), "3 Hinweise");
    assert.equal(warningSummary([]), "");
  });

  test("formatLongDay spells out the weekday", () => {
    assert.equal(formatLongDay("2027-04-03"), "Samstag, 03.04.2027");
    assert.equal(formatLongDay(null), "Ohne Tag");
  });
});

describe("jury seats: block line", () => {
  const block = (position, title, categoryIds, finalIds = []) => ({
    position,
    day: "2027-4-3",
    title,
    isCustom: false,
    categoryIds,
    finalIds,
    actIds: [],
    start: "2027-04-03T13:30:00",
  });
  const time = formatTime("2027-04-03T13:30:00");

  test("a heat's Durchgang names its first block", () => {
    const blocks = [block(0, "Block 3", ["c9"]), block(1, "Block 4", ["c1"])];
    assert.equal(
      sessionBlockLine(
        { id: "u", kind: "heat" },
        { categories: [{ id: "c1" }] },
        blocks,
      ),
      `Block 4 (${time})`,
    );
  });

  test("a final names its own block; none without a timeplan", () => {
    const blocks = [block(0, "Finale", [], "f")];
    const session = { categories: [{ id: "c1" }] };
    assert.equal(
      sessionBlockLine({ id: "f", kind: "final" }, session, blocks),
      `Finale (${time})`,
    );
    assert.equal(
      sessionBlockLine({ id: "f", kind: "final" }, session, []),
      null,
    );
  });

  test("formatWeekday is the short weekday without a dot", () => {
    assert.equal(formatWeekday("2027-04-03"), "Sa");
    assert.equal(formatWeekday(null), "");
  });

  test("only outcomes that affect somebody else get a message", () => {
    const max = "Max Müller";
    const erika = "Erika Mustermann";
    for (const quiet of ["assigned", "moved", "unchanged"]) {
      assert.equal(seatOutcomeMessage(quiet, max, erika), null, quiet);
    }
    assert.equal(
      seatOutcomeMessage("swapped", max, erika),
      "Max Müller und Erika Mustermann getauscht",
    );
    assert.equal(
      seatOutcomeMessage("replaced", max, erika),
      "Erika Mustermann wurde entfernt",
    );
    assert.equal(
      seatOutcomeMessage("moved_replaced", max, erika),
      "Max Müller verschoben, Erika Mustermann wurde entfernt",
    );
  });

  test("a stale view without the occupant still says someone was affected", () => {
    assert.equal(
      seatOutcomeMessage("replaced", "Max Müller", null),
      "Eine andere JurorIn wurde entfernt",
    );
    assert.equal(
      seatOutcomeMessage("swapped", "Max Müller", null),
      "Max Müller und eine andere JurorIn getauscht",
    );
  });
});

describe("jury seats: reserves and absences (ADR 0029)", () => {
  const withReserves = (id, t, p, a, rt, rp, ra) => ({
    ...session(id, t, p, a),
    reserve_technical: rt,
    reserve_performance: rp,
    reserve_dismounts: ra,
  });
  const reserve = (session_id, task, seat, judge_id) => ({
    ...seated(session_id, task, seat, judge_id),
    seat_label: seatLabel(task, seat, true),
    reserve: true,
    absent: false,
  });
  const absentRow = (session_id, task, seat, judge_id) => ({
    ...seated(session_id, task, seat, judge_id),
    absent: true,
  });

  test("a reserve seat is labelled Ersatz and numbered apart", () => {
    assert.equal(seatLabel("technical", 1, true), "Ersatz T1");
    assert.equal(seatLabel("technical", 1), "T1");
  });

  test("seatRow puts the reserve seats at the end of the task row", () => {
    const s = withReserves("s", 2, 0, 0, 2, 0, 0);
    const row = seatRow(
      s,
      "technical",
      [seated("s", "technical", 1, "m"), reserve("s", "technical", 1, "e")],
      3,
      2,
    );
    assert.deepEqual(
      row.map((seat) => [seat.label, seat.reserve, seat.state]),
      [
        ["T1", false, "filled"],
        ["T2", false, "free"],
        ["T3", false, "off"],
        ["Ersatz T1", true, "filled"],
        ["Ersatz T2", true, "free"],
      ],
    );
    assert.equal(row[0].assignment.judge_id, "m");
    assert.equal(row[3].assignment.judge_id, "e");
  });

  test("seatRow without reserves is the old row", () => {
    const row = seatRow(session("s", 2, 0, 0), "technical", [], 2);
    assert.equal(row.length, 2);
    assert.ok(row.every((seat) => !seat.reserve));
  });

  test("an absent row frees its seat and is listed beside it", () => {
    const s = withReserves("s", 2, 0, 0, 0, 0, 0);
    const row = seatRow(
      s,
      "technical",
      [absentRow("s", "technical", 1, "m"), seated("s", "technical", 1, "e")],
      2,
    );
    assert.equal(row[0].assignment.judge_id, "e");
    assert.deepEqual(
      row[0].absent.map((a) => a.judge_id),
      ["m"],
    );
    // Alone, the absent row leaves the seat free.
    const alone = seatRow(
      s,
      "technical",
      [absentRow("s", "technical", 1, "m")],
      2,
    );
    assert.equal(alone[0].state, "free");
    assert.equal(alone[0].assignment, null);
    assert.equal(
      seatCount(s, "technical", [absentRow("s", "technical", 5, "m")]),
      2,
    );
  });

  test("emptySeats are the regular ones, emptyReserveSeats the reserve ones", () => {
    const s = withReserves("s", 1, 0, 0, 2, 0, 0);
    assert.deepEqual(
      emptySeats(s, []).map((seat) => seat.label),
      ["T1"],
    );
    assert.deepEqual(
      emptyReserveSeats(s, [reserve("s", "technical", 1, "e")]).map(
        (seat) => seat.label,
      ),
      ["Ersatz T2"],
    );
  });

  test("reserveCount and reserveColumns follow the reserve counts and occupied seats", () => {
    const s = withReserves("s", 1, 1, 1, 1, 3, 0);
    assert.equal(reserveCount(s, "performance", []), 3);
    assert.equal(
      reserveCount(s, "dismounts", [reserve("s", "dismounts", 2, "e")]),
      2,
    );
    assert.equal(reserveColumns([{ sessions: [s] }], []), 3);
    assert.equal(
      reserveColumns([{ sessions: [session("z", 1, 1, 1)] }], []),
      0,
    );
  });

  test("canSubstitute needs a judge on a regular seat and a reserve of the task", () => {
    const s = withReserves("s", 2, 0, 0, 1, 0, 0);
    const assignments = [
      seated("s", "technical", 1, "m"),
      reserve("s", "technical", 1, "e"),
    ];
    const rowOf = (list, reserveSeats) =>
      seatRow(s, "technical", list, 2, reserveSeats);
    const seats = rowOf(assignments, 1);
    assert.equal(canSubstitute(seats[0], s, assignments), true);
    assert.equal(canSubstitute(seats[1], s, assignments), false, "empty seat");
    assert.equal(
      canSubstitute(seats[2], s, assignments),
      false,
      "a reserve seat",
    );
    const none = [seated("s", "technical", 1, "m")];
    assert.equal(canSubstitute(rowOf(none, 1)[0], s, none), false);
    // An absent reserve doesn't count.
    const gone = [
      seated("s", "technical", 1, "m"),
      { ...reserve("s", "technical", 1, "e"), absent: true },
    ];
    assert.equal(canSubstitute(rowOf(gone, 1)[0], s, gone), false);
  });

  test("pickerGroups: an absent judge is offered like anyone, a reserve seat has its own occupant", () => {
    const s = withReserves("s", 2, 0, 0, 1, 0, 0);
    const unit = { id: "u", sessions: [{ ...s, categories: [{ name: "K" }] }] };
    const judge = (id) => ({
      id,
      firstname: id,
      lastname: "Müller",
      club_name: "RSV",
      is_trained: true,
      registrations: [{ unit_id: "u", task: "technical" }],
    });
    const judges = [judge("m"), judge("e"), judge("a")];
    const pick = (assignments, reserveSeat) =>
      pickerGroups({
        unit,
        session: s,
        task: "technical",
        seat: 1,
        reserve: reserveSeat,
        judges,
        assignments,
        load: new Map(),
        conflicts: new Map(),
        query: "",
      });
    const assignments = [
      absentRow("s", "technical", 1, "m"),
      seated("s", "technical", 2, "e"),
      reserve("s", "technical", 1, "a"),
    ];
    // Regular T1: free (the absent judge m is not its occupant); m is offered as not seated, e on another seat.
    const regular = pick(assignments, false);
    assert.deepEqual(
      regular.registered.map((entry) => entry.judge.id),
      ["m"],
    );
    assert.deepEqual(
      regular.otherSeat.map((entry) => [entry.judge.id, entry.outcome]),
      [
        ["a", "move"],
        ["e", "move"],
      ],
    );
    // Reserve 1 is occupied by a: it is listed nowhere.
    const onReserve = pick(assignments, true);
    const all = [
      ...onReserve.registered,
      ...onReserve.otherSeat,
      ...onReserve.others,
    ].map((entry) => entry.judge.id);
    assert.ok(!all.includes("a"));
  });
});

describe("seats in a double jury", () => {
  const linked = {
    ...session("s", 2, 0, 0),
    reserve_technical: 1,
    double_jury: {
      id: "link",
      position: 2,
      offset_technical: 5,
      offset_performance: 0,
      offset_dismounts: 0,
    },
  };

  test("continue the numbers, commands and reserves stay local", () => {
    assert.deepEqual(
      seatRow(linked, "technical", [], 2).map((s) => [s.number, s.label]),
      [
        [1, "T6"],
        [2, "T7"],
        [1, "Ersatz T1"],
      ],
    );
    assert.deepEqual(
      emptySeats(linked, []).map((s) => s.label),
      ["T6", "T7"],
    );
  });
});
