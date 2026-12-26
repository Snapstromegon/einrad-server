import assert from "node:assert/strict";
import { describe, test } from "vite-plus/test";
import {
  deletions,
  initialMerge,
  keeps,
  mergeAsks,
  mergeRows,
  mergeSummary,
  toggleMerge,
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
const rowsOf = (...assignments) =>
  mergeRows(unit, allIntoFirst, assignments, judges);
/** Where everyone sits, or why not. */
const result = (state) =>
  Object.fromEntries(
    [...state].map(([id, s]) => [id, s.seat ?? s.blocked ?? "unwanted"]),
  );

describe("jury merge", () => {
  test("a pure split touches nobody", () => {
    const split = body(
      { id: "s1", category_ids: ["A"] },
      { id: "s2", category_ids: ["B"] },
      { id: "s3", category_ids: ["C"] },
    );
    assert.deepEqual(
      mergeRows(unit, split, [at("s1", "max", "technical", 1)], judges),
      [],
    );
  });

  test("lists both Durchgänge, who stays first", () => {
    const rows = rowsOf(
      at("s2", "erika", "technical", 1),
      at("s1", "max", "technical", 1),
    );
    assert.deepEqual(
      rows.map((r) => [r.judge_name, r.from, r.stays]),
      [
        ["max X", "A · T1", true],
        ["erika X", "B · T1", false],
      ],
    );
    assert.deepEqual(result(initialMerge(rows)), {
      "s1-max": 1,
      "s2-erika": 2,
    });
  });

  test("asks only when somebody moves or is deleted", () => {
    assert.equal(mergeAsks(rowsOf(at("s1", "max", "technical", 1))), false);
    assert.equal(mergeAsks(rowsOf(at("s2", "max", "technical", 1))), true);
  });

  test("moving judges keep a free seat", () => {
    const rows = rowsOf(at("s2", "max", "technical", 2));
    assert.deepEqual(result(initialMerge(rows)), { "s2-max": 2 });
  });

  test("without a free seat a judge is left out until someone is unticked", () => {
    const rows = rowsOf(
      at("s1", "max", "technical", 1),
      at("s1", "erika", "technical", 2),
      at("s2", "anna", "technical", 2),
    );
    const full = initialMerge(rows);
    assert.deepEqual(result(full), {
      "s1-max": 1,
      "s1-erika": 2,
      "s2-anna": "full",
    });
    assert.deepEqual(deletions(full), [{ id: "s2-anna", reason: "full" }]);
    assert.equal(toggleMerge(full, rows, "s2-anna"), full);

    const freed = toggleMerge(full, rows, "s1-max");
    assert.deepEqual(result(freed), {
      "s1-max": "unwanted",
      "s1-erika": 2,
      "s2-anna": 1,
    });
    assert.deepEqual(keeps(freed), [
      { id: "s1-erika", seat: 2 },
      { id: "s2-anna", seat: 1 },
    ]);
    assert.deepEqual(result(toggleMerge(freed, rows, "s1-max")), result(full));
  });

  test("a judge in both Durchgänge gets one seat, the other when unticked", () => {
    const rows = rowsOf(
      at("s1", "max", "technical", 1),
      at("s2", "max", "performance", 1),
    );
    const state = initialMerge(rows);
    assert.deepEqual(result(state), { "s1-max": 1, "s2-max": "duplicate" });
    assert.deepEqual(result(toggleMerge(state, rows, "s1-max")), {
      "s1-max": "unwanted",
      "s2-max": 1,
    });
  });

  test("a judge left out for lack of a seat doesn't block their other one", () => {
    const rows = rowsOf(
      at("s1", "erika", "dismounts", 1),
      at("s2", "max", "dismounts", 1),
      at("s3", "max", "technical", 1),
    );
    assert.deepEqual(result(initialMerge(rows)), {
      "s1-erika": 1,
      "s2-max": "full",
      "s3-max": 1,
    });
  });

  test("reserve seats are numbered apart", () => {
    const rows = rowsOf(
      at("s1", "max", "technical", 1),
      at("s2", "erika", "technical", 1, { reserve: true }),
    );
    assert.equal(rows[1].from, "B · Ersatz T1");
    assert.deepEqual(result(initialMerge(rows)), {
      "s1-max": 1,
      "s2-erika": 1,
    });
  });

  test("an absence is deleted with a removed Durchgang, not in the remaining one", () => {
    const rows = rowsOf(
      at("s1", "max", "technical", 1, { absent: true }),
      at("s2", "erika", "technical", 1, { absent: true }),
    );
    const state = initialMerge(rows);
    assert.deepEqual(deletions(state), [{ id: "s2-erika", reason: "absent" }]);
    assert.equal(toggleMerge(state, rows, "s2-erika"), state);
  });

  test("the seats are the target's own, or the unit's for a new Durchgang", () => {
    const wide = {
      ...unit,
      sessions: [
        session("s1", ["A"], { needed_technical: 5 }),
        session("s2", ["B"]),
      ],
    };
    const max = at("s2", "max", "technical", 1);
    const into = (id) =>
      mergeRows(wide, body({ id, category_ids: ["A", "B"] }), [max], judges)[0]
        .seat_count;
    assert.equal(into("s1"), 5);
    assert.equal(into(undefined), 2);
  });

  test("goes to the group with most of the categories, the earliest on a tie", () => {
    const u = {
      ...unit,
      sessions: [session("s1", ["A", "B", "C", "D"]), session("s2", ["E"])],
    };
    const target = (...sessions) =>
      mergeRows(
        u,
        body(...sessions),
        [at("s1", "max", "technical", 1)],
        judges,
      )[0].target_index;
    assert.equal(
      target(
        { category_ids: ["A"] },
        { id: "s2", category_ids: ["B", "C", "E"] },
        { category_ids: ["D"] },
      ),
      1,
    );
    assert.equal(
      target(
        { category_ids: ["A", "B"] },
        { id: "s2", category_ids: ["C", "D", "E"] },
      ),
      0,
    );
  });

  test("the summary counts who stays, comes and goes", () => {
    const rows = rowsOf(
      at("s1", "max", "technical", 1),
      at("s1", "erika", "technical", 2),
      at("s2", "anna", "technical", 1),
      at("s2", "jonas", "performance", 1),
    );
    const state = initialMerge(rows);
    assert.equal(
      mergeSummary(rows, state),
      "2 bleiben, 1 kommt dazu, 1 wird gelöscht.",
    );
    assert.equal(
      mergeSummary(rows, toggleMerge(state, rows, "s1-max")),
      "1 bleibt, 2 kommen dazu, 1 wird gelöscht.",
    );
  });
});
