import { type StatusRenderer, type Task, TaskStatus } from "@lit/task";

/**
 * Renders a task like `task.render`, but keeps its last value on screen while
 * it runs again (e.g. reloading after a save), so forms don't vanish and the
 * page doesn't jump. The pending state shows only before the first value.
 */
export const renderKeepingValueWhileReloading = <T>(
  task: Pick<Task<readonly unknown[], T>, "status" | "value" | "render">,
  renderers: StatusRenderer<T>,
) =>
  task.status === TaskStatus.PENDING && task.value !== undefined
    ? renderers.complete?.(task.value)
    : task.render(renderers);
