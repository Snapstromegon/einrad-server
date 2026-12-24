import { describe, test } from "vite-plus/test";
import assert from "node:assert/strict";
import { dropAt, flowId, plan } from "../src/ts/timeline-edit";

const DAY1 = new Date(2027, 1, 12, 9).toISOString();
const DAY2 = new Date(2027, 1, 13, 9).toISOString();

const entry = (id, more = {}) => ({
  id,
  kind: "custom",
  label: `E${id}`,
  duration_seconds: 600,
  internal: false,
  show_photos: true,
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

const commands = (planned) =>
  planned.steps.map((s) => [
    s.command.replace("Timeplan", "").replace("Entry", ""),
    s.body.id ?? s.body.timeplan_id,
  ]);

const three = () => [
  entry(1, { earliest_start_time: DAY1 }),
  entry(2),
  entry(3),
];

describe("moving entries", () => {
  test("goes one step at a time", () => {
    const planned = plan({ type: "move", id: 2, before: null }, data(three()));
    assert.deepEqual(commands(planned), [["moveDown", 2]]);
  });

  test("in front of itself or where it is does nothing", () => {
    for (const before of [2, 3]) {
      const planned = plan({ type: "move", id: 2, before }, data(three()));
      assert.deepEqual(planned.steps, []);
    }
  });

  test("a new first entry takes the earliest start over", () => {
    const planned = plan({ type: "move", id: 3, before: 1 }, data(three()));
    assert.deepEqual(commands(planned), [
      ["edit", 3],
      ["moveUp", 3],
      ["moveUp", 3],
    ]);
    assert.equal(planned.steps[0].body.earliest_start_time, DAY1);
    assert.equal(planned.steps[0].body.label, "E3");
  });

  const twoDays = () => [
    ...three(),
    entry(4, { earliest_start_time: DAY2 }),
    entry(5),
  ];
  const starts = (planned) =>
    planned.steps
      .filter((s) => s.command === "editTimeplanEntry")
      .map((s) => [s.body.id, s.body.earliest_start_time]);

  test("a day's first entry leaves its earliest start to the next one", () => {
    const planned = plan({ type: "move", id: 4, before: 2 }, data(twoDays()));
    assert.deepEqual(starts(planned), [
      [5, DAY2],
      [4, null],
    ]);
    // Going up, the later day's start must not travel into the day before.
    assert.deepEqual(commands(planned), [
      ["edit", 5],
      ["edit", 4],
      ["moveUp", 4],
      ["moveUp", 4],
    ]);
  });

  test("the first entry keeps its start until it has moved away", () => {
    const planned = plan({ type: "move", id: 1, before: null }, data(three()));
    assert.deepEqual(commands(planned), [
      ["edit", 2],
      ["moveDown", 1],
      ["moveDown", 1],
      ["edit", 1],
    ]);
  });

  test("going down, a later day's start is taken on after the moves", () => {
    const planned = plan(
      { type: "move", id: 2, before: 5, opens: true },
      data([...three(), entry(5, { earliest_start_time: DAY2 })]),
    );
    assert.deepEqual(commands(planned), [
      ["moveDown", 2],
      ["edit", 2],
    ]);
    assert.equal(planned.steps.at(-1).body.earliest_start_time, DAY2);
  });

  test("in front of a day's first entry it ends the day before", () => {
    const planned = plan({ type: "move", id: 5, before: 4 }, data(twoDays()));
    assert.deepEqual(commands(planned), [["moveUp", 5]]);
  });

  test("opening a day takes over the day's start", () => {
    const last = plan(
      { type: "move", id: 3, before: 4, opens: true },
      data(twoDays()),
    );
    assert.deepEqual(commands(last), [["edit", 3]]);
    assert.deepEqual(starts(last), [[3, DAY2]]);
  });

  test("a later start on the same day is not taken over", () => {
    const entries = [
      ...three(),
      entry(4, {
        earliest_start_time: new Date(2027, 1, 12, 14).toISOString(),
      }),
    ];
    const planned = plan(
      { type: "move", id: 2, before: 4, opens: true },
      data(entries),
    );
    assert.deepEqual(commands(planned), [["moveDown", 2]]);
  });

  test("a day's first entry moved to the day before drops its start", () => {
    // Behind its successor's place nothing changes, but the day does.
    const entries = [
      ...three(),
      entry(4, { earliest_start_time: DAY2 }),
      entry(5),
    ];
    const planned = plan({ type: "move", id: 4, before: 3 }, data(entries));
    assert.deepEqual(starts(planned), [
      [5, DAY2],
      [4, null],
    ]);
  });

  test("asked to open its own day, a day's first entry stays", () => {
    const planned = plan(
      { type: "move", id: 4, before: 5, opens: true },
      data(twoDays()),
    );
    assert.deepEqual(planned.steps, []);
  });

  test("a day's only entry takes the start of the day it opens", () => {
    const DAY3 = new Date(2027, 1, 14, 9).toISOString();
    const planned = plan(
      { type: "move", id: 3, before: 4, opens: true },
      data([
        entry(1, { earliest_start_time: DAY1 }),
        entry(2),
        entry(3, { earliest_start_time: DAY2 }),
        entry(4, { earliest_start_time: DAY3 }),
      ]),
    );
    assert.deepEqual(starts(planned), [[3, DAY3]]);
  });

  test("a new first entry from a later day takes the first day's start", () => {
    const planned = plan(
      { type: "move", id: 4, before: 1 },
      data([
        entry(1, { earliest_start_time: DAY1 }),
        entry(2),
        entry(3, { earliest_start_time: DAY2 }),
        entry(4, {
          earliest_start_time: new Date(2027, 1, 13, 17).toISOString(),
        }),
      ]),
    );
    assert.deepEqual(starts(planned), [[4, DAY1]]);
    assert.deepEqual(commands(planned), [
      ["edit", 4],
      ["moveUp", 4],
      ["moveUp", 4],
      ["moveUp", 4],
    ]);
  });

  test("what has begun stays, and nothing passes it", () => {
    const begun = data(three(), { 1: { status: "Started" } });
    for (const id of [1, 3]) {
      const before = id === 1 ? null : 1;
      assert.ok(plan({ type: "move", id, before }, begun).refusal);
    }
    assert.ok(plan({ type: "move", id: 3, before: 2 }, begun).steps);
  });

  test("steps don't count blocks combined into another one", () => {
    const merged = data(three(), { 2: { slots: [], merged_into: 1 } });
    const planned = plan({ type: "move", id: 3, before: 1 }, merged);
    assert.equal(commands(planned).filter(([c]) => c === "moveUp").length, 1);
  });

  test("nothing is added in front of what has begun", () => {
    const begun = data(three(), { 2: { status: "Started" } });
    const add = (after) => plan({ type: "add", after, entry: {} }, begun);
    assert.ok(add(1).refusal);
    assert.ok(add(2).steps);
    assert.ok(add(null).steps);
  });

  test("an entry deleted meanwhile is refused", () => {
    assert.ok(
      plan({ type: "move", id: 9, before: null }, data(three())).refusal,
    );
    assert.ok(plan({ type: "delete", id: 9 }, data(three())).refusal);
  });
});

describe("editing entries", () => {
  test("sends every field back as loaded, but the changed ones", () => {
    const entries = [
      entry(1, { show_photos: false, earliest_start_time: DAY1 }),
    ];
    const [step] = plan(
      { type: "edit", id: 1, changes: { label: "Neu" } },
      data(entries),
    ).steps;
    assert.equal(step.body.label, "Neu");
    assert.equal(step.body.show_photos, false);
    assert.equal(step.body.earliest_start_time, DAY1);
    assert.equal(step.body.duration_seconds, 600);
  });

  test("what has begun meanwhile is not deleted", () => {
    const begun = data(three(), { 2: { status: "Started" } });
    assert.ok(plan({ type: "delete", id: 2 }, begun).refusal);
  });

  test("a combined block that is first hands its start to its partner", () => {
    // The partner shows again once the head is gone, wherever it is stored.
    for (const order of [
      [1, 2, 3],
      [2, 1, 3],
    ]) {
      const byId = {
        1: entry(1, { earliest_start_time: DAY1 }),
        2: entry(2),
        3: entry(3),
      };
      const merged = data(
        order.map((id) => byId[id]),
        { 2: { slots: [], merged_into: 1 } },
      );
      const planned = plan({ type: "delete", id: 1 }, merged);
      assert.deepEqual(commands(planned), [
        ["edit", 2],
        ["delete", 1],
      ]);
    }
  });

  test("deleting the first entry hands its start on", () => {
    const planned = plan({ type: "delete", id: 1 }, data(three()));
    assert.deepEqual(commands(planned), [
      ["edit", 2],
      ["delete", 1],
    ]);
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
    const [step] = move(1, "break:7", 1, "act:b").steps;
    assert.deepEqual(
      step.body.slots.map((s) => s.Act?.act_id ?? s.Break.id),
      ["a", 7, "b"],
    );
  });

  test("takes an act into another block", () => {
    const [step] = move(1, "act:b", 2, null).steps;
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
    const [edit] = plan(
      {
        type: "edit-break",
        block: 1,
        slot: "break:7",
        label: "Eis",
        seconds: 60,
      },
      blocks(),
    ).steps;
    assert.deepEqual(edit.body.slots[2], {
      Break: { id: 7, label: "Eis", duration_seconds: 60 },
    });
    const [drop] = plan(
      { type: "delete-break", block: 1, slot: "break:7" },
      blocks(),
    ).steps;
    assert.equal(drop.body.slots.length, 2);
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
