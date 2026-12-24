import assert from "node:assert/strict";
import { TaskStatus } from "@lit/task";
import { describe, test } from "vite-plus/test";
import { renderKept, renderLoadingTask } from "../src/ts/task.ts";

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

describe("renderKept", () => {
  /** @type {(status: number, value?: string, error?: string) => unknown} */
  const show = (status, value, error) =>
    renderKept(
      { status, value, error },
      {
        complete: (v) => `shows ${v}`,
        error: (e) => `failed: ${String(e)}`,
        pending: () => "loading",
      },
    );

  test("shows the pending state, then the failure, before any value", () => {
    assert.equal(show(TaskStatus.INITIAL), "loading");
    assert.equal(show(TaskStatus.PENDING), "loading");
    assert.equal(
      show(TaskStatus.ERROR, undefined, "offline"),
      "failed: offline",
    );
  });

  test("keeps the last value over a reload, also a failed one", () => {
    assert.equal(show(TaskStatus.PENDING, "old"), "shows old");
    assert.equal(show(TaskStatus.ERROR, "old", "offline"), "shows old");
  });
});
