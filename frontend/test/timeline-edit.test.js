import { describe, test } from "vite-plus/test";
import assert from "node:assert/strict";
import { dropAt, flowId, plan } from "../src/ts/timeline-edit";

const DAY1 = new Date(2027, 1, 12, 9).toISOString();

const entry = (id, more = {}) => ({
  id,
  kind: "custom",
  label: `E${id}`,
  duration_seconds: 600,
  internal: false,
  earliest_start_time: null,
  ...more,
});

const act = (id, status = "Planned") => ({ Act: { id, status } });
const pause = (id, status = "Planned") => ({
  Break: { id, status, label: "Pause", duration_seconds: 300 },
});

/** Entries as `list_timeplan` has them, their items as the prediction. */
const data = (entries, items = {}) => ({
  entries,
  items: entries.map((e) => ({
    id: e.id,
    status: items[e.id]?.status ?? "Planned",
    timeplan_entry: items[e.id]?.slots
      ? { Acts: { slots: items[e.id].slots, ...items[e.id] } }
      : { Custom: {} },
  })),
});

const three = () => [
  entry(1, { earliest_start_time: DAY1 }),
  entry(2),
  entry(3),
];

describe("editing entries", () => {
  test("a move is one command; the server decides", () => {
    const planned = plan({ type: "move", id: 2, before: null }, data(three()));
    assert.deepEqual(planned.step, {
      command: "moveTimeplanEntry",
      body: { id: 2, before_id: null, opens_day: false },
    });
  });

  test("nothing is added in front of what has begun", () => {
    const begun = data(three(), { 2: { status: "Started" } });
    const add = (after) => plan({ type: "add", after, entry: {} }, begun);
    assert.ok(add(1).refusal);
    assert.ok(add(2).step);
    assert.ok(add(null).step);
  });

  test("sends every field back as loaded, but the changed ones", () => {
    const entries = [entry(1, { internal: true, earliest_start_time: DAY1 })];
    const { step } = plan(
      { type: "edit", id: 1, changes: { label: "Neu" } },
      data(entries),
    );
    assert.equal(step.body.label, "Neu");
    assert.equal(step.body.internal, true);
    assert.equal(step.body.earliest_start_time, DAY1);
    assert.equal(step.body.duration_seconds, 600);
  });

  test("what has begun or is gone meanwhile is not deleted", () => {
    const begun = data(three(), { 2: { status: "Started" } });
    assert.ok(plan({ type: "delete", id: 2 }, begun).refusal);
    assert.ok(plan({ type: "delete", id: 9 }, begun).refusal);
    assert.equal(
      plan({ type: "delete", id: 3 }, begun).step.command,
      "deleteTimeplanEntry",
    );
  });
});

describe("moving starts", () => {
  const blocks = () =>
    data([entry(1, { kind: "acts" }), entry(2, { kind: "acts" })], {
      1: { status: "Started", slots: [act("a", "Ended"), act("b"), pause(7)] },
      2: { slots: [act("c")] },
    });
  const move = (from, slot, to, before) =>
    plan({ type: "move-slot", from, slot, to, before }, blocks());

  test("orders the target block", () => {
    const { step } = move(1, "break:7", 1, "act:b");
    assert.deepEqual(
      step.body.slots.map((s) => s.Act?.act_id ?? s.Break.id),
      ["a", 7, "b"],
    );
  });

  test("takes an act into another block", () => {
    const { step } = move(1, "act:b", 2, null);
    assert.equal(step.body.timeplan_id, 2);
    assert.deepEqual(
      step.body.slots.map((s) => s.Act.act_id),
      ["c", "b"],
    );
  });

  test("keeps what has begun in place and breaks in their block", () => {
    assert.ok(move(1, "act:a", 2, null).refusal);
    assert.ok(move(1, "act:b", 1, "act:a").refusal);
    assert.ok(move(1, "break:7", 2, null).refusal);
  });

  test("changes and drops breaks by leaving the rest as it is", () => {
    const { step: edit } = plan(
      {
        type: "edit-break",
        block: 1,
        slot: "break:7",
        label: "Eis",
        seconds: 60,
      },
      blocks(),
    );
    assert.deepEqual(edit.body.slots[2], {
      Break: { id: 7, label: "Eis", duration_seconds: 60 },
    });
    const { step: drop } = plan(
      { type: "delete-break", block: 1, slot: "break:7" },
      blocks(),
    );
    assert.equal(drop.body.slots.length, 2);
  });

  test("a break saved as it was plans nothing", () => {
    const { Break } = pause(7);
    const save = (label, seconds) =>
      plan(
        { type: "edit-break", block: 1, slot: "break:7", label, seconds },
        blocks(),
      ).step;
    assert.equal(save(Break.label, Break.duration_seconds), null);
    assert.ok(save("Eis", Break.duration_seconds));
    assert.ok(save(Break.label, Break.duration_seconds + 60));
  });

  test("ids match the flat order's", () => {
    assert.equal(flowId({ Act: { id: "x", rerun: 3 } }), "rerun:3");
    assert.equal(
      flowId({ Finalist: { heat_id: "h", number: 2, id: "h:2" } }),
      "finalist:h:2",
    );
  });
});

describe("dropping", () => {
  const part = (id, start, end, kind = "act") => ({
    item: { id, kind },
    start,
    end,
  });
  const clips = [
    {
      key: "block:1",
      kind: "block",
      start: 0,
      end: 40,
      parts: [
        part("warmup:1", 0, 10, "warm_up"),
        part("act:a", 10, 20),
        part("act:b", 20, 30),
      ],
    },
    { key: "entry:2", kind: "entry", start: 40, end: 60, parts: [] },
    { key: "block:3", kind: "block", start: 60, end: 80, parts: [] },
  ];
  const drop = (dragged, time) => dropAt(clips, dragged, time)?.intent;

  test("an entry lands in front of the first clip with a later middle", () => {
    assert.deepEqual(drop({ clip: "block:3" }, 30), {
      type: "move",
      id: 3,
      before: 2,
      opens: false,
    });
    assert.equal(drop({ clip: "block:1" }, 79).before, null);
  });

  test("between two days the pointer's place on the axis decides", () => {
    const day = (d, h) => new Date(2027, 1, d, h).getTime();
    const list = [
      { key: "entry:1", start: day(12, 9), end: day(12, 10), parts: [] },
      { key: "entry:2", start: day(13, 9), end: day(13, 10), parts: [] },
      { key: "entry:3", start: day(13, 10), end: day(13, 11), parts: [] },
    ];
    const at = (time) => dropAt(list, { clip: "entry:3" }, time);
    assert.equal(at(day(12, 11)).intent.opens, false);
    assert.equal(at(day(12, 11)).at, day(12, 10));
    assert.equal(at(day(13, 9)).intent.opens, true);
    assert.equal(at(day(13, 9)).at, day(13, 9));
    // The day before may run past midnight.
    list[0] = {
      key: "entry:1",
      start: day(12, 23),
      end: day(13, 1),
      parts: [],
    };
    assert.equal(at(day(13, 0)).intent.opens, false);
    assert.equal(at(day(13, 9)).intent.opens, true);
  });

  test("a start lands within the block under the pointer", () => {
    const dragged = { clip: "block:1", part: "act:b" };
    assert.equal(drop(dragged, 2).before, "act:a");
    assert.equal(drop(dragged, 39).before, null);
    assert.equal(drop(dragged, 70).to, 3);
    assert.equal(drop(dragged, 50), undefined);
  });
});
