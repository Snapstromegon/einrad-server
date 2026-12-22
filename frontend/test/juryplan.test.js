import assert from "node:assert/strict";
import { describe, test } from "vite-plus/test";
import {
  juryPlanUnavailableText,
  adminJuryPlanSections,
  publicJuryPlanMatrix,
  publicJuryPlanSections,
} from "../src/ts/public-juryplan.ts";

const entry = (id, fields = {}) => {
  const assignment = {
    id,
    judge_id: "judge-1",
    session_id: "session-1",
    unit_kind: "heat",
    unit_id: "unit-1",
    unit_name: "Einzel weiblich U13",
    session_label: "",
    task: "performance",
    seat: 1,
    seat_label: "P1",
    day: "2027-06-01",
    block_title: "Vorlauf (09:00)",
    starts_at: "2027-06-01T09:00:00Z",
    ...fields.assignment,
  };
  return {
    judge_name: fields.judge_name ?? "Anna Muster",
    assignment,
  };
};

describe("public jury plan", () => {
  test("uses the requested unavailable message", () => {
    assert.equal(
      juryPlanUnavailableText,
      "Juryplan noch nicht veröffentlicht.",
    );
  });

  test("groups by category/session and task with seated judges", () => {
    const sections = publicJuryPlanSections([
      entry("p2", {
        judge_name: "Berta Muster",
        assignment: { seat: 2, seat_label: "P2" },
      }),
      entry("t1", {
        judge_name: "Clara Muster",
        assignment: { task: "technical", seat: 1, seat_label: "T1" },
      }),
      entry("p1"),
    ]);

    assert.equal(sections.length, 1);
    assert.equal(sections[0].name, "Einzel weiblich U13");
    assert.deepEqual(
      sections[0].tasks.map((task) => [
        task.name,
        task.seats.map((seat) => [seat.label, seat.judgeName]),
      ]),
      [
        ["Technik", [["T1", "Clara Muster"]]],
        [
          "Performance",
          [
            ["P1", "Anna Muster"],
            ["P2", "Berta Muster"],
          ],
        ],
        ["Abstieg", []],
      ],
    );
  });

  test("shows free seats up to each task's needed count", () => {
    const sections = publicJuryPlanSections(
      [entry("p1")],
      [
        {
          unit_id: "unit-1",
          session_id: "session-1",
          unit_name: "Einzel weiblich U13",
          session_label: "",
          needed_technical: 1,
          needed_performance: 3,
          needed_dismounts: 2,
        },
      ],
    );
    const performance = sections[0].tasks.find(
      (task) => task.key === "performance",
    );
    assert.deepEqual(
      performance.seats.map((seat) => [seat.label, seat.judgeName]),
      [
        ["P1", "Anna Muster"],
        ["P2", null],
        ["P3", null],
      ],
    );
  });

  test("lists reserves after the regular seats, numbered apart", () => {
    const sections = publicJuryPlanSections(
      [
        entry("p1"),
        entry("r1", {
          judge_name: "Max Müller",
          assignment: { seat: 1, seat_label: "Ersatz P1", reserve: true },
        }),
      ],
      [
        {
          unit_id: "unit-1",
          session_id: "session-1",
          unit_name: "Einzel weiblich U13",
          session_label: "",
          needed_technical: 0,
          needed_performance: 1,
          needed_dismounts: 0,
          reserve_technical: 1,
          reserve_performance: 1,
          reserve_dismounts: 0,
        },
      ],
    );
    const performance = sections[0].tasks.find(
      (task) => task.key === "performance",
    );
    assert.deepEqual(
      performance.seats.map((seat) => [seat.label, seat.judgeName]),
      [
        ["P1", "Anna Muster"],
        ["Ersatz P1", "Max Müller"],
      ],
    );
    const technical = sections[0].tasks.find(
      (task) => task.key === "technical",
    );
    assert.deepEqual(
      technical.seats.map((seat) => [seat.label, seat.judgeName]),
      [["Ersatz T1", null]],
    );
  });

  test("keeps categories/sessions separate and sorts their sections", () => {
    const sections = publicJuryPlanSections([
      entry("late", {
        assignment: {
          session_id: "session-2",
          unit_name: "Einzel weiblich U23",
          starts_at: "2027-06-01T12:00:00Z",
        },
      }),
      entry("early"),
    ]);
    assert.deepEqual(
      sections.map((section) => section.name),
      ["Einzel weiblich U13", "Einzel weiblich U23"],
    );
  });

  test("carries the judge's club name on the seat", () => {
    const [section] = publicJuryPlanSections([
      { ...entry("p1"), club_name: "RSV Musterstadt" },
    ]);
    const seat = section.tasks.find((task) => task.key === "performance")
      .seats[0];
    assert.equal(seat.clubName, "RSV Musterstadt");
  });
});

describe("public jury plan matrix", () => {
  const session = (id, name, needed) => ({
    unit_id: `unit-${id}`,
    session_id: `session-${id}`,
    unit_name: name,
    session_label: "",
    needed_technical: needed[0],
    needed_performance: needed[1],
    needed_dismounts: needed[2],
  });
  const at = (id, unit, fields) =>
    entry(id, {
      assignment: {
        unit_id: `unit-${unit}`,
        session_id: `session-${unit}`,
        unit_name: `Block ${unit}`,
        ...fields,
      },
    });

  test("sizes the seat columns by the day's largest block per task", () => {
    const sections = publicJuryPlanSections(
      [
        at("a", 1, {
          task: "technical",
          seat: 1,
          seat_label: "T1",
          starts_at: "2027-06-01T09:00:00Z",
        }),
        at("b", 2, {
          task: "technical",
          seat: 1,
          seat_label: "T1",
          starts_at: "2027-06-01T10:00:00Z",
        }),
      ],
      [session(1, "Block 1", [2, 1, 0]), session(2, "Block 2", [3, 1, 2])],
    );
    const [day] = publicJuryPlanMatrix(sections);
    assert.equal(day.day, "2027-06-01");
    assert.deepEqual(day.seatCounts, {
      technical: 3,
      performance: 1,
      dismounts: 2,
    });
    const [first, second] = day.blocks;
    assert.equal(first.name, "Block 1");
    const technical = first.tasks.find((task) => task.key === "technical");
    // Seats the block has, then "none" cells for the ones it lacks.
    assert.deepEqual(
      technical.cells.map((cell) => cell.kind),
      ["seat", "seat", "none"],
    );
    assert.deepEqual(
      first.tasks
        .find((task) => task.key === "dismounts")
        .cells.map((cell) => cell.kind),
      ["none", "none"],
    );
    assert.equal(technical.cells[0].seat.judgeName, "Anna Muster");
    assert.equal(
      second.tasks.find((task) => task.key === "technical").cells.length,
      3,
    );
  });

  test("keeps days apart and moves reserves out of the seat columns", () => {
    const sections = publicJuryPlanSections(
      [
        at("a", 1, { day: "2027-06-01" }),
        at("r", 1, {
          day: "2027-06-01",
          seat: 1,
          seat_label: "Ersatz P1",
          reserve: true,
        }),
        at("c", 2, {
          day: "2027-06-02",
          starts_at: "2027-06-02T09:00:00Z",
        }),
      ],
      [session(1, "Block 1", [0, 1, 0]), session(2, "Block 2", [0, 1, 0])],
    );
    const days = publicJuryPlanMatrix(sections);
    assert.deepEqual(
      days.map((day) => day.day),
      ["2027-06-01", "2027-06-02"],
    );
    const performance = days[0].blocks[0].tasks.find(
      (task) => task.key === "performance",
    );
    assert.equal(performance.cells.length, 1);
    assert.deepEqual(
      performance.reserves.map((seat) => seat.label),
      ["Ersatz P1"],
    );
  });

  test("places blocks without assignments by the session's day and start", () => {
    const sections = publicJuryPlanSections(
      [at("a", 1, { day: "2027-06-02", starts_at: "2027-06-02T09:00:00Z" })],
      [
        {
          ...session(1, "Block 1", [0, 1, 0]),
          day: "2027-06-02",
          starts_at: "2027-06-02T09:00:00Z",
        },
        {
          ...session(2, "Block 2", [0, 1, 0]),
          day: "2027-06-01",
          starts_at: "2027-06-01T10:00:00Z",
        },
        session(3, "Block 3", [0, 1, 0]),
      ],
    );
    const days = publicJuryPlanMatrix(sections);
    assert.deepEqual(
      days.map((day) => [day.day, day.blocks.map((block) => block.name)]),
      [
        ["2027-06-01", ["Block 2"]],
        ["2027-06-02", ["Block 1"]],
        [null, ["Block 3"]],
      ],
    );
  });
});

describe("admin jury plan as print sections", () => {
  const unit = (fields = {}) => ({
    id: "unit-1",
    name: "U15 Einzel",
    day: "2027-06-01",
    sessions: [
      {
        id: "session-1",
        needed_technical: 1,
        needed_performance: 1,
        needed_dismounts: 0,
        reserve_technical: 0,
        reserve_performance: 1,
        reserve_dismounts: 0,
        categories: [{ name: "U15" }],
      },
    ],
    ...fields,
  });
  const judge = {
    id: "judge-1",
    firstname: "Max",
    lastname: "Müller",
    club_name: "RSV Musterstadt",
  };
  const assignment = (fields) => ({
    id: "a1",
    judge_id: "judge-1",
    session_id: "session-1",
    unit_kind: "heat",
    unit_id: "unit-1",
    unit_name: "U15 Einzel",
    session_label: "",
    task: "technical",
    seat: 1,
    reserve: false,
    absent: false,
    seat_label: "T1",
    day: "2027-06-01",
    block_title: "Vorlauf",
    starts_at: "2027-06-01T09:00:00Z",
    ...fields,
  });

  test("takes names and clubs from the judges and sessions from the units", () => {
    const [section] = adminJuryPlanSections([unit()], [judge], {
      assignments: [assignment({})],
    });
    const technical = section.tasks.find((task) => task.key === "technical");
    assert.equal(technical.seats[0].judgeName, "Max Müller");
    assert.equal(technical.seats[0].clubName, "RSV Musterstadt");
    // Reserve seats of the unit show up as free reserves.
    const performance = section.tasks.find(
      (task) => task.key === "performance",
    );
    assert.deepEqual(
      performance.seats.map((seat) => seat.label),
      ["P1", "Ersatz P1"],
    );
    assert.equal(section.startsAt, "2027-06-01T09:00:00Z");
  });

  test("leaves out absent judges and places unassigned blocks by the unit's day", () => {
    const sections = adminJuryPlanSections([unit()], [judge], {
      assignments: [assignment({ absent: true })],
    });
    assert.equal(sections[0].day, "2027-06-01");
    const technical = sections[0].tasks.find(
      (task) => task.key === "technical",
    );
    assert.equal(technical.seats[0].judgeName, null);
  });

  test("leaves out the assignments of units that aren't shown", () => {
    const sections = adminJuryPlanSections([unit()], [judge], {
      assignments: [
        assignment({}),
        assignment({ id: "a2", unit_id: "unit-2", session_id: "session-2" }),
      ],
    });
    assert.deepEqual(
      sections.map((section) => section.key),
      ["unit-1:session-1"],
    );
  });
});

describe("double jury in the published plan", () => {
  const session = (session_id, unit_name, double_jury) => ({
    unit_id: `u-${session_id}`,
    session_id,
    unit_name,
    session_label: "",
    needed_technical: 2,
    needed_performance: 0,
    needed_dismounts: 0,
    double_jury,
  });
  const link = (position, offset_technical) => ({
    id: "link",
    position,
    offset_technical,
    offset_performance: 0,
    offset_dismounts: 0,
  });
  const sessions = [
    session("a", "E EW", link(1, 0)),
    { ...session("b", "JE EW", link(2, 5)), session_label: "EWU11" },
    session("c", "P EW", null),
  ];
  const sections = publicJuryPlanSections([], sessions);
  const of = (name) => sections.find((section) => section.name === name);

  test("continues the free seats and names the other sessions", () => {
    assert.deepEqual(
      of("JE EW").tasks[0].seats.map((seat) => seat.label),
      ["T6", "T7"],
    );
    assert.deepEqual(of("E EW").doubleJury, ["EWU11"]);
    assert.deepEqual(of("JE EW").doubleJury, ["E EW"]);
    const blocks = publicJuryPlanMatrix(sections)[0].blocks;
    assert.deepEqual(
      blocks.find((block) => block.name === "JE EW").doubleJury,
      ["E EW"],
    );
  });

  test("leaves a session outside a link as before", () => {
    assert.equal(of("P EW").doubleJury, undefined);
    assert.deepEqual(
      of("P EW").tasks[0].seats.map((seat) => seat.label),
      ["T1", "T2"],
    );
  });
});

test("the admin print names a partner it doesn't print", () => {
  const unit = (id, position) => ({
    id,
    name: id,
    sessions: [
      {
        id: `s-${id}`,
        needed_technical: 1,
        needed_performance: 0,
        needed_dismounts: 0,
        reserve_technical: 0,
        reserve_performance: 0,
        reserve_dismounts: 0,
        categories: [],
        double_jury: {
          id: "link",
          position,
          offset_technical: position - 1,
          offset_performance: 0,
          offset_dismounts: 0,
        },
      },
    ],
  });
  const units = [unit("Skipped", 1), unit("Shown", 2)];
  const sections = adminJuryPlanSections(units, [], { assignments: [] }, [
    units[1],
  ]);
  assert.deepEqual(
    sections.map((section) => [section.name, section.doubleJury]),
    [["Shown", ["Skipped"]]],
  );
});
