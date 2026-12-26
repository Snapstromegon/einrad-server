import assert from "node:assert/strict";
import { describe, test } from "vite-plus/test";
import {
  canSplit,
  splitBlocker,
  showsNeeded,
  needBody,
  reserveBody,
  planWarnings,
  rideWarningLines,
  sessionLabel,
  sessionNumber,
  sessionsOf,
  splitBody,
} from "../src/ts/jury.ts";
import { formatTime } from "../src/ts/utils.ts";

const cat = (name) => ({ id: name, name });
const session = (id, names, needed = {}) => ({
  id,
  categories: names.map(cat),
  needed_technical: 1,
  needed_performance: 1,
  needed_dismounts: 0,
  ...needed,
});
const unitOf = (...sessions) => ({ id: "u", sessions });

describe("jury sessions: labels", () => {
  test("sessionsOf returns the unit's Durchgänge", () => {
    const s = session("s1", ["A"]);
    assert.deepEqual(sessionsOf(unitOf(s)), [s]);
    assert.deepEqual(sessionsOf({ id: "u" }), []);
  });

  test("an unsplit unit has no label, even with several categories", () => {
    const s = session("s1", ["EMU23", "EMU30"]);
    assert.equal(sessionLabel(unitOf(s), s), "");
  });

  test("a split unit's Durchgang is named by its categories", () => {
    const a = session("s1", ["EMU23"]);
    const b = session("s2", ["EMU30", "EMU40"]);
    const unit = unitOf(a, b);
    assert.equal(sessionLabel(unit, a), "EMU23");
    assert.equal(sessionLabel(unit, b), "EMU30, EMU40");
  });
});

describe("jury sessions: warnings per Durchgang", () => {
  const start = { start_date: "2027-06-05" };
  const fifteen = "2012-01-01T00:00:00.000Z";
  const judges = ["1", "2", "3", "4"].map((id) => ({
    id,
    birthdate: fifteen,
  }));
  const assign = (judge_id, session_id, task = "technical", seat = 1) => ({
    judge_id,
    unit_id: "u",
    session_id,
    task,
    seat,
  });

  test("session 2 ignores the assignments of session 1 and is prefixed", () => {
    const a = session("s1", ["EMU23"]);
    const b = session("s2", ["EMU30", "EMU40"], { needed_technical: 5 });
    const unit = unitOf(a, b);
    const assignments = [
      assign("1", "s1"),
      assign("2", "s1", "performance"),
      assign("3", "s2"),
    ];
    assert.deepEqual(planWarnings(unit, b, assignments, [], start), [
      "EMU30, EMU40: 5 Plätze unbesetzt (T2, T3, T4, T5, P1)",
    ]);
    assert.deepEqual(planWarnings(unit, a, assignments, [], start), []);
  });

  test("an unsplit unit's warnings are not prefixed", () => {
    const s = session("s1", ["EMU23", "EMU30"]);
    assert.deepEqual(planWarnings(unitOf(s), s, [], [], start), [
      "2 Plätze unbesetzt (T1, P1)",
    ]);
  });

  test("15-year-olds count per Durchgang", () => {
    const a = session("s1", ["A"], { needed_technical: 0 });
    const b = session("s2", ["B"], { needed_technical: 0 });
    const unit = unitOf(a, b);
    const split = [
      assign("1", "s1"),
      assign("2", "s1", "performance"),
      assign("3", "s2"),
      assign("4", "s2", "performance"),
    ];
    const none = { needed_performance: 0 };
    const a0 = { ...a, ...none };
    const b0 = { ...b, ...none };
    assert.deepEqual(planWarnings(unit, a0, split, judges, start), []);
    assert.deepEqual(planWarnings(unit, b0, split, judges, start), []);
    const together = split.map((x) => ({ ...x, session_id: "s1" }));
    assert.deepEqual(planWarnings(unit, a0, together, judges, start), [
      "A: 4 JurorInnen sind 15 (höchstens 3)",
    ]);
  });
});

describe("jury sessions: splitting", () => {
  const unit = (...sessions) => ({
    kind: "heat",
    id: "u",
    sessions,
  });
  const ids = (body) => body.sessions.map((s) => s.id);
  const cats = (body) => body.sessions.map((s) => s.category_ids);

  test("a split keeps the existing id on the group with most of its categories", () => {
    const u = unit(session("s1", ["A", "B", "C"]));
    const body = splitBody(
      u,
      new Map([
        ["A", 1],
        ["B", 2],
        ["C", 2],
      ]),
    );
    assert.deepEqual(body, {
      kind: "heat",
      id: "u",
      sessions: [
        { category_ids: ["A"] },
        { id: "s1", category_ids: ["B", "C"] },
      ],
    });
  });

  test("everything in one group merges into the existing session", () => {
    const all = new Map([
      ["A", 1],
      ["B", 1],
      ["C", 1],
    ]);
    const one = unit(session("s1", ["A", "B", "C"]));
    assert.deepEqual(splitBody(one, all).sessions, [
      { id: "s1", category_ids: ["A", "B", "C"] },
    ]);
    const two = unit(session("s1", ["A"]), session("s2", ["B", "C"]));
    assert.deepEqual(ids(splitBody(two, all)), ["s2"]);
  });

  test("an existing id is used at most once and empty groups are dropped", () => {
    const u = unit(session("s1", ["A", "B", "C"]));
    const body = splitBody(
      u,
      new Map([
        ["A", 1],
        ["B", 3],
        ["C", 3],
      ]),
    );
    assert.deepEqual(ids(body), [undefined, "s1"]);
    assert.deepEqual(cats(body), [["A"], ["B", "C"]]);
  });

  test("ids follow the greatest overlap, not the group order", () => {
    const u = unit(session("s1", ["A", "B", "C"]), session("s2", ["D", "E"]));
    const body = splitBody(
      u,
      new Map([
        ["A", 1],
        ["D", 1],
        ["E", 1],
        ["B", 2],
        ["C", 2],
      ]),
    );
    assert.deepEqual(ids(body), ["s2", "s1"]);
  });

  test("groups are ordered by number", () => {
    const u = unit(session("s1", ["A"]), session("s2", ["B"]));
    const body = splitBody(
      u,
      new Map([
        ["A", 2],
        ["B", 1],
      ]),
    );
    assert.deepEqual(ids(body), ["s2", "s1"]);
  });

  test("canSplit needs two categories", () => {
    assert.equal(canSplit(unit(session("s1", ["A"]))), false);
    assert.equal(canSplit(unit(session("s1", ["A", "B"]))), true);
    assert.equal(
      canSplit(unit(session("s1", ["A"]), session("s2", ["B"]))),
      true,
    );
  });

  test("canSplit: a unit with two Durchgänge can always be regrouped", () => {
    // One category left, the other Durchgang emptied: it must be mergeable.
    assert.equal(canSplit(unit(session("s1", ["A"]), session("s2", []))), true);
  });

  test("showsNeeded: for a split unit or while any override is left", () => {
    assert.equal(showsNeeded(unit(session("s1", ["A", "B"]))), false);
    assert.equal(
      showsNeeded(unit(session("s1", ["A"]), session("s2", ["B"]))),
      true,
    );
    // Merged back to one Durchgang that keeps an override: it must stay
    // visible so it can be cleared.
    assert.equal(
      showsNeeded(unit(session("s1", ["A", "B"], { override_performance: 3 }))),
      true,
    );
    assert.equal(
      showsNeeded(unit(session("s1", ["A", "B"], { override_dismounts: 0 }))),
      true,
    );
  });

  test("needBody: empty inherits, else the integer; the others stay", () => {
    const s = session("s1", ["A"], {
      override_technical: 2,
      override_performance: null,
    });
    assert.deepEqual(needBody(s, "technical", ""), {
      id: "s1",
      needed_technical: null,
      needed_performance: null,
      needed_dismounts: null,
      reserve_technical: null,
      reserve_performance: null,
      reserve_dismounts: null,
    });
    assert.deepEqual(needBody(s, "performance", "3"), {
      id: "s1",
      needed_technical: 2,
      needed_performance: 3,
      needed_dismounts: null,
      reserve_technical: null,
      reserve_performance: null,
      reserve_dismounts: null,
    });
  });

  test("reserveBody sets one reserve override and keeps all others", () => {
    const s = session("s1", ["A"], {
      override_technical: 2,
      override_reserve_technical: 3,
    });
    assert.deepEqual(reserveBody(s, "dismounts", "0"), {
      id: "s1",
      needed_technical: 2,
      needed_performance: null,
      needed_dismounts: null,
      reserve_technical: 3,
      reserve_performance: null,
      reserve_dismounts: 0,
    });
    assert.equal(reserveBody(s, "technical", " ").reserve_technical, null);
  });
});

describe("jury sessions: Durchgang numbers", () => {
  test("whole numbers 1 to 9 are accepted", () => {
    assert.equal(sessionNumber("1"), 1);
    assert.equal(sessionNumber(" 9 "), 9);
  });

  test("anything else is refused", () => {
    for (const value of ["", "0", "10", "-1", "1.5", "a"]) {
      assert.equal(sessionNumber(value), null, value);
    }
  });

  test("numbers are ordered on save, so 7 before 3 does not matter", () => {
    const u = { kind: "heat", id: "u", sessions: [session("s1", ["A", "B"])] };
    const body = splitBody(
      u,
      new Map([
        ["A", 7],
        ["B", 3],
      ]),
    );
    assert.deepEqual(
      body.sessions.map((s) => s.category_ids),
      [["B"], ["A"]],
    );
  });
});

describe("jury sessions: ride warnings", () => {
  const at = "+002027-06-05T10:15:00.000000000Z";
  const time = formatTime(at);
  const judges = [
    { id: "j1", birthdate: "1990-01-01", firstname: "Max", lastname: "Müller" },
    {
      id: "j2",
      birthdate: "1990-01-01",
      firstname: "Erika",
      lastname: "Mustermann",
    },
  ];
  const conflict = (level, extra = {}) => ({
    level,
    blockTitle: "Einzel W Expert 1",
    blockStart: at,
    replacement: false,
    position: 0,
    text: `fährt in Einzel W Expert 1 (${time})`,
    ...extra,
  });
  const assign = (judge_id, session_id, task = "technical", seat = 1) => ({
    judge_id,
    unit_id: "u",
    session_id,
    task,
    seat,
  });
  const done = { needed_technical: 1, needed_performance: 0 };

  test("rideWarningLines names the assigned judge with the level", () => {
    const s = session("s1", ["A"], done);
    const unit = unitOf(s);
    const same = new Map([["j1", conflict("same")]]);
    assert.deepEqual(
      rideWarningLines(unit, s, [assign("j1", "s1")], judges, same),
      [
        {
          text: `Max Müller fährt in Einzel W Expert 1 (${time})`,
          level: "same",
        },
      ],
    );
    const adjacent = new Map([["j1", conflict("adjacent")]]);
    assert.equal(
      rideWarningLines(unit, s, [assign("j1", "s1")], judges, adjacent)[0]
        .level,
      "adjacent",
    );
    assert.deepEqual(
      rideWarningLines(unit, s, [assign("j2", "s1")], judges, same),
      [],
    );
  });

  test("a judge with two tasks warns once", () => {
    const s = session("s1", ["A"], done);
    const rides = new Map([["j1", conflict("same")]]);
    const lines = rideWarningLines(
      unitOf(s),
      s,
      [assign("j1", "s1"), assign("j1", "s1", "performance")],
      judges,
      rides,
    );
    assert.equal(lines.length, 1);
  });

  test("a split unit prefixes the Durchgang label; other Durchgänge give none", () => {
    const a = session("s1", ["EMU23", "EMU30"], done);
    const b = session("s2", ["EMU40"], done);
    const unit = unitOf(a, b);
    const rides = new Map([["j1", conflict("same")]]);
    const assignments = [assign("j1", "s1"), assign("j2", "s2")];
    assert.deepEqual(
      rideWarningLines(unit, a, assignments, judges, rides).map((l) => l.text),
      [`EMU23, EMU30: Max Müller fährt in Einzel W Expert 1 (${time})`],
    );
    assert.deepEqual(rideWarningLines(unit, b, assignments, judges, rides), []);
  });
});

describe("jury sessions: saving a split", () => {
  test("blocked while the judges are not loaded, and says why", () => {
    assert.match(splitBlocker(undefined, false), /werden noch geladen/);
    assert.match(splitBlocker(undefined, true), /nicht geladen/);
  });

  test("possible once loaded, also with no judges at all", () => {
    assert.equal(splitBlocker([[], [], { assignments: [] }], false), null);
  });
});
