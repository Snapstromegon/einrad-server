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
import { getProblemWithPassword } from "../../password";
import "../ui/cup-banner.js";
import { passwordFields } from "../ui/password-fields.js";

@customElement("cup-view-register")
export default class CupViewRegister extends LitElement {
  static override styles = [resetStyles, iconStyles, authStyles];
  @consume({ context: systemStatusContext, subscribe: true })
  systemStatus: SystemStatus | null = null;
  @state() error?: string = undefined;

  override render() {
    return html`<cup-centered-icon-box>
      <form @submit=${this.register}>
        <h1>${competitionName(this.systemStatus?.competition)}</h1>
        <h2>Registrierung</h2>
        ${this.error ? html`<cup-banner tone="error">${this.error}</cup-banner>` : nothing}
        ${
          this.systemStatus?.can_register
            ? html`
              <label>
                Name
                <input type="text" name="name" placeholder="Name" required />
              </label>
              <label>
                E-Mail
                <input type="text" name="email" placeholder="E-Mail" required />
              </label>
              ${passwordFields()}
              <div id="action-buttons">
                <button type="submit">
                  <i class="material-icon">app_registration</i> Registrieren
                </button>
                <a href="/" id="login">
                  <i class="material-icon">login</i> Zurück zum Login
                </a>
              </div>
            `
            : html`
              <p>Die Registrierung ist geschlossen!</p>
              <div id="action-buttons">
                <a href="/" id="login">
                  <i class="material-icon">login</i> Zurück zum Login
                </a>
              </div>
            `
        }
      </form>
    </cup-centered-icon-box>`;
  }

  async register(event: SubmitEvent) {
    event.preventDefault();
    const form = event.target as HTMLFormElement;
    const formData = new FormData(form);
    const data = Object.fromEntries(formData.entries()) as {
      name: string;
      email: string;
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

    if (data.email.includes("@") === false) {
      this.error = "E-Mail ist nicht gültig.";
      return;
    }

    const resp = await client.register({
      body: {
        name: data.name,
        email: data.email,
        password: data.password,
      },
      // Errors are shown below, not thrown.
      throwOnError: false,
    });

    if (resp.error) {
      console.error(resp.error);
      this.error =
        (resp.error as { message?: string }).message ||
        "Fehler bei der Registrierung.";
      return;
    }

    this.error = undefined;
    window.location.href = "/";
  }
}
