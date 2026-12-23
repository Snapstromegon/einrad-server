import assert from "node:assert/strict";
import { describe, test } from "vite-plus/test";
import { needsSeek, nextVideoAct, videoTarget } from "../src/ts/video-sync.ts";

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

  test("loads the next video that can play ahead", () => {
    const act = (id, changes) => ({
      id,
      act_format: "video",
      hall_video: "ready",
      status: "Planned",
      ...changes,
    });
    const acts = [
      act("ended", { status: "Ended" }),
      act("playing", { status: "Started" }),
      act("live", { act_format: "live" }),
      act("no-copy", { hall_video: "missing" }),
      act("off", { hall_video: "off" }),
      act("next"),
    ];
    assert.equal(nextVideoAct(acts, "playing").id, "next");
    // Before the start, the running act's own.
    assert.equal(nextVideoAct(acts).id, "playing");
  });

  test("loads the video ahead again for its rerun", () => {
    const run = (status) => ({
      id: "a",
      act_format: "video",
      hall_video: "ready",
      status,
    });
    assert.equal(
      nextVideoAct([run("Ended"), run("Planned")]).status,
      "Planned",
    );
  });
});
