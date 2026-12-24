import { css, html, LitElement, nothing } from "lit";
import { customElement, property, state } from "lit/decorators.js";
import { failureText, unwrap } from "../../api";
import { client, type schemas } from "../../apiClient";
import { text } from "../../form-data";
import { adminStyles } from "../../styles/admin";
import { resetStyles } from "../../styles/base";
import { type Connection, renderConnection } from "./connection-result";

type Profile = schemas.NextcloudProfile;

/** Fired on `window` after a profile was saved or deleted. */
export const NEXTCLOUD_PROFILES_CHANGED = "cup-nextcloud-profiles-changed";

/**
 * Lists, adds, edits and deletes the Nextcloud profiles of one `scope` (the
 * system's or the event's): a read-only WebDAV login (app password) per
 * Nextcloud instance. The app password is write-only: the server never sends
 * it, and an empty field keeps the stored one while URL and username stay.
 * Fires `changed` after every
 * save or delete so the owner can load the list again. With `readonly` it
 * only lists, e.g. the system's profiles in an event.
 */
@customElement("cup-nextcloud-profiles")
export default class CupNextcloudProfiles extends LitElement {
  static override styles = [
    resetStyles,
    adminStyles,
    css`
      /* Framed inside the video section: its own Speichern saves only this. */
      section {
        margin-top: 0.75rem;
        padding: 0.5rem 0.75rem 0.75rem;
        border: 1px dashed var(--color-border);
        border-radius: 4px;
      }

      h3 {
        margin-top: 0;
      }

      p {
        margin: 0.25rem 0;
      }

      .row {
        display: flex;
        flex-wrap: wrap;
        gap: 0.5rem;
        align-items: center;
        padding: 0.25rem 0;
        border-top: 1px solid var(--color-border);
      }
    `,
  ];

  @property({ attribute: false }) profiles: Profile[] = [];
  @property() scope: Profile["scope"] = "event";
  @property({ type: Boolean }) readonly = false;
  @state() private editing: Profile | null = null;
  @state() private busy = false;
  @state() private error = "";
  @state() private connection: Connection | null = null;

  override render() {
    const rows = this.profiles.map(
      (profile) =>
        html`<div class="row">
          <b>${profile.name}</b> ${profile.username} @ ${profile.instance_url}
          ${
            this.readonly
              ? nothing
              : html`<button
                    class="btn"
                    data-id=${profile.id}
                    ?disabled=${this.busy}
                    @click=${this.edit}
                  >
                    Bearbeiten
                  </button>
                  <button
                    class="btn danger"
                    data-id=${profile.id}
                    ?disabled=${this.busy}
                    @click=${this.delete}
                  >
                    Löschen
                  </button>`
          }
        </div>`,
    );
    return html`<section>
      <h3>${this.scope === "system" ? "Nextcloud-Profile (System)" : "Nextcloud-Profile"}</h3>
      <p class="muted">
        Ein eigener, nur lesender WebDAV-Zugang (App-Passwort) je Nextcloud.
        Das Passwort wird nie angezeigt${
          this.readonly
            ? ". Diese Profile pflegt der Systemadmin für alle Veranstaltungen."
            : "; ein leeres Feld lässt es unverändert, solange URL und Benutzername gleich bleiben."
        }
      </p>
      ${
        this.error
          ? html`<div class="error-banner" role="alert">${this.error}</div>`
          : nothing
      }
      ${rows}
      ${this.readonly ? nothing : this.renderForm()}
    </section>`;
  }

  private renderForm() {
    const editing = this.editing;
    return html`<form @submit=${this.save} @input=${this.clearResult}>
        <h4>${editing ? "Profil bearbeiten" : "Profil hinzufügen"}</h4>
        <input class="inline" name="name" placeholder="Name" aria-label="Name" required .value=${editing?.name ?? ""} />
        <input class="inline" name="instance_url" type="url" placeholder="https://cloud.example.org" aria-label="Nextcloud-URL" required .value=${editing?.instance_url ?? ""} />
        <input class="inline" name="username" placeholder="Benutzername" aria-label="Benutzername" required .value=${editing?.username ?? ""} />
        <input class="inline" name="app_password" type="password" autocomplete="new-password" placeholder=${editing ? "unverändert" : "App-Passwort"} aria-label="App-Passwort" ?required=${!editing} />
        <button class="btn" ?disabled=${this.busy}>Speichern</button>
        <button type="button" class="btn" ?disabled=${this.busy} @click=${this.test}>
          Verbindung testen
        </button>
        ${renderConnection(this.connection)}
        ${
          editing
            ? html`<button type="button" class="btn" @click=${this.cancel}>
                Abbrechen
              </button>`
            : nothing
        }
      </form>`;
  }

  /** Runs `change`; on success tells the owner the profiles changed. */
  private async run(context: string, change: () => Promise<unknown>) {
    this.error = "";
    this.busy = true;
    try {
      await change();
      this.dispatchEvent(new Event("changed"));
      window.dispatchEvent(new Event(NEXTCLOUD_PROFILES_CHANGED));
      return true;
    } catch (error) {
      this.error = failureText(context, error);
      return false;
    } finally {
      this.busy = false;
    }
  }

  /** The form's current values, as `saveNextcloudProfile` and the test take them. */
  private body(form: HTMLFormElement) {
    const data = new FormData(form);
    return {
      scope: this.scope,
      id: this.editing?.id ?? null,
      name: text(data, "name"),
      instance_url: text(data, "instance_url"),
      username: text(data, "username"),
      app_password: text(data, "app_password") || null,
    };
  }

  private save = async (event: SubmitEvent) => {
    event.preventDefault();
    const form = event.target as HTMLFormElement;
    const body = this.body(form);
    if (
      await this.run("Profil nicht gespeichert", () =>
        unwrap(client.saveNextcloudProfile({ body })),
      )
    ) {
      this.editing = null;
      this.connection = null;
      form.reset();
    }
  };

  private test = async (event: Event) => {
    const form = (event.currentTarget as HTMLElement).closest("form");
    if (!form) return;
    // A new profile needs all its fields to be tested.
    if (!form.reportValidity()) return;
    this.error = "";
    this.busy = true;
    try {
      this.connection = await unwrap(
        client.testNextcloudProfile({ body: this.body(form) }),
      );
    } catch (error) {
      this.error = failureText("Verbindung nicht getestet", error);
    } finally {
      this.busy = false;
    }
  };

  private clearResult() {
    this.connection = null;
  }

  private edit(event: Event) {
    const id = (event.currentTarget as HTMLElement).dataset.id;
    this.editing = this.profiles.find((p) => p.id === id) ?? null;
  }

  private cancel() {
    this.editing = null;
  }

  private delete = (event: Event) => {
    const id = (event.currentTarget as HTMLElement).dataset.id ?? "";
    return this.run("Profil nicht gelöscht", () =>
      unwrap(
        client.deleteNextcloudProfile({ body: { scope: this.scope, id } }),
      ),
    );
  };
}
