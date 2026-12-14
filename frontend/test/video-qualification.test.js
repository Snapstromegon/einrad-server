import assert from "node:assert/strict";
import { describe, test } from "vite-plus/test";
import { videoModeUses } from "../src/ts/video-qualification.ts";

describe("videoModeUses", () => {
  test("off uses nothing", () => {
    assert.deepEqual(videoModeUses("off"), { form: false, downloads: false });
  });

  test("the link modes use only the form", () => {
    for (const mode of ["link_to_form", "link_tracking"]) {
      assert.deepEqual(videoModeUses(mode), { form: true, downloads: false });
    }
  });

  test("the on modes add the downloads", () => {
    for (const mode of ["on_without_rep_mail", "on"]) {
      assert.deepEqual(videoModeUses(mode), { form: true, downloads: true });
    }
  });
});
