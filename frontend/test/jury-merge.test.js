import assert from "node:assert/strict";
import { describe, test } from "vite-plus/test";
import {
  canTake,
  chooseSeat,
  fillSeats,
  mergeBody,
  mergeTargets,
  unseated,
} from "../src/ts/jury-merge.ts";

const counts = {
  needed_technical: 2,
  needed_performance: 2,
  needed_dismounts: 1,
  reserve_technical: 1,
  reserve_performance: 0,
  reserve_dismounts: 0,
};
const session = (id, categories, extra = {}) => ({
  id,
  categories: categories.map((c) => ({ id: c, name: c })),
  ...counts,
  ...extra,
});
const judges = ["max", "erika", "anna", "jonas"].map((id) => ({
  id,
  firstname: id,
  lastname: "X",
  club_name: "RV Nord",
  is_trained: id !== "jonas",
}));
const at = (session_id, judge_id, task, seat, extra = {}) => ({
  id: `${session_id}-${judge_id}`,
  session_id,
  judge_id,
  task,
  seat,
  reserve: false,
  absent: false,
  ...extra,
});
const unit = {
  kind: "heat",
  id: "u",
  ...counts,
  sessions: [session("s1", ["A"]), session("s2", ["B"]), session("s3", ["C"])],
};
const body = (...sessions) => ({ kind: "heat", id: "u", sessions });
const allIntoFirst = body({ id: "s1", category_ids: ["A", "B", "C"] });
const targetOf = (...assignments) =>
  mergeTargets(unit, allIntoFirst, assignments, judges)[0];

describe("jury merge", () => {
  test("a pure split asks nothing", () => {
    const split = body(
      { id: "s1", category_ids: ["A"] },
      { id: "s2", category_ids: ["B"] },
      { id: "s3", category_ids: ["C"] },
    );
    const max = at("s1", "max", "technical", 1);
    assert.deepEqual(mergeTargets(unit, split, [max], judges), []);
  });

  test("merging Durchgänge without anybody asks nothing", () => {
    assert.equal(targetOf(at("s1", "max", "technical", 1)), undefined);
  });

  test("fills from the first seat, one Durchgang after the other", () => {
    const target = targetOf(
      at("s3", "anna", "technical", 1),
      at("s2", "erika", "technical", 1),
      at("s1", "max", "technical", 2),
    );
    assert.equal(target.name, "A, B, C");
    assert.deepEqual(
      target.judges.map((j) => [j.name, j.from]),
      [
        ["max X", "A T2"],
        ["erika X", "B T1"],
        ["anna X", "C T1"],
      ],
    );
    const seating = fillSeats(target);
    assert.deepEqual(Object.fromEntries(seating), {
      "technical:false:1": "max",
      "technical:false:2": "erika",
    });
    assert.deepEqual(
      unseated(target, seating).map((j) => j.id),
      ["anna"],
    );
  });

  test("a judge of several Durchgänge gets one seat, the next task if full", () => {
    const target = targetOf(
      at("s1", "erika", "dismounts", 1),
      at("s2", "max", "dismounts", 1),
      at("s3", "max", "technical", 1),
    );
    assert.equal(target.judges[1].from, "B A1, C T1");
    assert.deepEqual(Object.fromEntries(fillSeats(target)), {
      "dismounts:false:1": "erika",
      "technical:false:1": "max",
    });
  });

  test("reserves fill the reserve seats", () => {
    const target = targetOf(
      at("s2", "erika", "technical", 1, { reserve: true }),
    );
    assert.equal(target.judges[0].from, "B Ersatz T1");
    assert.deepEqual(Object.fromEntries(fillSeats(target)), {
      "technical:true:1": "erika",
    });
  });

  test("choosing replaces, changes seats within a task, or frees", () => {
    const target = targetOf(
      at("s1", "max", "technical", 1),
      at("s1", "erika", "technical", 2),
      at("s2", "anna", "technical", 1),
      at("s2", "jonas", "dismounts", 1),
    );
    const start = fillSeats(target);
    const [t1, t2, p1] = [
      "technical:false:1",
      "technical:false:2",
      "performance:false:1",
    ];
    const seats = (seating) => [t1, t2, p1].map((k) => seating.get(k));
    assert.deepEqual(seats(start), ["max", "erika", undefined]);
    // Somebody without a seat replaces.
    assert.deepEqual(seats(chooseSeat(target, start, t1, "anna")), [
      "anna",
      "erika",
      undefined,
    ]);
    // Two of a task change seats.
    assert.deepEqual(seats(chooseSeat(target, start, t1, "erika")), [
      "erika",
      "max",
      undefined,
    ]);
    // To another task: the old seat becomes free.
    assert.deepEqual(seats(chooseSeat(target, start, p1, "max")), [
      undefined,
      "erika",
      "max",
    ]);
    assert.deepEqual(seats(chooseSeat(target, start, t2, null)), [
      "max",
      undefined,
      undefined,
    ]);
    assert.deepEqual(seats(start), ["max", "erika", undefined]);
  });

  test("untrained people only take dismounts, or what they do already", () => {
    const { judges: people } = targetOf(
      at("s2", "jonas", "dismounts", 1),
      at("s2", "max", "dismounts", 2),
    );
    const [jonas, max] = people;
    assert.equal(canTake(jonas, "technical"), false);
    assert.equal(canTake(jonas, "dismounts"), true);
    assert.equal(canTake(max, "technical"), true);
    const already = targetOf(at("s2", "jonas", "technical", 1)).judges[0];
    assert.equal(canTake(already, "technical"), true);
    assert.equal(canTake(already, "performance"), false);
  });

  test("everyone is either kept once, on the chosen seat, or deleted", () => {
    const target = targetOf(
      at("s1", "max", "technical", 1),
      at("s2", "max", "performance", 1),
      at("s2", "anna", "technical", 1),
      at("s1", "erika", "technical", 2, { absent: true }),
      at("s3", "erika", "technical", 1, { absent: true }),
    );
    assert.deepEqual(target.absent, [
      { id: "s3-erika", name: "erika X", club: "RV Nord" },
    ]);
    const start = fillSeats(target);
    const seating = chooseSeat(
      target,
      chooseSeat(target, start, "performance:false:2", "max"),
      "technical:false:2",
      null,
    );
    assert.deepEqual(mergeBody([{ target, seating }]), {
      keep_assignments: [
        { id: "s2-max", task: "performance", reserve: false, seat: 2 },
      ],
      // Erika's absence in the remaining Durchgang is not touched.
      delete_assignments: [
        { id: "s1-max", absent: false },
        { id: "s2-anna", absent: false },
        { id: "s3-erika", absent: true },
      ],
    });
  });

  test("the seats are the remaining Durchgang's, or the unit's for a new one", () => {
    const wide = {
      ...unit,
      sessions: [
        session("s1", ["A"], { needed_technical: 5 }),
        session("s2", ["B"]),
      ],
    };
    const max = at("s2", "max", "technical", 1);
    const technical = (id) =>
      mergeTargets(
        wide,
        body({ id, category_ids: ["A", "B"] }),
        [max],
        judges,
      )[0].seats.filter((s) => s.task === "technical" && !s.reserve).length;
    assert.equal(technical("s1"), 5);
    assert.equal(technical(undefined), 2);
  });

  test("goes to the group with most of the categories, the earliest on a tie", () => {
    const u = {
      ...unit,
      sessions: [session("s1", ["A", "B", "C", "D"]), session("s2", ["E"])],
    };
    const names = (...sessions) =>
      mergeTargets(
        u,
        body(...sessions),
        [at("s1", "max", "technical", 1)],
        judges,
      ).map((t) => `${t.name}: ${t.judges[0].from}`);
    assert.deepEqual(
      names(
        { category_ids: ["A"] },
        { id: "s2", category_ids: ["B", "C", "E"] },
        { category_ids: ["D"] },
      ),
      ["B, C, E: A/B/C/D T1"],
    );
    assert.deepEqual(
      names(
        { category_ids: ["A", "B"] },
        { id: "s2", category_ids: ["C", "D", "E"] },
      ),
      ["A, B: A/B/C/D T1"],
    );
  });
});
