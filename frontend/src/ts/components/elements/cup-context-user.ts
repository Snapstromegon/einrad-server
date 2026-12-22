import { consume } from "@lit/context";
import { provide } from "@lit/context";
import { css, html, LitElement, nothing } from "lit";
import { customElement, state } from "lit/decorators.js";
import { client } from "../../apiClient.js";
import { LivePoll, liveHub } from "../../live-socket.js";
import { type User, userContext } from "../../contexts/user.js";
import "./cup-centered-icon-box.js";
import {
  type SystemStatus,
  systemStatusContext,
} from "../../contexts/systemStatus.js";
import { competitionName } from "../../utils.js";

@customElement("cup-context-user")
export default class CupContextUser extends LitElement {
  @consume({ context: systemStatusContext, subscribe: true })
  systemStatus: SystemStatus | null = null;

  static override styles = css`
    * {
      margin: 0;
      padding: 0;
      box-sizing: border-box;
    }

    .material-icon {
      font-family: "Material Symbols Outlined";
      font-weight: normal;
      font-style: normal;
      font-size: 24px;
      line-height: 1;
      letter-spacing: normal;
      text-transform: none;
      display: inline-block;
      white-space: nowrap;
      word-wrap: normal;
      direction: ltr;
      font-feature-settings: "liga";
      -webkit-font-smoothing: antialiased;
    }

    form {
      display: flex;
      flex-direction: column;
      gap: 1rem;
      background: var(--color-surface);
      padding: 2rem;
      border-radius: 0.5rem;

      & input,
      button,
      a {
        padding: 0.5rem;
      }

      & button,
      a {
        background: var(--color-secondary-strong);
        color: var(--color-on-secondary-strong);
        border: none;
        border-radius: 0.5rem;
        cursor: pointer;
      }

      & #register {
        background: var(--color-primary-strong);
        color: var(--color-on-primary-strong);
      }

      & #pw-reset {
        background: var(--color-surface);
        color: var(--color-error-strong);
      }
    }

    #action-buttons {
      display: flex;
      gap: 1rem;
      flex-wrap: wrap;

      & button,
      & a {
        flex-grow: 1;
        display: flex;
        align-items: center;
        gap: 0.5rem;
        padding-right: 1rem;
      }

      & a {
        text-decoration: none;
      }
    }

    label {
      display: flex;
      flex-direction: column;
      gap: 0.5rem;
    }

    #error {
      border: 0.1rem solid var(--color-error);
      color: var(--color-error-strong);
      padding: 0.5rem;
      border-radius: 0.5rem;
    }
  `;

  @provide({ context: userContext }) user: User | null = null;
  @state() error?: string;

  // Roles may change any time: menu and permissions follow.
  live = new LivePoll(
    this,
    () => (this.user ? [`user.${this.user.id}`] : []),
    () => this.getLogin(),
    Infinity,
  );
  /** The last answer about who is logged in; unset before the first. */
  private loginId?: string | null;

  override render() {
    return this.user
      ? html`<slot @login=${this.getLogin} @logout=${this.getLogin}></slot>`
      : html`<cup-centered-icon-box>
          <form @submit=${this.login}>
            <h1>${competitionName(this.systemStatus?.competition)}</h1>
            <h2>Vereinsanmeldung</h2>
            <p>Die Anmeldung erfolgt vereinsweise. Bitte nur einen Nutzer pro Verein anlegen.</p>
            <p><i>Aus Datenschutzgründen wurden alle Daten aus früheren Jahren gelöscht.</i></p>
            ${this.error ? html`<p id="error">${this.error}</p>` : nothing}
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
    // A restarting server or a proxy error says nothing about the login.
    if (!response.ok && response.status !== 401 && this.user) {
      throw new Error(`whoami: ${response.status}`);
    }
    const user: User | null = response.ok ? await response.json() : null;
    const id = user?.id ?? null;
    if (this.loginId !== undefined && this.loginId !== id) {
      liveHub.reconnect();
    }
    this.loginId = id;
    if (JSON.stringify(user) !== JSON.stringify(this.user)) {
      this.user = user;
      this.error = undefined;
      this.requestUpdate();
    }
  }
}
