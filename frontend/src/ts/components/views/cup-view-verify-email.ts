import { consume } from "@lit/context";
import { Task } from "@lit/task";
import { css, html, LitElement } from "lit";
import { customElement } from "lit/decorators.js";
import { client } from "../../apiClient";
import { type User, userContext } from "../../contexts/user";
import "../elements/cup-centered-icon-box.js";
import {
  type SystemStatus,
  systemStatusContext,
} from "../../contexts/systemStatus";
import { competitionName } from "../../utils";
import { authStyles } from "../../styles/auth";
import { resetStyles } from "../../styles/base";
import "../ui/cup-banner.js";

@customElement("cup-view-verify-email")
export default class CupViewVerifyEmail extends LitElement {
  @consume({ context: systemStatusContext, subscribe: true })
  systemStatus: SystemStatus | null = null;

  static override styles = [
    resetStyles,
    authStyles,
    css`
      #status {
        display: flex;
        flex-direction: column;
        gap: 1rem;
        padding: 2rem;
      }
    `,
  ];
  @consume({ context: userContext, subscribe: true })
  user: User | null = null;

  verificationTask = new Task(this, {
    task: async () => {
      const url = new URL(window.location.href);
      const token = url.searchParams.get("token");
      if (!token) {
        throw new Error("Kein Token gefunden.");
      }
      const resp = await client.verifyEmail({
        body: { token },
        // Errors are shown below, not thrown.
        throwOnError: false,
      });
      if (resp.error) {
        throw new Error((resp.error as { message?: string }).message || "");
      }
      window.location.href = "/";
    },
    args: () => [],
  });

  override render() {
    return html`<cup-centered-icon-box>
      <div id="status">
        <h1>${competitionName(this.systemStatus?.competition)}</h1>
        <h2>Email Validierung</h2>
        ${this.verificationTask.render({
          complete: () => html`<p>Email erfolgreich verifiziert!</p>`,
          pending: () => html`<p>Verifiziere Email...</p>`,
          error: () =>
            html`<cup-banner tone="error"
              >Fehler: ${(this.verificationTask.error as Error).message}</cup-banner
            >`,
        })}
        <a href="/">Zurück zur Startseite</a>
      </div>
    </cup-centered-icon-box>`;
  }
}
