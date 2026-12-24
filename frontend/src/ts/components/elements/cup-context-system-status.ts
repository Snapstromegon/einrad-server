import { provide } from "@lit/context";
import { html, LitElement, nothing } from "lit";
import { customElement } from "lit/decorators.js";
import { unwrap } from "../../api";
import { client } from "../../apiClient.js";
import { LivePoll } from "../../live-socket.js";
import {
  SYSTEM_STATUS_CHANGED,
  type SystemStatus,
  systemStatusContext,
} from "../../contexts/systemStatus.js";
import "./cup-centered-icon-box.js";
import "../views/cup-view-setup.js";
import { Task, TaskStatus } from "@lit/task";

/**
 * The pages that work without a competition (setup mode): the import and
 * what an admin may need to log in.
 */
const SETUP_PAGES = [
  "/admin-competition",
  "/request_password_reset",
  "/reset_password",
];

/**
 * Provides the system status. Without a competition (setup mode) only the
 * `SETUP_PAGES` show; every other page shows "noch nicht eröffnet".
 */
@customElement("cup-context-system-status")
export default class CupContextSystemStatus extends LitElement {
  @provide({ context: systemStatusContext }) systemStatus: SystemStatus | null =
    null;

  SystemStatusTask = new Task(this, {
    task: async () => {
      this.systemStatus = await unwrap(client.getSystemStatus());
      return this.systemStatus;
    },
    args: () => [],
  });

  /** Returns whether it worked, so a failed live refetch is tried again. */
  private reload = async () => {
    await this.SystemStatusTask.run();
    return this.SystemStatusTask.status !== TaskStatus.ERROR;
  };

  // E.g. sealing the start numbers or publishing the start list elsewhere.
  live = new LivePoll(this, () => ["startlist"], this.reload, Infinity);

  override connectedCallback() {
    super.connectedCallback?.();
    window.addEventListener(SYSTEM_STATUS_CHANGED, this.reload);
  }

  override disconnectedCallback() {
    super.disconnectedCallback?.();
    window.removeEventListener(SYSTEM_STATUS_CHANGED, this.reload);
  }

  override render() {
    return this.SystemStatusTask.render({
      // A reload keeps the page, a failed one too.
      pending: () =>
        this.systemStatus ? this.renderPage(this.systemStatus) : nothing,
      complete: (status) => this.renderPage(status),
      error: (error) =>
        this.systemStatus
          ? this.renderPage(this.systemStatus)
          : html`<p>${error}</p>`,
    });
  }

  private renderPage(status: SystemStatus) {
    return status.competition || SETUP_PAGES.includes(location.pathname)
      ? html`<slot></slot>`
      : html`<cup-view-setup></cup-view-setup>`;
  }
}
