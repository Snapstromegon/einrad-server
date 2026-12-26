import { consume } from "@lit/context";
import { provide } from "@lit/context";
import { css, html, LitElement, nothing } from "lit";
import { customElement, state } from "lit/decorators.js";
import { client } from "../../apiClient.js";
import { type User, userContext } from "../../contexts/user.js";
import "./cup-centered-icon-box.js";
import {
  type SystemStatus,
  systemStatusContext,
} from "../../contexts/systemStatus.js";
import { competitionName } from "../../utils.js";
import { authStyles } from "../../styles/auth.js";
import { iconStyles, resetStyles } from "../../styles/base.js";
import "../ui/cup-banner.js";

@customElement("cup-context-user")
export default class CupContextUser extends LitElement {
  @consume({ context: systemStatusContext, subscribe: true })
  systemStatus: SystemStatus | null = null;

  static override styles = [
    resetStyles,
    iconStyles,
    authStyles,
    css`
      form {
        & #register {
          background: var(--color-primary-strong);
          color: var(--color-on-primary-strong);
        }

        & #pw-reset {
          background: var(--color-surface);
          color: var(--color-error-strong);
        }
      }
    `,
  ];

  @provide({ context: userContext }) user: User | null = null;
  @state() error?: string;

  override render() {
    return this.user
      ? html`<slot @login=${this.getLogin} @logout=${this.getLogin}></slot>`
      : html`<cup-centered-icon-box>
          <form @submit=${this.login}>
            <h1>${competitionName(this.systemStatus?.competition)}</h1>
            <h2>Vereinsanmeldung</h2>
            <p>Die Anmeldung erfolgt vereinsweise. Bitte nur einen Nutzer pro Verein anlegen.</p>
            <p><i>Aus Datenschutzgründen wurden alle Daten aus früheren Jahren gelöscht.</i></p>
            ${this.error ? html`<cup-banner tone="error">${this.error}</cup-banner>` : nothing}
            <label>
              Email
              <input
                type="text"
                name="email"
                placeholder="Email"
                required
                autocomplete="username"
                id="email"
              />
            </label>
            <label>
              Password
              <input
                type="password"
                name="password"
                placeholder="Password"
                autocomplete="current-password"
                required
                id="password"
              />
            </label>
            <div id="action-buttons">
              <button type="submit">
                <i class="material-icon">login</i> Login
              </button>
              <a href="/register" id="register">
                <i class="material-icon">app_registration</i> Registrieren
              </a>
              ${
                this.systemStatus?.smtp_configured
                  ? html`<a href="/request_password_reset" id="pw-reset">
                      <i class="material-icon">key_off</i> Passwort Vergessen
                    </a>`
                  : nothing
              }
            </div>
          </form>
        </cup-centered-icon-box>`;
  }

  constructor() {
    super();
    this.getLogin();
  }

  async login(event: SubmitEvent) {
    event.preventDefault();
    const form = event.target as HTMLFormElement;
    const formData = new FormData(form);
    const response = await client.login({
      body: {
        email: formData.get("email") as string,
        password: formData.get("password") as string,
      },
      // Errors are shown below, not thrown.
      throwOnError: false,
    });
    if (response.response.status === 401) {
      this.error = "Invalid email or password.";
      return;
    }
    if (response.error) {
      this.error = "Login failed.";
      return;
    }
    window.location.reload();
    this.getLogin();
  }

  async getLogin() {
    const response = await fetch("/api/query/whoami");
    if (!response.ok) {
      this.user = null;
      this.requestUpdate();
      return;
    }
    const user = await response.json();
    this.user = user;
    this.error = undefined;
    this.requestUpdate();
    console.log("User context updated", this.user);
  }
}
