import assert from "node:assert/strict";
import { describe, test } from "vite-plus/test";
import { needsSeek, videoTarget } from "../src/ts/video-sync.ts";

const playback = { act_id: "a", position: 10, playing: true, receivedAt: 1000 };

describe("hall video sync", () => {
  test("a playing video goes on since the answer", () => {
    assert.equal(videoTarget(playback, 3500), 12.5);
  });

  test("a paused video stays where it is", () => {
    assert.equal(videoTarget({ ...playback, playing: false }, 9000), 10);
  });

  test("jumps only when more than a second off", () => {
    assert.equal(needsSeek(11, 12), false);
    assert.equal(needsSeek(10.9, 12), true);
    assert.equal(needsSeek(13.1, 12), true);
  });
});
