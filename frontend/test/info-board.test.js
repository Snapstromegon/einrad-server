import { describe, expect, test } from "vite-plus/test";
import { timeplanStatus } from "../src/ts/utils.ts";
import {
  boardKey,
  editorOrder,
  moveBlock,
  mountedBlocks,
  nextBlock,
  nextItemName,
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
    expect(visibleBlocks(["break_image"], {})).toEqual(["break_image"]);
  });
});

describe("mountedBlocks", () => {
  test("keeps the order when a random photo comes or goes", () => {
    const blocks = ["random_photos", "award", "next_item"];
    expect(mountedBlocks(blocks, ["award"])).toEqual([
      "random_photos",
      "award",
    ]);
    expect(mountedBlocks(blocks, ["random_photos", "award"])).toEqual([
      "random_photos",
      "award",
    ]);
  });

  test("has the clock that stands in for missing photos", () => {
    expect(mountedBlocks(["random_photos"], ["clock"])).toEqual([
      "random_photos",
      "clock",
    ]);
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

describe("boardKey", () => {
  const screen = (entry, names) => ({
    group_id: "g",
    group: "U15",
    entry: entry && { id: entry, place: 1, names },
  });
  const act = { Act: { name: "Max Müller", status: "Planned" } };
  const inAwardEntry = (label) => ({ items: [custom(7, "Started", label)] });
  const inBlockBreak = (label) => ({
    items: [block(1, "Started", [pause(label, "Started"), act])],
  });
  const key = (timeplan, award) =>
    boardKey(timeplan, timeplanStatus(timeplan), award);

  test.each([inAwardEntry, inBlockBreak])(
    "changes with every ceremony step",
    (running) => {
      const keys = [null, screen(null), screen("a"), screen("b")].map((award) =>
        key(running("Siegerehrung"), award),
      );
      expect(new Set(keys).size).toBe(4);
    },
  );

  test("ignores a corrected name or label", () => {
    expect(key(inAwardEntry("Siegerehrung"), screen("a", ["Max"]))).toBe(
      key(inAwardEntry("Ehrung"), screen("a", ["Max Müller"])),
    );
  });
});

describe("the editor's order of all blocks", () => {
  const all = [
    "clock",
    "countdown",
    "next_item",
    "random_photos",
    "award",
    "break_image",
  ];

  test("is the fixed one for a state saved in that order", () => {
    expect(editorOrder([])).toEqual(all);
    expect(editorOrder(["countdown", "award"])).toEqual(all);
  });

  test("only swaps the chosen ones into their saved order", () => {
    expect(editorOrder(["break_image", "clock"])).toEqual([
      "break_image",
      "countdown",
      "next_item",
      "random_photos",
      "award",
      "clock",
    ]);
  });

  test("moves a chosen block past the unchosen ones to the next chosen", () => {
    const chosen = ["clock", "next_item", "award"];
    expect(moveBlock(all, chosen, "next_item", -1)).toEqual([
      "next_item",
      "countdown",
      "clock",
      "random_photos",
      "award",
      "break_image",
    ]);
    expect(moveBlock(all, chosen, "next_item", 1)).toEqual([
      "clock",
      "countdown",
      "award",
      "random_photos",
      "next_item",
      "break_image",
    ]);
    expect(moveBlock(all, chosen, "award", 1)).toEqual(all);
  });
});
