import type { Task } from "@lit/task";
import { html } from "lit";
import { errorMessage } from "../../api";
import { renderKept } from "../../task";
import "./cup-banner.js";

/**
 * A task's value, `loading` before the first one, or why `what` (plural, e.g.
 * "Die Vereine") could not be loaded.
 */
export const renderLoaded = <T>(
  task: Task<readonly unknown[], T>,
  what: string,
  complete: (value: T) => unknown,
  loading = "Lade …",
) =>
  renderKept(task, {
    complete,
    error: (error) =>
      html`<cup-banner tone="error"
        >${what} konnten nicht geladen werden: ${errorMessage(error)}</cup-banner
      >`,
    pending: () => html`<p class="empty">${loading}</p>`,
  });
