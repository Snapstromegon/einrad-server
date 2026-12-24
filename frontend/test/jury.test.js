import assert from "node:assert/strict";
import { describe, test } from "vite-plus/test";
import {
  ageOnStart,
  assignedDeployments,
  assignedLoad,
  loadLabel,
  overMaxWarnings,
  countDeployments,
  coverage,
  deploymentNote,
  obligationTone,
  planWarnings,
  reserveFor,
  reserveNotes,
  rideWarningLines,
  closedReason,
  shownUnits,
  rideReason,
  registrationNote,
  unitName,
  isJudgeRegistrationOpen,
  judgeRegistrationEnd,
  stillEdited,
} from "../src/ts/jury.ts";

const competition = (jury) => ({
  registration_start: "2026-11-20T00:00:00+01:00",
  registration_end: "2026-12-20T23:59:59+01:00",
  jury,
});

const rules = (registration_end = null) => ({
  min_age: 15,
  deployments_per_two_acts: 4,
  missing_deployment_fee: 7,
  registration_end,
});

describe("jury", () => {
  test("assignedDeployments sums deployments per distinct unit", () => {
    const units = [
      { id: "v", deployments: 2 },
      { id: "f", deployments: 1 },
    ];
    const a = (judge_id, unit_id, task = "technical") => ({
      judge_id,
      unit_id,
      task,
    });
    const load = assignedDeployments(units, [
      a("1", "v"),
      a("1", "v", "dismounts"),
      a("1", "f"),
      a("2", "gone"),
    ]);
    assert.equal(load.get("1"), 3);
    assert.equal(load.get("2") ?? 0, 0);
  });

  test("assignedLoad: equal to max is fine, one over is over, no max never warns", () => {
    const load = new Map([
      ["1", 4],
      ["2", 5],
    ]);
    assert.deepEqual(assignedLoad({ id: "1", max_deployments: 4 }, load), {
      assigned: 4,
      max: 4,
      over: false,
    });
    assert.deepEqual(assignedLoad({ id: "2", max_deployments: 4 }, load), {
      assigned: 5,
      max: 4,
      over: true,
    });
    assert.equal(assignedLoad({ id: "2", max_deployments: null }, load), null);
    assert.equal(assignedLoad({ id: "2" }, load), null);
    assert.deepEqual(assignedLoad({ id: "9", max_deployments: 4 }, load), {
      assigned: 0,
      max: 4,
      over: false,
    });
    assert.equal(loadLabel({ assigned: 6, max: 4 }), "6 / max. 4");
  });

  test("overMaxWarnings lists each judge over their max. Einsätze once", () => {
    const units = [
      { id: "v", deployments: 2 },
      { id: "f", deployments: 1 },
      { id: "w", deployments: 2 },
    ];
    const a = (judge_id, unit_id, task = "technical") => ({
      judge_id,
      unit_id,
      task,
    });
    const erika = (max_deployments) => ({
      id: "1",
      firstname: "Erika",
      lastname: "Mustermann",
      max_deployments,
    });
    const five = [a("1", "v"), a("1", "w"), a("1", "f")];
    assert.deepEqual(overMaxWarnings(five, [erika(4)], units), [
      "Erika Mustermann über max. Einsätze (5 / max. 4)",
    ]);
    assert.deepEqual(overMaxWarnings(five, [erika(5)], units), []);
    const max = { id: "2", firstname: "Max", lastname: "Müller" };
    assert.deepEqual(
      overMaxWarnings(
        [a("2", "v"), a("2", "w"), a("2", "f")],
        [{ ...max, max_deployments: null }],
        units,
      ),
      [],
    );
    const twice = [a("1", "v"), a("1", "v", "dismounts")];
    assert.deepEqual(overMaxWarnings(twice, [erika(2)], units), []);
    assert.deepEqual(overMaxWarnings(twice, [erika(1)], units), [
      "Erika Mustermann über max. Einsätze (2 / max. 1)",
    ]);
    assert.deepEqual(overMaxWarnings([a("9", "v")], [erika(1)], units), []);
    assert.deepEqual(
      overMaxWarnings(
        [a("1", "v"), a("2", "v")],
        [
          { ...erika(1), id: "1" },
          { ...max, max_deployments: 1 },
        ],
        units,
      ),
      [
        "Max Müller über max. Einsätze (2 / max. 1)",
        "Erika Mustermann über max. Einsätze (2 / max. 1)",
      ],
    );
  });

  test("the judge registration ends with the registration by default", () => {
    assert.equal(
      judgeRegistrationEnd(competition(rules())),
      "2026-12-20T23:59:59+01:00",
    );
    assert.equal(
      judgeRegistrationEnd(competition(rules("2027-01-10T23:59:59+01:00"))),
      "2027-01-10T23:59:59+01:00",
    );
    assert.equal(judgeRegistrationEnd(null), null);
  });

  test("isJudgeRegistrationOpen follows its own deadline", () => {
    const after = Date.parse("2026-12-24T12:00:00+01:00");
    assert.ok(!isJudgeRegistrationOpen(competition(rules()), after));
    assert.ok(
      isJudgeRegistrationOpen(
        competition(rules("2027-01-10T23:59:59+01:00")),
        after,
      ),
    );
    const before = Date.parse("2026-11-01T12:00:00+01:00");
    assert.ok(!isJudgeRegistrationOpen(competition(rules()), before));
    assert.ok(!isJudgeRegistrationOpen(null, after));
  });

  test("ageOnStart counts whole years on the first competition day", () => {
    const start = { start_date: "2027-06-05" };
    assert.equal(ageOnStart("2012-06-05T00:00:00.000Z", start), 15);
    assert.equal(ageOnStart("2012-06-06T00:00:00.000Z", start), 14);
    assert.equal(ageOnStart("2012-06-06T00:00:00.000Z", null), null);
  });

  test("coverage counts trained and untrained judges per jury unit and task", () => {
    const start = { start_date: "2027-06-05" };
    const judge = (birthdate, is_trained, registrations) => ({
      birthdate,
      is_trained,
      registrations: registrations.map(([unit_id, task]) => ({
        unit_id,
        task,
      })),
    });
    const judges = [
      judge("1990-01-01T00:00:00.000Z", true, [
        ["a", "technical"],
        ["a", "performance"],
        ["b", "technical"],
      ]),
      // 15 on the first day.
      judge("2012-01-01T00:00:00.000Z", true, [["a", "technical"]]),
      judge("2014-01-01T00:00:00.000Z", false, [["a", "dismounts"]]),
    ];
    const result = coverage(
      [{ id: "a" }, { id: "b" }, { id: "c" }],
      judges,
      start,
    );
    assert.deepEqual(result.get("a"), {
      technical: { trained: 2, untrained: 0 },
      performance: { trained: 1, untrained: 0 },
      dismounts: { trained: 0, untrained: 1 },
      fifteen: 1,
    });
    assert.deepEqual(result.get("b").technical, { trained: 1, untrained: 0 });
    assert.equal(result.get("c").fifteen, 0);
  });

  test("planWarnings flags missing judges and too many 15-year-olds", () => {
    const start = { start_date: "2027-06-05" };
    const unit = { id: "a", sessions: [{ id: "s" }] };
    const session = {
      id: "s",
      categories: [{ name: "EMU23" }],
      needed_technical: 2,
      needed_performance: 1,
      needed_dismounts: 0,
    };
    const judges = [
      { id: "1", birthdate: "2012-01-01T00:00:00.000Z" },
      { id: "2", birthdate: "2012-01-01T00:00:00.000Z" },
      { id: "3", birthdate: "2012-01-01T00:00:00.000Z" },
      { id: "4", birthdate: "2012-01-01T00:00:00.000Z" },
      { id: "5", birthdate: "1990-01-01T00:00:00.000Z" },
    ];
    const assign = (judge_id, task, session_id = "s", seat = 1) => ({
      judge_id,
      unit_id: "a",
      session_id,
      task,
      seat,
    });
    assert.deepEqual(
      planWarnings(
        unit,
        session,
        [assign("5", "technical"), assign("1", "technical", "other")],
        judges,
        start,
      ),
      ["2 Plätze unbesetzt (T2, P1)"],
    );
    assert.deepEqual(
      planWarnings(
        unit,
        session,
        ["1", "2", "3", "4"].map((id, i) =>
          assign(id, i < 2 ? "technical" : "performance", "s", (i % 2) + 1),
        ),
        judges,
        start,
      ),
      ["4 JurorInnen sind 15 (höchstens 3)"],
    );
  });

  test("planWarnings: an absent judge leaves the seat empty, reserves are no regular seats", () => {
    const unit = { id: "a", sessions: [{ id: "s" }] };
    const session = {
      id: "s",
      categories: [{ name: "EMU23" }],
      needed_technical: 2,
      needed_performance: 0,
      needed_dismounts: 0,
      reserve_technical: 1,
    };
    const assign = (judge_id, seat, extra = {}) => ({
      judge_id,
      unit_id: "a",
      session_id: "s",
      task: "technical",
      seat,
      ...extra,
    });
    const judges = [{ id: "1", birthdate: "1990-01-01T00:00:00.000Z" }];
    // T1 is absent, a reserve sits on reserve seat 1 (not on T1): T1 and T2 are empty.
    assert.deepEqual(
      planWarnings(
        unit,
        session,
        [
          assign("1", 1, { absent: true, reserve: false }),
          assign("2", 1, { reserve: true, absent: false }),
        ],
        judges,
        { start_date: "2027-06-05" },
      ),
      ["2 Plätze unbesetzt (T1, T2)"],
    );
  });

  test("reserveNotes: an empty reserve seat is a note, not a warning", () => {
    const unit = { sessions: [{ id: "s" }] };
    const session = {
      id: "s",
      categories: [{ name: "EMU23" }],
      reserve_technical: 1,
      reserve_performance: 2,
      reserve_dismounts: 0,
    };
    const reserve = (task, seat, absent = false) => ({
      judge_id: `j${task}${seat}`,
      session_id: "s",
      task,
      seat,
      reserve: true,
      absent,
    });
    assert.deepEqual(reserveNotes(unit, session, []), [
      "Ersatz T unbesetzt",
      "Ersatz P unbesetzt (2 Plätze)",
    ]);
    assert.deepEqual(
      reserveNotes(unit, session, [
        reserve("technical", 1),
        reserve("performance", 1),
        reserve("performance", 2, true),
      ]),
      ["Ersatz P unbesetzt"],
    );
    assert.equal(reserveFor({}, "technical"), 0);
    assert.equal(reserveFor(session, "performance"), 2);
  });

  test("an absent judge produces no ride warning and no load", () => {
    const unit = { sessions: [{ id: "s" }] };
    const session = { id: "s", categories: [{ name: "EMU23" }] };
    const judges = [{ id: "1", firstname: "Max", lastname: "Müller" }];
    const rides = new Map([
      ["1", { text: "fährt in EMU23 (10:15)", level: "same" }],
    ]);
    const row = (absent) => ({
      judge_id: "1",
      session_id: "s",
      unit_id: "v",
      absent,
    });
    assert.equal(
      rideWarningLines(unit, session, [row(false)], judges, rides).length,
      1,
    );
    assert.equal(
      rideWarningLines(unit, session, [row(true)], judges, rides).length,
      0,
    );
    const units = [{ id: "v", deployments: 2 }];
    assert.equal(assignedDeployments(units, [row(false)]).get("1"), 2);
    assert.equal(assignedDeployments(units, [row(true)]).get("1"), undefined);
  });

  test("a judge in two Durchgänge of one unit counts once", () => {
    const units = [{ id: "v", deployments: 2 }];
    const assignments = [
      { judge_id: "1", unit_id: "v", session_id: "s1", task: "technical" },
      { judge_id: "1", unit_id: "v", session_id: "s2", task: "performance" },
    ];
    assert.equal(assignedDeployments(units, assignments).get("1"), 2);
    const erika = (max_deployments) => ({
      id: "1",
      firstname: "Erika",
      lastname: "Mustermann",
      max_deployments,
    });
    assert.deepEqual(overMaxWarnings(assignments, [erika(2)], units), []);
    assert.deepEqual(overMaxWarnings(assignments, [erika(1)], units), [
      "Erika Mustermann über max. Einsätze (2 / max. 1)",
    ]);
  });

  test("deploymentNote explains what of a judge's Einsätze counts", () => {
    const judge = (is_trained, registered, counted, max = null) => ({
      is_trained,
      registered_deployments: registered,
      counted_deployments: counted,
      max_deployments: max,
    });
    assert.equal(deploymentNote(judge(true, 3, 3)), "");
    assert.equal(
      deploymentNote(judge(true, 4, 2, 2)),
      "nur Technik/Performance zählen, max. 2",
    );
    assert.equal(
      deploymentNote(judge(true, 2, 1)),
      "nur Technik/Performance zählen",
    );
    assert.equal(deploymentNote(judge(true, 2, 2, 5)), "");
    assert.equal(
      deploymentNote(judge(false, 2, 0)),
      "zählt nicht (nicht geschult)",
    );
  });

  test("countDeployments excludes dismount-only categories and caps the rest", () => {
    const categories = [
      { id: "vorlauf", deployments: 2 },
      { id: "finale", deployments: 1 },
      { id: "gruppe", deployments: 2 },
    ];
    // Two tasks in the heat count once.
    const ticked = [
      "vorlauf:technical",
      "vorlauf:performance",
      "vorlauf:dismounts",
      "finale:technical",
      "gruppe:dismounts",
    ];
    assert.deepEqual(countDeployments(categories, ticked, true, null), {
      registered: 5,
      counted: 3,
    });
    assert.deepEqual(countDeployments(categories, ticked, true, 2), {
      registered: 5,
      counted: 2,
    });
    assert.deepEqual(
      countDeployments(categories, ["gruppe:dismounts"], true, null),
      {
        registered: 2,
        counted: 0,
      },
    );
    assert.deepEqual(
      countDeployments(categories, ["gruppe:dismounts"], false, null),
      {
        registered: 2,
        counted: 0,
      },
    );
    assert.deepEqual(countDeployments(categories, [], true, null), {
      registered: 0,
      counted: 0,
    });
  });

  test("obligationTone colours the Einsätze against the obligation", () => {
    assert.equal(obligationTone(0, 28), "none");
    assert.equal(obligationTone(15, 28), "below");
    assert.equal(obligationTone(28, 28), "met");
    assert.equal(obligationTone(30, 28), "met");
  });

  test("shownUnits hides skipped Vorläufe unless asked for", () => {
    const open = { id: "v", registrable: true, skipped: false };
    const skipped = { id: "s", registrable: false, skipped: true };
    // Only its registration is closed: it still takes place.
    const closed = { id: "f", registrable: false, skipped: false };
    const units = [open, skipped, closed];
    assert.deepEqual(shownUnits(units, false), [open, closed]);
    assert.deepEqual(shownUnits(units, true), units);
  });

  test("closedReason names why a unit takes no registrations", () => {
    assert.equal(closedReason({ registrable: true, skipped: false }), null);
    assert.equal(
      closedReason({ registrable: false, skipped: true }),
      "Vorlauf entfällt",
    );
    // A final, or a Vorlauf the jury lead switched off, is not "entfällt".
    assert.equal(
      closedReason({ registrable: false, skipped: false }),
      "Anmeldung geschlossen",
    );
  });

  test("unitName tells a heat's Vorlauf from a final", () => {
    assert.equal(
      unitName({
        kind: "heat",
        name: "Einzel männlich – Expert 1 (U17–U21)",
      }),
      "Einzel männlich – Expert 1 (U17–U21) · Vorlauf",
    );
    assert.equal(
      unitName({ kind: "final", name: "Finale Einzel männlich Expert" }),
      "Finale Einzel männlich Expert",
    );
    assert.equal(unitName({ kind: "final", name: "KGU15" }), "KGU15 Finale");
  });

  test("rideReason names the category and the replacement", () => {
    assert.equal(
      rideReason({ category: "EWU13", replacement: false }),
      "fährt in EWU13",
    );
    assert.equal(
      rideReason({ category: "KGU15", replacement: true }),
      "fährt in KGU15 als Ersatzfahrer",
    );
  });

  test("registrationNote says why a registration needs the jury lead", () => {
    const open = { registrable: true, skipped: false };
    const skipped = { registrable: false, skipped: true };
    const ride = { category: "EWU13", replacement: false };
    // Closed only.
    assert.equal(
      registrationNote({ flagged: true, conflict: null }, skipped),
      "Vorlauf entfällt",
    );
    assert.equal(
      registrationNote(
        { flagged: true },
        { registrable: false, skipped: false },
      ),
      "Anmeldung geschlossen",
    );
    // Ride only.
    assert.equal(
      registrationNote({ flagged: false, conflict: ride }, open),
      "fährt in EWU13",
    );
    assert.equal(
      registrationNote(
        { flagged: false, conflict: { category: "KGU15", replacement: true } },
        open,
      ),
      "fährt in KGU15 als Ersatzfahrer",
    );
    // Both, and a flagged one whose unit is gone.
    assert.equal(
      registrationNote({ flagged: true, conflict: ride }, skipped),
      "Vorlauf entfällt; fährt in EWU13",
    );
    assert.equal(
      registrationNote({ flagged: true, conflict: ride }),
      "Anmeldung geschlossen; fährt in EWU13",
    );
    // Neither.
    assert.equal(
      registrationNote({ flagged: false, conflict: null }, open),
      null,
    );
    assert.equal(registrationNote({ flagged: false }), null);
  });
});

test("an edit ends when its unit is gone", () => {
  const units = [{ id: "a" }, { id: "b" }];
  assert.equal(stillEdited("b", units), "b");
  assert.equal(stillEdited("c", units), null);
  assert.equal(stillEdited(null, units), null);
});
