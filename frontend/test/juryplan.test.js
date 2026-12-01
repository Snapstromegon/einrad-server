import assert from "node:assert/strict";
import { describe, test } from "vite-plus/test";
import {
  juryPlanUnavailableText,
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
});
