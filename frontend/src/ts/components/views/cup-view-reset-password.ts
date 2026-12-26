import { consume } from "@lit/context";
import { html, LitElement, nothing } from "lit";
import { customElement, state } from "lit/decorators.js";
import { client } from "../../apiClient";
import { type User, userContext } from "../../contexts/user";
import "../elements/cup-centered-icon-box.js";
import {
  type SystemStatus,
  systemStatusContext,
} from "../../contexts/systemStatus";
import { competitionName } from "../../utils";
import { authStyles } from "../../styles/auth";
import { iconStyles, resetStyles } from "../../styles/base";
import { getProblemWithPassword } from "../../password";
import "../ui/cup-banner.js";
import { passwordFields } from "../ui/password-fields.js";

@customElement("cup-view-reset-password")
export default class CupViewResetPassword extends LitElement {
  @consume({ context: systemStatusContext, subscribe: true })
  systemStatus: SystemStatus | null = null;

  static override styles = [resetStyles, iconStyles, authStyles];
  @consume({ context: userContext, subscribe: true })
  user: User | null = null;
  @state() error?: string = undefined;

  override render() {
    return html`<cup-centered-icon-box>
      <form @submit=${this.register}>
        <h1>${competitionName(this.systemStatus?.competition)}</h1>
        <h2>Passwort Zurücksetzen</h2>
        ${this.error ? html`<cup-banner tone="error">${this.error}</cup-banner>` : nothing}
        ${passwordFields()}
        <div id="action-buttons">
          <button type="submit">
            <i class="material-icon">key</i> Passwort zurücksetzen
          </button>
          <a href="/request_password_reset">
            <i class="material-icon">mail</i> Neuen Link anfordern
          </a>
        </div>
      </form>
    </cup-centered-icon-box>`;
  }

  async register(event: SubmitEvent) {
    event.preventDefault();
    const token = new URL(window.location.href).searchParams.get("token");
    if (!token) {
      this.error = "Kein Token gefunden.";
      return;
    }
    const form = event.target as HTMLFormElement;
    const formData = new FormData(form);
    const data = Object.fromEntries(formData.entries()) as {
      password: string;
      passwordRepeat: string;
    };
    if (data.password !== data.passwordRepeat) {
      this.error = "Passwörter stimmen nicht überein.";
      return;
    }

    const passwordFail = getProblemWithPassword(data.password);
    if (passwordFail) {
      this.error = passwordFail;
      return;
    }

    const resp = await client.resetPassword({
      body: {
        token,
        new_password: data.password,
      },
      // Errors are shown below, not thrown.
      throwOnError: false,
    });

    if (resp.error) {
      console.error(resp.error);
      this.error =
        (resp.error as { message?: string }).message ||
        "Fehler beim Zurücksetzen.";
      return;
    }

    this.error = undefined;
    window.location.href = "/";
  }
}
