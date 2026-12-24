import { type StatusRenderer, type Task, TaskStatus } from "@lit/task";

/**
 * Renders a task like `task.render`, but keeps its last value on screen while
 * it runs again (e.g. reloading after a save), so forms don't vanish and the
 * page doesn't jump. The pending state shows only before the first value.
 */
export const renderLoadingTask = <T>(
  task: Pick<Task<readonly unknown[], T>, "status" | "value" | "render">,
  renderers: StatusRenderer<T>,
) =>
  task.status === TaskStatus.PENDING && task.value !== undefined
    ? renderers.complete?.(task.value)
    : task.render(renderers);

/**
 * For data a page cannot do without: the last value wins over everything,
 * also over a reload that failed; then the error, then the pending state.
 */
export const renderKept = <T>(
  task: Pick<Task<readonly unknown[], T>, "status" | "value" | "error">,
  renderers: {
    complete: (value: T) => unknown;
    error: (error: unknown) => unknown;
    pending: () => unknown;
  },
) => {
  if (task.value !== undefined) {
    return renderers.complete(task.value);
  }
  return task.status === TaskStatus.ERROR
    ? renderers.error(task.error)
    : renderers.pending();
};
