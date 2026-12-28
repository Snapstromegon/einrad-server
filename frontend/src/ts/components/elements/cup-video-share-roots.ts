import { css, html, LitElement, nothing } from "lit";
import { customElement, property, state } from "lit/decorators.js";
import { failureText, unwrap } from "../../api";
import { client, type schemas } from "../../apiClient";
import { text } from "../../form-data";
import { adminStyles } from "../../styles/admin";
import { resetStyles } from "../../styles/base";
import { type Connection, renderConnection } from "./connection-result";

type Profile = schemas.NextcloudProfile;
type ShareRoot = schemas.VideoShareRoot;

/**
 * Lists, adds, edits and deletes the share roots of one `scope` (the system's
 * or the event's): public Nextcloud shares with their password, optionally
 * mapped to a profile and its user folder for shares that don't allow
 * downloads. The password is write-only and stays
 * only while the link does. Fires `changed` after every save or
 * delete so the owner can load the list again. With `readonly` it only lists,
 * e.g. the system's share roots in an event.
 */
@customElement("cup-video-share-roots")
export default class CupVideoShareRoots extends LitElement {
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

  @property({ attribute: false }) roots: ShareRoot[] = [];
  /** The profiles a share root can be mapped to. */
  @property({ attribute: false }) profiles: Profile[] = [];
  @property() scope: ShareRoot["scope"] = "event";
  @property({ type: Boolean }) readonly = false;
  @state() private editing: ShareRoot | null = null;
  @state() private busy = false;
  @state() private error = "";
  @state() private connection: Connection | null = null;

  override render() {
    const rows = this.roots.map((root) => {
      const profile = this.profiles.find((p) => p.id === root.profile_id);
      return html`<div class="row">
        <code>${root.instance_url}/s/${root.share_token ?? "…"}</code>
        ${root.has_password ? "mit Passwort" : "ohne Passwort"}
        ${profile ? html`→ ${profile.name}: ${root.folder_path}` : nothing}
        ${
          this.readonly
            ? nothing
            : html`<button
                  class="btn"
                  data-id=${root.id}
                  ?disabled=${this.busy}
                  @click=${this.edit}
                >
                  Bearbeiten
                </button>
                <button
                  class="btn danger"
                  data-id=${root.id}
                  ?disabled=${this.busy}
                  @click=${this.delete}
                >
                  Löschen
                </button>`
        }
      </div>`;
    });
    return html`<section>
      <h3>${this.scope === "system" ? "Freigaben (Share-Roots, System)" : "Freigaben (Share-Roots)"}</h3>
      <p class="muted">
        Öffentliche Freigaben mit ihrem Passwort. Erlaubt eine Freigabe keine
        Downloads, ordne sie einem Profil und dessen Benutzerordner zu.${
          this.readonly
            ? " Diese Freigaben pflegt der Systemadmin für alle Veranstaltungen."
            : ""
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
    const profileOptions = this.profiles.map(
      (profile) =>
        html`<option
          value=${profile.id}
          ?selected=${editing?.profile_id === profile.id}
        >
          ${profile.scope === "system" ? `${profile.name} (System)` : profile.name}
        </option>`,
    );
    return html`<form @submit=${this.save} @input=${this.clearResult}>
        <h4>${editing ? "Freigabe bearbeiten" : "Freigabe hinzufügen"}</h4>
        <input class="inline" name="share_link" type="url" placeholder="https://cloud.example.org/s/AbC123" aria-label="Link der Freigabe" required .value=${editing ? `${editing.instance_url}/s/${editing.share_token}` : ""} />
        <input class="inline" name="password" type="password" autocomplete="new-password" placeholder=${editing?.has_password ? "unverändert" : "Passwort (optional)"} aria-label="Passwort der Freigabe" />
        ${
          editing?.has_password
            ? html`<label
                ><input type="checkbox" name="clear_password" /> Passwort
                entfernen</label
              >`
            : nothing
        }
        <select name="profile_id" aria-label="Profil für den Benutzerordner">
          <option value="" ?selected=${!editing?.profile_id}>Kein Profil</option>
          ${profileOptions}
        </select>
        <input class="inline" name="folder_path" placeholder="Ordner im Profil (mit Profil)" aria-label="Ordner im Benutzerordner" .value=${editing?.folder_path ?? ""} />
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

  /** Runs `change`; on success tells the owner the share roots changed. */
  private async run(context: string, change: () => Promise<unknown>) {
    this.error = "";
    this.busy = true;
    try {
      await change();
      this.dispatchEvent(new Event("changed"));
      return true;
    } catch (error) {
      this.error = failureText(context, error);
      return false;
    } finally {
      this.busy = false;
    }
  }

  /** The form's current values, as `saveVideoShareRoot` and the test take them. */
  private body(form: HTMLFormElement) {
    const data = new FormData(form);
    return {
      scope: this.scope,
      id: this.editing?.id ?? null,
      share_link: text(data, "share_link"),
      password: text(data, "password") || null,
      clear_password: data.has("clear_password"),
      profile_id: text(data, "profile_id") || null,
      folder_path: text(data, "folder_path") || null,
    };
  }

  private save = async (event: SubmitEvent) => {
    event.preventDefault();
    const form = event.target as HTMLFormElement;
    const body = this.body(form);
    if (
      await this.run("Freigabe nicht gespeichert", () =>
        unwrap(client.saveVideoShareRoot({ body })),
      )
    ) {
      this.editing = null;
      this.connection = null;
      form.reset();
    }
  };

  private test = async (event: Event) => {
    const form = (event.currentTarget as HTMLElement).closest("form");
    if (!form?.reportValidity()) return;
    this.error = "";
    this.busy = true;
    try {
      this.connection = await unwrap(
        client.testVideoShareRoot({ body: this.body(form) }),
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
    this.editing = this.roots.find((r) => r.id === id) ?? null;
  }

  private cancel() {
    this.editing = null;
  }

  private delete = (event: Event) => {
    const id = (event.currentTarget as HTMLElement).dataset.id ?? "";
    return this.run("Freigabe nicht gelöscht", () =>
      unwrap(client.deleteVideoShareRoot({ body: { scope: this.scope, id } })),
    );
  };
}
