import { consume } from "@lit/context";
import { html, LitElement, nothing } from "lit";
import { customElement, state } from "lit/decorators.js";
import { client } from "../../apiClient";
import "../elements/cup-centered-icon-box.js";
import {
  type SystemStatus,
  systemStatusContext,
} from "../../contexts/systemStatus";
import { competitionName } from "../../utils";
import { authStyles } from "../../styles/auth";
import { iconStyles, resetStyles } from "../../styles/base";
import "../ui/cup-banner.js";

@customElement("cup-view-request-password-reset")
export default class CupViewRequestPasswordReset extends LitElement {
  @consume({ context: systemStatusContext, subscribe: true })
  systemStatus: SystemStatus | null = null;

  static override styles = [resetStyles, iconStyles, authStyles];
  @state() error?: string = undefined;

  override render() {
    return html`<cup-centered-icon-box>
        <form @submit=${this.register}>
          <h1>${competitionName(this.systemStatus?.competition)}</h1>
          <h2>Passwort zurücksetzen</h2>
          <p>Du bekommst von uns eine Mail mit einem Link, mit dem du dein Passwort zurücksetzen kannst.</p>
          ${this.error ? html`<cup-banner tone="error">${this.error}</cup-banner>` : nothing}
          <label>
            E-Mail
            <input type="text" name="email" placeholder="E-Mail" required />
          </label>
          <div id="action-buttons">
            <button type="submit">
              <i class="material-icon">key_off</i> Passwort Zurücksetzen
            </button>
            <a href="/" id="login">
              <i class="material-icon">login</i> Zurück zum Login
            </a>
          </div>
        </form>
  </cup-centered-icon-box>`;
  }

  async register(event: SubmitEvent) {
    event.preventDefault();
    const form = event.target as HTMLFormElement;
    const formData = new FormData(form);
    const data = Object.fromEntries(formData.entries()) as {
      email: string;
    };

    const resp = await client.requestPasswordReset({
      body: {
        email: data.email,
      },
      // Errors are shown below, not thrown.
      throwOnError: false,
    });

    if (resp.error) {
      this.error = (resp.error as { message?: string }).message || "";
      return;
    }

    alert(
      "Falls ein Konto mit dieser Adresse existiert, wurde eine Mail versendet.",
    );
    window.location.href = "/";
  }
}
