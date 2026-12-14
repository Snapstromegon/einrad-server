import assert from "node:assert/strict";
import { describe, test } from "vite-plus/test";
import { videoModeUses } from "../src/ts/video-qualification.ts";

describe("videoModeUses", () => {
  test("off uses nothing", () => {
    assert.deepEqual(videoModeUses("off"), {
      form: false,
      eventMail: false,
      downloads: false,
      representativeMail: false,
    });
  });

  test("link to form uses only the form", () => {
    assert.deepEqual(videoModeUses("link_to_form"), {
      form: true,
      eventMail: false,
      downloads: false,
      representativeMail: false,
    });
  });

  test("link + tracking adds the event-contact mail", () => {
    assert.deepEqual(videoModeUses("link_tracking"), {
      form: true,
      eventMail: true,
      downloads: false,
      representativeMail: false,
    });
  });

  test("on without rep mail adds the downloads", () => {
    assert.deepEqual(videoModeUses("on_without_rep_mail"), {
      form: true,
      eventMail: true,
      downloads: true,
      representativeMail: false,
    });
  });

  test("on uses everything", () => {
    assert.deepEqual(videoModeUses("on"), {
      form: true,
      eventMail: true,
      downloads: true,
      representativeMail: true,
    });
  });
});
