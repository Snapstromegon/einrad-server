import { css, html, LitElement, nothing } from "lit";
import { customElement, query, state } from "lit/decorators.js";
import { tokenFromHref, withoutToken } from "../setup-token.js";
import { databaseErrorText, tokenFromInput } from "../setup-wizard.js";
import "./cup-setup-wizard.js";

type Phase = "checking" | "locked" | "database" | "unlocked" | "done";

/**
 * The setup shell of the first-run setup: unlocks the setup API with the
 * setup token (from the address or typed in), then shows the wizard, after
 * the database step if the server has no database yet. The
 * wizard stays mounted (hidden) when the setup session ends, so a long form
 * isn't lost; it is shown again after the token was entered again.
 */
@customElement("cup-setup")
export class CupSetup extends LitElement {
  static override styles = css`
    :host {
      display: block;
      max-width: 32rem;
      margin: 3rem auto;
      padding: 0 1rem;
      font-family: system-ui, sans-serif;
      line-height: 1.5;
      color-scheme: light dark;
    }
    form {
      display: flex;
      gap: 0.5rem;
      flex-wrap: wrap;
      align-items: end;
    }
    label {
      flex: 1 0 100%;
    }
    input {
      flex: 1 1 16rem;
      padding: 0.5rem;
      font: inherit;
    }
    .box {
      border: 2px solid currentColor;
      border-radius: 0.25rem;
      padding: 0.5rem 0.75rem;
    }
    h2:focus {
      outline: none;
    }
    [hidden] {
      display: none;
    }
    button {
      padding: 0.5rem 1rem;
      font: inherit;
    }
    .error {
      color: firebrick; /* color-literal-ok: the shell loads no theme */
    }
  `;

  @state() private phase: Phase = "checking";
  @state() private error = "";
  @state() private restartRequired = false;
  /** What went wrong before the setup turned out to be saved. */
  @state() private message = "";
  /** Whether the wizard was shown, so it is mounted from then on. */
  @state() private wizardMounted = false;
  /** What the server suggests for the database path. */
  @state() private suggestedPath = "./db.sqlite";
  @state() private databaseError = "";
  /** The line to add to the env file by hand, if it couldn't be written. */
  @state() private databaseLine = "";
  @state() private databaseBusy = false;
  @query("input") private input?: HTMLInputElement;
  @query("[data-focus]") private focusTarget?: HTMLElement;

  override connectedCallback() {
    super.connectedCallback?.();
    void this.start();
  }

  private show(phase: Phase) {
    this.phase = phase;
    if (phase === "unlocked") this.wizardMounted = true;
    // Typed passwords don't stay in a hidden form.
    if (phase === "done") this.wizardMounted = false;
    if (phase !== "unlocked") {
      void this.updateComplete.then(() => this.focusTarget?.focus());
    }
  }

  private async done(response: Response) {
    const body = await response.json().catch(() => ({}));
    this.restartRequired = body.restart_required === true;
    this.show("done");
  }

  private async start() {
    try {
      const token = tokenFromHref(location.href);
      if (token) {
        // The token must not stay in the address bar or the history.
        history.replaceState(history.state, "", withoutToken(location.href));
        await this.exchange(token);
        return;
      }
      const response = await fetch("/api/setup/session");
      if (response.status === 410) {
        await this.done(response);
      } else {
        if (response.ok) await this.afterUnlock();
        else this.show("locked");
      }
    } catch {
      this.error = "Der Server ist nicht erreichbar.";
      this.show("locked");
    }
  }

  /**
   * After the token is accepted: a server with no database asks for its path
   * first; once it has one, the wizard follows.
   */
  private async afterUnlock() {
    try {
      const response = await fetch("/api/setup/database");
      if (response.status === 401) {
        this.show("locked");
        return;
      }
      const body = response.ok ? await response.json().catch(() => ({})) : {};
      if (body.needed === true) {
        if (typeof body.suggested_path === "string") {
          this.suggestedPath = body.suggested_path;
        }
        this.show("database");
        return;
      }
    } catch {
      // The setup page works without the database step.
    }
    this.show("unlocked");
  }

  private async submitDatabase(event: SubmitEvent) {
    event.preventDefault();
    const path = this.input?.value ?? "";
    this.databaseError = "";
    this.databaseLine = "";
    this.databaseBusy = true;
    try {
      const response = await fetch("/api/setup/database", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ path }),
      });
      if (response.ok) {
        await this.waitForSetup();
        return;
      }
      if (response.status === 401) {
        this.onLocked();
        return;
      }
      const body = await response.json().catch(() => ({}));
      this.databaseError = databaseErrorText(response.status, body);
      this.databaseLine = typeof body.line === "string" ? body.line : "";
    } catch {
      this.databaseError = "Der Server ist nicht erreichbar.";
    } finally {
      this.databaseBusy = false;
    }
  }

  /**
   * The server connects the new database and migrates it; the setup proper
   * answers when that is done.
   */
  private async waitForSetup() {
    for (let attempt = 0; attempt < 120; attempt++) {
      try {
        const response = await fetch("/api/setup/database");
        if (response.ok) {
          const body = await response.json().catch(() => ({}));
          if (body.needed === false) {
            this.show("unlocked");
            return;
          }
        } else if (response.status === 401) {
          this.onLocked();
          return;
        } else if (response.status === 410) {
          await this.done(response);
          return;
        }
      } catch {
        // The server is between the two steps.
      }
      await new Promise((resolve) => setTimeout(resolve, 500));
    }
    this.databaseError =
      "Die Datenbank wurde gespeichert, aber der Server antwortet nicht. Prüfe das Log des Servers.";
  }

  /** Trades the token (or a pasted URL) for the setup cookie. */
  private async exchange(token: string) {
    this.error = "";
    try {
      const response = await fetch("/api/setup/session", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ token }),
      });
      if (response.ok) {
        await this.afterUnlock();
      } else if (response.status === 410) {
        await this.done(response);
      } else {
        this.error =
          response.status === 401
            ? "Der Einrichtungs-Token ist ungültig."
            : `Der Server antwortete mit ${response.status}.`;
        this.show("locked");
      }
    } catch {
      this.error = "Der Server ist nicht erreichbar.";
      this.show("locked");
    }
  }

  private async submit(event: SubmitEvent) {
    event.preventDefault();
    await this.exchange(tokenFromInput(this.input?.value ?? ""));
  }

  private onLocked() {
    this.error =
      "Die Einrichtungs-Sitzung ist abgelaufen. Gib den Token noch einmal ein, deine Eingaben bleiben erhalten.";
    this.show("locked");
  }

  private onGone(
    event: CustomEvent<{ restartRequired: boolean; message: string }>,
  ) {
    this.restartRequired = event.detail.restartRequired;
    this.message = event.detail.message;
    this.show("done");
  }

  private renderLocked() {
    return html`<h2 tabindex="-1" data-focus>Dieser Server wird gerade eingerichtet</h2>
      <p>
        Gib den Einrichtungs-Token ein. Du findest ihn im Log des Servers oder
        in der Datei einrad-server-setup-token.txt neben der Konfiguration.
        Auch der ganze Link funktioniert.
      </p>
      <form @submit=${this.submit}>
        <label for="setup-token">Einrichtungs-Token oder Link</label>
        <input
          id="setup-token"
          type="password"
          name="token"
          autocomplete="off"
          aria-describedby=${this.error ? "token-error" : nothing}
          aria-invalid=${this.error ? "true" : "false"}
          required
        />
        <button type="submit">Weiter</button>
      </form>
      ${
        this.error
          ? html`<p class="error" id="token-error" role="alert">${this.error}</p>`
          : nothing
      }`;
  }

  private renderDatabase() {
    return html`<h2 tabindex="-1" data-focus>Datenbank</h2>
      <p>
        Für diesen Server ist noch keine Datenbank eingestellt. Gib den Pfad
        der SQLite-Datei an. Sie wird angelegt, falls es sie noch nicht gibt,
        und der Pfad wird als DATABASE_URL in die Datei .env geschrieben.
        Ein relativer Pfad gilt ab dem Ordner, in dem der Server läuft.
      </p>
      <form @submit=${this.submitDatabase}>
        <label for="database-path">Pfad der Datenbank</label>
        <input
          id="database-path"
          name="path"
          autocomplete="off"
          .value=${this.suggestedPath}
          aria-describedby=${this.databaseError ? "database-error" : nothing}
          aria-invalid=${this.databaseError ? "true" : "false"}
          required
        />
        <button type="submit" ?disabled=${this.databaseBusy}>
          ${this.databaseBusy ? "Einen Moment …" : "Weiter"}
        </button>
      </form>
      ${
        this.databaseError
          ? html`<p class="error" id="database-error" role="alert">
              ${this.databaseError}
            </p>`
          : nothing
      }
      ${
        this.databaseLine
          ? html`<p class="box">
              Trage diese Zeile von Hand in die .env ein und starte den Server
              neu: <code>${this.databaseLine}</code>
            </p>`
          : nothing
      }`;
  }

  private renderDone() {
    return html`<h2 tabindex="-1" data-focus>Einrichtung abgeschlossen</h2>
      <p>Die Ersteinrichtung dieses Servers ist abgeschlossen.</p>
      ${this.message ? html`<p class="box" role="note">${this.message}</p>` : nothing}
      ${
        this.restartRequired
          ? html`<p class="box" role="note">
              Der Server muss neu gestartet werden, damit die Einstellungen
              gelten.
            </p>`
          : nothing
      }
      <p><a href="/admin-competition">Zum Login</a></p>`;
  }

  override render() {
    return html`<h1>Ersteinrichtung</h1>
      ${this.phase === "checking" ? html`<p>Einen Moment …</p>` : nothing}
      ${this.phase === "locked" ? this.renderLocked() : nothing}
      ${this.phase === "database" ? this.renderDatabase() : nothing}
      ${this.phase === "done" ? this.renderDone() : nothing}
      ${
        this.wizardMounted
          ? html`<cup-setup-wizard
              ?hidden=${this.phase !== "unlocked"}
              ?active=${this.phase === "unlocked"}
              @setup-locked=${this.onLocked}
              @setup-gone=${this.onGone}
            ></cup-setup-wizard>`
          : nothing
      }`;
  }
}

declare global {
  interface HTMLElementTagNameMap {
    "cup-setup": CupSetup;
  }
}
