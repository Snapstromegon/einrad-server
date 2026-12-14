import assert from "node:assert/strict";
import { describe, test } from "vite-plus/test";
import { formatSongDuration } from "../src/ts/utils.ts";

describe("formatSongDuration", () => {
  test("rounds to the nearest second", () => {
    assert.equal(formatSongDuration(204_400), "3:24");
    assert.equal(formatSongDuration(204_500), "3:25");
    assert.equal(formatSongDuration(59_600), "1:00");
  });

  test("shows a dash while unknown", () => {
    assert.equal(formatSongDuration(null), "–");
    assert.equal(formatSongDuration(undefined), "–");
  });
});
