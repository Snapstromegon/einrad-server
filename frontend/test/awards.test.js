import { describe, expect, test } from "vite-plus/test";
import {
  nextFreeSong,
  stepText,
  textScale,
  isAwardSong,
} from "../src/ts/awards.ts";

const awards = {
  groups: [{ id: "g", name: "U15" }],
  queue: [
    { id: "a", group_id: "g", place: 2, label: "Max Müller", state: "queued" },
    { id: "b", group_id: null, label: "Erika Muster", state: "played" },
    { id: "c", group_id: null, label: "Paula Muster", state: "queued" },
  ],
};

describe("stepText", () => {
  test("names the group's title, a place and the plain ceremony", () => {
    expect(stepText(awards, null)).toBe("„Siegerehrung“");
    expect(stepText(awards, { group_id: "g", entry_id: null })).toBe(
      "U15: Titel",
    );
    expect(stepText(awards, { group_id: "g", entry_id: "a" })).toBe(
      "U15: 2. Platz Max Müller",
    );
  });
});

describe("nextFreeSong", () => {
  test("skips the groups' acts and played songs", () => {
    expect(nextFreeSong(awards.queue)?.id).toBe("c");
  });
});

test("only long texts beside the photos shrink", () => {
  expect(textScale(["U15", "Max Müller", "RSV Beispiel"])).toBe(1);
  expect(textScale(["x".repeat(200)])).toBeLessThan(0.75);
  expect(textScale(["x".repeat(2000)])).toBe(0.5);
});

test("a group's act counts as the award queue's song only once in use", () => {
  const entry = (group_id, state) => [{ act_id: "a", group_id, state }];
  expect(isAwardSong(entry(null, "queued"), "a")).toBe(true);
  expect(isAwardSong(entry("g", "queued"), "a")).toBe(false);
  expect(isAwardSong(entry("g", "playing"), "a")).toBe(true);
  expect(isAwardSong(entry("g", "played"), "b")).toBe(false);
});
