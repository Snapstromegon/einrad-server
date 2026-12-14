import assert from "node:assert/strict";
import { describe, test } from "vite-plus/test";
import {
  formatSongDuration,
  rateSongDuration,
  songDurationHint,
} from "../src/ts/utils.ts";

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

describe("rateSongDuration", () => {
  // Allowed length 3:00; the song is `offset` seconds off.
  const rate = (offset) => rateSongDuration((180 + offset) * 1000, 180);

  test("tiers by the difference to the allowed length", () => {
    assert.equal(rate(-31), "orange");
    assert.equal(rate(-30), "yellow");
    assert.equal(rate(-4), "yellow");
    assert.equal(rate(-3), "ok");
    assert.equal(rate(0), "ok");
    assert.equal(rate(3), "ok");
    assert.equal(rate(4), "yellow");
    assert.equal(rate(10), "yellow");
    assert.equal(rate(11), "bad");
  });

  test("the shown, rounded length is rated", () => {
    // Shown as 3:03 and 3:04.
    assert.equal(rateSongDuration(183_499, 180), "ok");
    assert.equal(rateSongDuration(183_500, 180), "yellow");
    // Shown as 3:10 and 3:11.
    assert.equal(rateSongDuration(190_499, 180), "yellow");
    assert.equal(rateSongDuration(190_500, 180), "bad");
  });

  test("no rating without a length or an allowed length", () => {
    assert.equal(rateSongDuration(null, 180), undefined);
    assert.equal(rateSongDuration(undefined, 180), undefined);
    assert.equal(rateSongDuration(180_000, null), undefined);
    assert.equal(rateSongDuration(180_000, undefined), undefined);
    assert.equal(rateSongDuration(180_000, 0), undefined);
  });
});

describe("songDurationHint", () => {
  test("says how far off the allowed length the song is", () => {
    assert.equal(
      songDurationHint(192_000, 180),
      "12 s länger als erlaubt (3:00)",
    );
    assert.equal(
      songDurationHint(150_000, 180),
      "30 s kürzer als erlaubt (3:00)",
    );
    assert.equal(
      songDurationHint(181_000, 180),
      "1 s länger als erlaubt (3:00)",
    );
    assert.equal(
      songDurationHint(180_000, 180),
      "Passt zur erlaubten Länge (3:00)",
    );
  });
});
