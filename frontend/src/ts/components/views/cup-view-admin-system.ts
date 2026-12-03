import { Task } from "@lit/task";
import { html, LitElement } from "lit";
import { customElement } from "lit/decorators.js";
import { repeat } from "lit/directives/repeat.js";
import { errorMessage, unwrap } from "../../api";
import { client, type schemas } from "../../apiClient";
import { adminStyles } from "../../styles/admin";
import { resetStyles } from "../../styles/base";

/** One row per setting; a new setting is one more line here. */
const rows = (
  s: schemas.SystemSettingsView,
): [label: string, value: string][] => [
  [
    "JWT-Secret",
    s.jwt_secret_set ? "gesetzt (nicht angezeigt)" : "nicht gesetzt",
  ],
];

/**
 * System settings (Systemadmin, `manage_system`), read-only. Secrets never
 * leave the server; the API only says whether they are set.
 */
@customElement("cup-view-admin-system")
export default class CupViewAdminSystem extends LitElement {
  static override styles = [resetStyles, adminStyles];

  settings = new Task(this, {
    task: async () => unwrap(client.getSystemSettings()),
    args: () => [],
  });

  override render() {
    return html`<div class="page-pad">
      <h1>System</h1>
      ${this.settings.render({
        pending: () => html`<p>Lädt …</p>`,
        error: (e) => html`<p class="error">${errorMessage(e)}</p>`,
        complete: (s) =>
          html`<dl>
            ${repeat(
              rows(s),
              ([label]) => label,
              ([label, value]) => html`<dt>${label}</dt>
                <dd>${value}</dd>`,
            )}
          </dl>`,
      })}
    </div>`;
  }
}
