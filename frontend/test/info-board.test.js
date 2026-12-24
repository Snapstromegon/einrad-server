import { describe, expect, test } from "vite-plus/test";
import {
  nextBlock,
  nextItemName,
  plannedEnd,
  runningBoardState,
  visibleBlocks,
} from "../src/ts/info-board.ts";

describe("visibleBlocks", () => {
  test("skips what has nothing to show", () => {
    expect(
      visibleBlocks(["next_item", "clock", "random_photos", "countdown"], {
        countdown: true,
      }),
    ).toEqual(["clock", "countdown"]);
  });

  test("is the clock if nothing has anything", () => {
    expect(visibleBlocks(["award", "next_item"], {})).toEqual(["clock"]);
  });

  test("lets the break image stand in for the ceremony, inside its block", () => {
    const blocks = ["award", "break_image", "clock"];
    expect(visibleBlocks(blocks, {})).toEqual(["award", "clock"]);
    expect(visibleBlocks(blocks, { award: true })).toEqual(["award", "clock"]);
    expect(visibleBlocks(["break_image"], {})).toEqual(["break_image"]);
  });
});

describe("nextBlock", () => {
  const blocks = ["clock", "next_item", "break_image"];

  test("goes around in the state's order", () => {
    expect(nextBlock(blocks, blocks, undefined)).toBe("clock");
    expect(nextBlock(blocks, blocks, "clock")).toBe("next_item");
    expect(nextBlock(blocks, blocks, "break_image")).toBe("clock");
  });

  test("passes by blocks without content, also the one just shown", () => {
    expect(nextBlock(blocks, ["clock", "break_image"], "clock")).toBe(
      "break_image",
    );
    expect(nextBlock(blocks, ["clock", "break_image"], "next_item")).toBe(
      "break_image",
    );
  });
});

const board = { id: "s", mode: "together", blocks: ["clock"] };
const pause = (label, status) => ({
  Break: { label, status, info_board: board },
});
const block = (id, status, slots) => ({
  id,
  status,
  timeplan_entry: { Acts: { description: `Block ${id}`, slots } },
});
const custom = (id, status, label) => ({
  id,
  status,
  timeplan_entry: { Custom: { label, info_board: board } },
});

describe("the running entry", () => {
  const act = { Act: { name: "Max Müller", status: "Planned" } };

  test("names the next start of its block after a break", () => {
    const timeplan = {
      items: [block(1, "Started", [pause("Umbau", "Started"), act])],
    };
    expect(runningBoardState(timeplan)).toBe(board);
    expect(nextItemName(timeplan)).toBe("Max Müller");
  });

  test("names the next entry otherwise", () => {
    const timeplan = {
      items: [custom(1, "Started", "Mittagspause"), block(2, "Planned", [act])],
    };
    expect(runningBoardState(timeplan)).toBe(board);
    expect(nextItemName(timeplan)).toBe("Block 2");
  });

  test("has no state while an act runs, and nothing after the last entry", () => {
    const running = { Act: { name: "Max Müller", status: "Started" } };
    expect(
      runningBoardState({ items: [block(1, "Started", [running])] }),
    ).toBeUndefined();
    expect(
      nextItemName({ items: [custom(1, "Started", "Ehrung")] }),
    ).toBeUndefined();
  });
});

test("something ends its duration after it started", () => {
  expect(plannedEnd("2027-06-05T10:00:00Z", 90)?.toISOString()).toBe(
    "2027-06-05T10:01:30.000Z",
  );
  expect(plannedEnd(null, 90)).toBeUndefined();
});
