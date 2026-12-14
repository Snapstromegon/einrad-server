import assert from "node:assert/strict";
import { TaskStatus } from "@lit/task";
import { describe, test } from "vite-plus/test";
import { renderLoadingTask } from "../src/ts/task.ts";

/** A task in `status` holding `value`, rendering like `Task.render`. */
const fakeTask = (status, value) => ({
  status,
  value,
  render: (renderers) =>
    status === TaskStatus.PENDING
      ? renderers.pending()
      : renderers.complete(value),
});

const renderers = {
  pending: () => "loading",
  complete: (value) => `shows ${value}`,
};

describe("renderLoadingTask", () => {
  test("shows the pending state while nothing has loaded yet", () => {
    assert.equal(
      renderLoadingTask(fakeTask(TaskStatus.PENDING, undefined), renderers),
      "loading",
    );
  });

  test("keeps the last value on screen while the task runs again", () => {
    assert.equal(
      renderLoadingTask(fakeTask(TaskStatus.PENDING, "old"), renderers),
      "shows old",
    );
  });

  test("renders a completed task as usual", () => {
    assert.equal(
      renderLoadingTask(fakeTask(TaskStatus.COMPLETE, "new"), renderers),
      "shows new",
    );
  });
});
