import assert from "node:assert/strict";
import { describe, test } from "vite-plus/test";
import {
  axis,
  clampZoom,
  clips as layOut,
  cluster,
  disciplineOf,
  inspected,
  lateness,
  levelOf,
  minuteOf,
  NIGHT,
  scrollAfterZoom,
  timeAt,
} from "../src/ts/timeline.ts";

const at = (day, time) => Date.parse(`2027-02-${day}T${time}:00Z`);
const iso = (time) => new Date(time).toISOString();
const dayOf = (time) => new Date(time).toISOString().slice(0, 10);

const item = (id, kind, blockId, from, to, more = {}) => ({
  id,
  kind,
  block_id: blockId,
  status: "Planned",
  planned_start: iso(at(12, from)),
  planned_end: iso(at(12, to)),
  predicted_start: iso(at(12, from)),
  predicted_end: iso(at(12, to)),
  judged_until: null,
  category_id: null,
  final_id: null,
  act_id: null,
  internal: false,
  ...more,
});

const block = (id, more = {}) => ({
  id,
  name: "EWU13",
  category_id: "u13",
  final_id: null,
  merged_into: null,
  status: "Planned",
  planned_start: iso(at(12, "10:00")),
  planned_end: iso(at(12, "10:20")),
  predicted_start: iso(at(12, "10:00")),
  ended_at: null,
  never_called: [],
  ...more,
});

const flow = (items, blocks) => ({
  delay_seconds: 0,
  streams: [{ id: "main", name: "Wettbewerb", main: true, items }],
  blocks,
});

const byCategory = (category) => (category === "u13" ? "female" : "none");
const heats = { u13: "young", u15: "young", u17: "old" };
const clips = (from, discipline, now) =>
  layOut(from, discipline, now, (category) => heats[category]);

describe("clips", () => {
  const items = [
    item("warmup:1", "warm_up", 1, "10:00", "10:10"),
    item("act:a", "act", 1, "10:10", "10:13", {
      category_id: "u13",
      act_id: "a",
      judged_until: iso(at(12, "10:19")),
    }),
    // The next act starts while the first is judged.
    item("act:b", "act", 1, "10:13", "10:16", {
      category_id: "u13",
      act_id: "b",
      judged_until: iso(at(12, "10:20")),
    }),
    item("entry:2", "entry", 2, "10:20", "10:30", { label: "Pause" }),
  ];

  test("a block spans its warm-up to its last judging", () => {
    const [first, second] = clips(flow(items, [block(1)]), byCategory, 0);
    assert.equal(first.key, "block:1");
    assert.equal(first.start, at(12, "10:00"));
    assert.equal(first.end, at(12, "10:20"));
    assert.equal(first.planned.end, at(12, "10:20"));
    assert.equal(first.discipline, "female");
    assert.equal(first.parts[0].discipline, "female");
    assert.equal(second.title, "Pause");
  });

  test("judging ends where the next part starts", () => {
    const [first] = clips(flow(items, [block(1)]), byCategory, 0);
    assert.equal(first.parts[1].shownEnd, at(12, "10:13"));
    assert.equal(first.parts[2].shownEnd, at(12, "10:20"));
  });

  test("alternating juries get a row each and keep their judging", () => {
    const act = (id, category, from, to, judged) =>
      item(`act:${id}`, "act", 1, from, to, {
        category_id: category,
        act_id: id,
        judged_until: iso(at(12, judged)),
      });
    const [clip] = clips(
      flow(
        [
          item("warmup:1", "warm_up", 1, "10:00", "10:10"),
          act("a", "u13", "10:10", "10:13", "10:19"),
          act("b", "u17", "10:13", "10:16", "10:22"),
          // The first jury again: its other category is of the same heat.
          act("c", "u15", "10:19", "10:22", "10:28"),
        ],
        [block(1)],
      ),
      byCategory,
      0,
    );
    assert.equal(clip.rows, 2);
    assert.deepEqual(
      clip.parts.map((p) => p.row),
      [undefined, 0, 1, 0],
    );
    assert.deepEqual(
      clip.parts.map((p) => p.shownEnd),
      ["10:10", "10:19", "10:22", "10:28"].map((t) => at(12, t)),
    );
  });

  test("juries after each other share one row", () => {
    const [clip] = clips(
      flow(
        [
          item("act:a", "act", 1, "10:00", "10:03", {
            category_id: "u13",
            judged_until: iso(at(12, "10:09")),
          }),
          item("act:b", "act", 1, "10:09", "10:12", { category_id: "u17" }),
        ],
        [block(1)],
      ),
      byCategory,
      0,
    );
    assert.equal(clip.rows, 1);
    assert.deepEqual(
      clip.parts.map((p) => p.row),
      [undefined, undefined],
    );
  });

  test("what overruns reaches to now", () => {
    const now = at(12, "10:45");
    const running = [
      item("warmup:1", "warm_up", 1, "10:00", "10:10", { status: "Started" }),
      item("entry:2", "entry", 2, "10:20", "10:30", { status: "Started" }),
    ];
    const list = clips(
      flow(running, [block(1, { status: "Started" })]),
      byCategory,
      now,
    );
    assert.equal(list[0].end, now);
    assert.equal(list[1].end, now);
    // The plan stays as it was.
    assert.equal(list[0].planned.end, at(12, "10:20"));
  });

  test("a started block runs, whatever its parts say", () => {
    const now = at(12, "10:45");
    for (const state of ["Ended", "Planned"]) {
      const parts = [
        item("act:a", "act", 1, "10:10", "10:13", { status: state }),
      ];
      const [clip] = clips(
        flow(parts, [block(1, { status: "Started" })]),
        byCategory,
        now,
      );
      assert.equal(clip.status, "running", state);
      assert.equal(clip.end, now, state);
    }
  });

  test("an ended block ends when it did, its judging cut there", () => {
    const parts = [
      item("act:a", "act", 1, "10:10", "10:13", {
        status: "Ended",
        judged_until: iso(at(12, "10:19")),
      }),
    ];
    const [clip] = clips(
      flow(parts, [
        block(1, { status: "Ended", ended_at: iso(at(12, "10:15")) }),
      ]),
      byCategory,
      at(12, "11:00"),
    );
    assert.equal(clip.end, at(12, "10:15"));
    assert.equal(clip.parts[0].shownEnd, at(12, "10:15"));
  });

  test("an empty block has no length, a merged one does not show", () => {
    const list = clips(
      flow([], [block(1), block(3, { merged_into: 1 })]),
      byCategory,
      0,
    );
    assert.equal(list.length, 1);
    assert.equal(list[0].start, list[0].end);
  });
});

describe("axis", () => {
  const spans = [
    { start: at(13, "09:10"), end: at(13, "10:30") },
    { start: at(12, "17:00"), end: at(12, "18:05") },
  ];
  const on = axis(spans, dayOf);

  test("days follow each other without the night", () => {
    assert.deepEqual(
      on.days.map((d) => d.offset),
      [0, 120 + NIGHT],
    );
    assert.equal(on.length, 120 + NIGHT + 120);
    assert.equal(minuteOf(on, at(12, "17:30")), 30);
    assert.equal(minuteOf(on, at(13, "09:00")), 150);
    // A time in the night sits at its day's end.
    assert.equal(minuteOf(on, at(12, "23:00")), 120);
  });

  test("a minute leads back to its time", () => {
    assert.equal(timeAt(on, 30), at(12, "17:30"));
    assert.equal(timeAt(on, 210), at(13, "10:00"));
  });

  const length = (on, span) =>
    minuteOf(on, span.end) - minuteOf(on, span.start);

  test("what runs past midnight keeps its length", () => {
    const late = { start: at(12, "23:50"), end: at(13, "00:30") };
    const next = { start: at(13, "00:30"), end: at(13, "01:10") };
    const on = axis([late, next], dayOf);
    assert.equal(length(on, late), 40);
    assert.equal(length(on, next), 40);
    assert.equal(minuteOf(on, next.start), minuteOf(on, late.end));
  });

  test("an entry from the evening into the morning keeps its length", () => {
    const night = { start: at(12, "22:00"), end: at(13, "08:00") };
    const morning = { start: at(13, "09:00"), end: at(13, "10:00") };
    const on = axis([night, morning], dayOf);
    assert.equal(length(on, night), 600);
    assert.equal(length(on, morning), 60);
  });

  test("today reaches to now", () => {
    const today = axis(spans, dayOf, at(13, "11:30"));
    assert.equal(today.days[1].end, at(13, "12:00"));
  });
});

describe("zoom", () => {
  test("keeps what is under the pointer in place", () => {
    const scroll = scrollAfterZoom(100, 50, 2, 4);
    assert.equal((scroll + 50) / 4, (100 + 50) / 2);
    assert.equal(scrollAfterZoom(0, 50, 4, 2), 0);
  });

  test("stays between the whole plan and single acts", () => {
    assert.equal(clampZoom(0.1, 0.5), 0.5);
    assert.equal(clampZoom(100, 0.5), 30);
  });

  test("names the level", () => {
    assert.equal(levelOf(20, false, false), "acts");
    assert.equal(levelOf(6, false, false), "categories");
    assert.equal(levelOf(1, false, false), "day");
    assert.equal(levelOf(1, false, true), "event");
  });
});

describe("labels", () => {
  test("discipline of a category", () => {
    const of = (act_type, is_single_male = false) =>
      disciplineOf({ act_type, is_single_male });
    assert.equal(of("single", true), "male");
    assert.equal(of("single"), "female");
    assert.equal(of("pair"), "pair");
    assert.equal(of("group_large"), "group");
    assert.equal(disciplineOf(undefined), "none");
  });

  test("lateness in whole minutes", () => {
    assert.equal(lateness(at(12, "10:12"), at(12, "10:00")), "+12 min");
    assert.equal(lateness(at(12, "09:57"), at(12, "10:00")), "−3 min");
    assert.equal(lateness(at(12, "10:00") + 20_000, at(12, "10:00")), "");
  });
});

describe("empty blocks", () => {
  test("group when they would cover each other", () => {
    const starts = (groups) => groups.map((g) => g.map((i) => i.start));
    const items = [0, 0, 10, 40, 45].map((start) => ({ start }));
    assert.deepEqual(starts(cluster(items, (t) => t * 2, 30)), [
      [0, 0, 10],
      [40, 45],
    ]);
    assert.deepEqual(starts(cluster(items, (t) => t * 8, 30)), [
      [0, 0],
      [10],
      [40],
      [45],
    ]);
  });
});

describe("the inspector", () => {
  const list = [{ key: "entry:1", parts: [] }];

  test("is not there when what was selected is gone", () => {
    assert.equal(inspected(list, { clip: "entry:2" }, false), undefined);
    assert.equal(
      inspected(list, { clip: "entry:1", part: "x" }, false),
      undefined,
    );
  });

  test("shows the selection, the new entry's form or an empty timeplan's", () => {
    assert.equal(inspected(list, { clip: "entry:1" }, false).clip, list[0]);
    assert.ok(inspected(list, undefined, true));
    assert.ok(inspected([], { clip: "entry:1" }, false));
  });
});
