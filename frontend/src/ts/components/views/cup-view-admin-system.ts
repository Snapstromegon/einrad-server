import { Task } from "@lit/task";
import { renderKeepingValueWhileReloading } from "../../task";
import { html, LitElement, nothing } from "lit";
import { customElement, state } from "lit/decorators.js";
import { repeat } from "lit/directives/repeat.js";
import { errorMessage, unwrap } from "../../api";
import { client, type schemas } from "../../apiClient";
import { adminStyles } from "../../styles/admin";
import { resetStyles } from "../../styles/base";
import { withRole } from "../../roles";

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

  users = new Task(this, {
    task: async () => unwrap(client.listUsers()),
    args: () => [],
  });

  /** Users whose role update is in flight. */
  @state() updating = new Set<string>();
  @state() error: string | null = null;

  /** Sends the user's full role set, so only `system_admin` changes. */
  async onToggle(e: Event) {
    const input = e.currentTarget as HTMLInputElement;
    const user = this.users.value?.find((u) => u.id === input.dataset.userId);
    if (!user) {
      return;
    }
    this.updating = new Set(this.updating).add(user.id);
    this.error = null;
    try {
      await unwrap(
        client.setUserRoles({
          body: {
            user_id: user.id,
            roles: withRole(user.roles, "system_admin", input.checked),
          },
        }),
      );
    } catch (e) {
      input.checked = !input.checked; // lit would not reset an unchanged binding
      this.error = `Systemadmin konnte nicht geändert werden: ${errorMessage(e)}`;
    }
    this.updating.delete(user.id);
    this.updating = new Set(this.updating);
    await this.users.run();
  }

  override render() {
    return html`<div class="page-pad">
      <h1>System</h1>
      ${renderKeepingValueWhileReloading(this.settings, {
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
      <h2>Nutzer</h2>
      ${this.error ? html`<p class="error" role="alert">${this.error}</p>` : nothing}
      ${renderKeepingValueWhileReloading(this.users, {
        pending: () => html`<p>Lädt …</p>`,
        error: (e) => html`<p class="error">${errorMessage(e)}</p>`,
        complete: (users) =>
          html`<table class="dense fit">
            <thead>
              <tr>
                <th>Name</th>
                <th>E-Mail</th>
                <th class="role">Systemadmin</th>
              </tr>
            </thead>
            <tbody>
              ${repeat(
                users,
                (u) => u.id,
                (u) => html`<tr>
                  <td>${u.name}</td>
                  <td><a href="mailto:${u.email}">${u.email}</a></td>
                  <td class="role">
                    <input
                      type="checkbox"
                      aria-label="${u.name}: Systemadmin"
                      .checked=${u.roles.includes("system_admin")}
                      ?disabled=${this.updating.has(u.id)}
                      data-user-id=${u.id}
                      @change=${this.onToggle}
                    />
                  </td>
                </tr>`,
              )}
            </tbody>
          </table>`,
      })}
    </div>`;
  }
}
