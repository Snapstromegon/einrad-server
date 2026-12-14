import { css, html, LitElement, nothing } from "lit";
import { customElement, state } from "lit/decorators.js";
import { failureText, unwrap } from "../../api";
import { client, type schemas } from "../../apiClient";
import { toLocalInput, toOffsetTime } from "../../competition";
import { adminStyles } from "../../styles/admin";
import { iconStyles, resetStyles } from "../../styles/base";
import { videoModeUses } from "../../video-qualification";

type Loaded = schemas.VideoQualificationSettings;
type Settings = Loaded["settings"];
type Mode = Settings["mode"];
type Source = NonNullable<Settings["form_source"]>;
type ActType = Settings["eligible_act_types"][number];
type Profile = Loaded["nextcloud_profiles"][number];
type ShareRoot = Loaded["share_roots"][number];
type Contact = Settings["event_contacts"][number];
type ContactList = "eventContacts" | "stateRepresentatives";

const MODES: [Mode, string][] = [
  ["off", "Aus"],
  ["link_to_form", "Link zum Formular"],
  ["link_tracking", "Link + Verfolgung"],
  ["on", "Ein"],
  ["on_without_rep_mail", "Ein, ohne Mail an die Vertreter"],
];

const SOURCES: [Source, string][] = [
  ["bundled", "PDF aus der Anwendung (Antrag 2026)"],
  ["official", "Offizielle URL des Verbands"],
  ["custom", "Eigene URL"],
  ["uploaded", "Hochgeladenes PDF"],
];

const ACT_TYPES: [ActType, string][] = [
  ["single", "Einzelkür"],
  ["pair", "Paarkür"],
  ["group_small", "Kleingruppe"],
  ["group_large", "Großgruppe"],
];

/** A form field's text, trimmed; empty if it's missing. */
const text = (data: FormData, name: string) => {
  const value = data.get(name);
  return typeof value === "string" ? value.trim() : "";
};

/**
 * The event's video qualification settings (Admin, #415, ADR 0030): mode,
 * form source, instructions, contacts, eligible act types and deadline, plus
 * the Nextcloud profiles and share roots the videos are fetched from.
 * Passwords are write-only: the server never sends them, and an empty field
 * keeps the stored one.
 */
@customElement("cup-video-qualification-settings")
export default class CupVideoQualificationSettings extends LitElement {
  static override styles = [
    resetStyles,
    iconStyles,
    adminStyles,
    css`
      section {
        max-width: 64rem;
        margin-top: 1rem;
      }

      p {
        margin: 0.25rem 0;
      }

      label {
        display: block;
        margin: 0.5rem 0;
      }

      [hidden] {
        display: none;
      }

      .contact {
        display: flex;
        gap: 0.5rem;
        margin-bottom: 0.5rem;
      }

      textarea {
        width: 100%;
        min-height: 4rem;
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

  @state() private loaded: Loaded | null = null;
  @state() private mode: Mode = "off";
  @state() private source: Source | "" = "";
  @state() private eventContacts: Contact[] = [];
  @state() private stateRepresentatives: Contact[] = [];
  @state() private editingProfile: Profile | null = null;
  @state() private editingRoot: ShareRoot | null = null;
  @state() private busy = false;
  @state() private error = "";
  @state() private saved = false;

  override connectedCallback() {
    super.connectedCallback?.();
    void this.run("Einstellungen nicht geladen", () => Promise.resolve());
  }

  /** Runs `change`, then shows the settings it leaves. */
  private async run(context: string, change: () => Promise<unknown>) {
    this.error = "";
    this.saved = false;
    this.busy = true;
    try {
      await change();
      const loaded = await unwrap(client.getVideoQualificationSettings());
      this.mode = loaded.settings.mode;
      this.source = loaded.settings.form_source ?? "";
      this.eventContacts = loaded.settings.event_contacts;
      this.stateRepresentatives = loaded.settings.state_representatives;
      this.loaded = loaded;
    } catch (error) {
      this.error = failureText(context, error);
    } finally {
      this.busy = false;
    }
  }

  override render() {
    const loaded = this.loaded;
    return html`<section>
      <h2>Videoqualifikation</h2>
      ${
        this.error
          ? html`<div class="error-banner" role="alert">${this.error}</div>`
          : nothing
      }
      ${
        this.saved
          ? html`<div class="ok-banner" role="status">Gespeichert.</div>`
          : nothing
      }
      ${
        loaded
          ? html`${this.renderSettings(loaded)}
            ${
              videoModeUses(this.mode).downloads
                ? html`${this.renderProfiles(loaded)} ${this.renderRoots(loaded)}`
                : nothing
            }`
          : nothing
      }
    </section>`;
  }

  private renderSettings(loaded: Loaded) {
    const s = loaded.settings;
    const uses = videoModeUses(this.mode);
    const needsSource = uses.form && !this.source;
    const modeOptions = MODES.map(
      ([value, label]) =>
        html`<option value=${value} ?selected=${this.mode === value}>
          ${label}
        </option>`,
    );
    const sourceOptions = SOURCES.map(
      ([value, label]) =>
        html`<option value=${value} ?selected=${this.source === value}>
          ${label}
        </option>`,
    );
    const actTypeBoxes = ACT_TYPES.map(
      ([value, label]) =>
        html`<label
          ><input
            type="checkbox"
            name="act_type"
            .value=${value}
            ?checked=${s.eligible_act_types.includes(value)}
          />
          ${label}</label
        >`,
    );
    return html`<form @submit=${this.save}>
      <p class="muted">
        Ein Moduswechsel löscht nichts: Anträge und Videos bleiben erhalten,
        „Aus“ verhindert nur neue Anträge der Vereine.
      </p>
      <label
        >Modus
        <select
          name="mode"
          .value=${this.mode}
          @change=${this.chooseMode}
        >
          ${modeOptions}
        </select></label
      >
      <!-- Hidden, not left out: the save reads every value from the form. -->
      <div ?hidden=${!uses.form}>
      <label
        >Quelle des Antragsformulars
        <select
          name="form_source"
          .value=${this.source}
          @change=${this.chooseSource}
        >
          <option value="" ?selected=${!this.source}>Keine gewählt</option>
          ${sourceOptions}
        </select></label
      >
      ${
        needsSource
          ? html`<div class="warn-banner" role="status">
              Wähle eine Quelle, bevor du die Videoqualifikation einschaltest.
            </div>`
          : nothing
      }
      ${
        this.source === "official"
          ? html`<p class="muted"><code>${loaded.official_form_url}</code></p>`
          : nothing
      }
      ${
        this.source === "custom"
          ? html`<label
              >URL des Formulars
              <input
                class="inline"
                type="url"
                name="form_url"
                size="60"
                ?required=${uses.form}
                .value=${s.form_url ?? ""}
            /></label>`
          : nothing
      }
      ${
        this.source === "uploaded"
          ? html`<p>
                ${
                  loaded.uploaded_form_present
                    ? "Ein PDF ist hochgeladen."
                    : "Noch kein PDF hochgeladen."
                }
              </p>
              <input
                type="file"
                accept="application/pdf,.pdf"
                aria-label="Formular als PDF hochladen"
                ?disabled=${this.busy}
                @change=${this.uploadPdf}
              />`
          : nothing
      }
      <label
        >Hinweise für die Vereine
        <textarea name="instructions" .value=${s.instructions}></textarea
      ></label>
      ${this.renderContacts("Kontakte der Veranstaltung", "eventContacts")}
      ${this.renderContacts("Landesvertreter", "stateRepresentatives")}
      <fieldset>
        <legend>Berechtigte Kürarten</legend>
        ${actTypeBoxes}
      </fieldset>
      <label
        >Frist für Anträge (Uhrzeit deines Browsers; danach geschlossen)
        <input
          class="inline"
          type="datetime-local"
          step="1"
          name="deadline"
          .value=${toLocalInput(s.deadline)}
      /></label>
      </div>
      <div class="toolbar">
        <button class="btn primary" ?disabled=${this.busy}>Speichern</button>
      </div>
    </form>`;
  }

  /** A list of contacts with name and address; clubs see them all. */
  private renderContacts(legend: string, list: ContactList) {
    const rows = this[list].map(
      (contact, i) =>
        html`<div class="contact">
          <input
            class="inline"
            size="28"
            placeholder="Name"
            aria-label="Name"
            data-list=${list}
            data-index=${i}
            data-field="name"
            .value=${contact.name}
            @input=${this.editContact}
          />
          <input
            class="inline"
            type="email"
            size="36"
            placeholder="E-Mail"
            aria-label="E-Mail"
            data-list=${list}
            data-index=${i}
            data-field="email"
            .value=${contact.email}
            @input=${this.editContact}
          />
          <button
            type="button"
            class="btn"
            title="Entfernen"
            aria-label="${contact.name || "Kontakt"} entfernen"
            data-list=${list}
            data-index=${i}
            @click=${this.removeContact}
          >
            <span class="material-icon">delete</span>
          </button>
        </div>`,
    );
    return html`<fieldset>
      <legend>${legend}</legend>
      ${rows}
      <button
        type="button"
        class="btn"
        data-list=${list}
        @click=${this.addContact}
      >
        <span class="material-icon">add</span> Hinzufügen
      </button>
    </fieldset>`;
  }

  private editContact(event: Event) {
    const input = event.target as HTMLInputElement;
    const { list, index, field } = input.dataset as {
      list: ContactList;
      index: string;
      field: keyof Contact;
    };
    this[list] = this[list].map((c, i) =>
      i === Number(index) ? { ...c, [field]: input.value } : c,
    );
  }

  private addContact(event: Event) {
    const list = (event.currentTarget as HTMLElement).dataset
      .list as ContactList;
    this[list] = [...this[list], { name: "", email: "" }];
  }

  private removeContact(event: Event) {
    const { list, index } = (event.currentTarget as HTMLElement).dataset;
    this[list as ContactList] = this[list as ContactList].filter(
      (_, i) => i !== Number(index),
    );
  }

  private chooseMode(event: Event) {
    this.mode = (event.target as HTMLSelectElement).value as Mode;
  }

  private chooseSource(event: Event) {
    this.source = (event.target as HTMLSelectElement).value as Source | "";
  }

  private save = async (event: SubmitEvent) => {
    event.preventDefault();
    const data = new FormData(event.target as HTMLFormElement);
    const deadline = text(data, "deadline");
    const settings: Settings = {
      mode: this.mode,
      form_source: this.source || null,
      form_url: text(data, "form_url") || null,
      instructions: text(data, "instructions"),
      event_contacts: this.eventContacts,
      state_representatives: this.stateRepresentatives,
      eligible_act_types: data.getAll("act_type") as ActType[],
      deadline: deadline ? toOffsetTime(deadline) : null,
    };
    await this.run("Einstellungen nicht gespeichert", () =>
      unwrap(client.editVideoQualificationSettings({ body: { settings } })),
    );
    this.saved = !this.error;
  };

  private uploadPdf = async (event: Event) => {
    const input = event.target as HTMLInputElement;
    const chosen = input.files?.[0];
    input.value = "";
    if (!chosen) {
      return;
    }
    const data = new FormData();
    data.append("file", chosen);
    // The generated types don't describe the multipart body.
    const body = data as never;
    await this.run("PDF nicht gespeichert", () =>
      unwrap(client.setVideoFormPdf({ body })),
    );
  };

  private renderProfiles(loaded: Loaded) {
    const editing = this.editingProfile;
    const rows = loaded.nextcloud_profiles.map(
      (profile) =>
        html`<div class="row">
          <b>${profile.name}</b> ${profile.username} @ ${profile.instance_url}
          <button
            class="btn"
            data-id=${profile.id}
            ?disabled=${this.busy}
            @click=${this.editProfile}
          >
            Bearbeiten
          </button>
          <button
            class="btn danger"
            data-id=${profile.id}
            ?disabled=${this.busy}
            @click=${this.deleteProfile}
          >
            Löschen
          </button>
        </div>`,
    );
    return html`<h3>Nextcloud-Profile</h3>
      <p class="muted">
        Ein eigener, nur lesender WebDAV-Zugang (App-Passwort) je Nextcloud.
        Das Passwort wird nie angezeigt; ein leeres Feld lässt es unverändert.
      </p>
      ${rows}
      <form @submit=${this.saveProfile}>
        <h4>${editing ? "Profil bearbeiten" : "Profil hinzufügen"}</h4>
        <input class="inline" name="name" placeholder="Name" aria-label="Name" required .value=${editing?.name ?? ""} />
        <input class="inline" name="instance_url" type="url" placeholder="https://cloud.example.org" aria-label="Nextcloud-URL" required .value=${editing?.instance_url ?? ""} />
        <input class="inline" name="username" placeholder="Benutzername" aria-label="Benutzername" required .value=${editing?.username ?? ""} />
        <input class="inline" name="app_password" type="password" autocomplete="new-password" placeholder=${editing ? "unverändert" : "App-Passwort"} aria-label="App-Passwort" ?required=${!editing} />
        <button class="btn" ?disabled=${this.busy}>Speichern</button>
        ${
          editing
            ? html`<button
                type="button"
                class="btn"
                @click=${this.cancelProfile}
              >
                Abbrechen
              </button>`
            : nothing
        }
      </form>`;
  }

  private saveProfile = async (event: SubmitEvent) => {
    event.preventDefault();
    const form = event.target as HTMLFormElement;
    const data = new FormData(form);
    const body = {
      id: this.editingProfile?.id ?? null,
      name: text(data, "name"),
      instance_url: text(data, "instance_url"),
      username: text(data, "username"),
      app_password: text(data, "app_password") || null,
    };
    await this.run("Profil nicht gespeichert", () =>
      unwrap(client.saveNextcloudProfile({ body })),
    );
    if (!this.error) {
      this.editingProfile = null;
      form.reset();
    }
  };

  private editProfile(event: Event) {
    const id = (event.currentTarget as HTMLElement).dataset.id;
    this.editingProfile =
      this.loaded?.nextcloud_profiles.find((p) => p.id === id) ?? null;
  }

  private cancelProfile() {
    this.editingProfile = null;
  }

  private deleteProfile = (event: Event) => {
    const id = (event.currentTarget as HTMLElement).dataset.id ?? "";
    return this.run("Profil nicht gelöscht", () =>
      unwrap(client.deleteNextcloudProfile({ body: { id } })),
    );
  };

  private renderRoots(loaded: Loaded) {
    const editing = this.editingRoot;
    const profileOptions = loaded.nextcloud_profiles.map(
      (profile) =>
        html`<option
          value=${profile.id}
          ?selected=${editing?.profile_id === profile.id}
        >
          ${profile.name}
        </option>`,
    );
    const rows = loaded.share_roots.map((root) => {
      const profile = loaded.nextcloud_profiles.find(
        (p) => p.id === root.profile_id,
      );
      return html`<div class="row">
        <code>${root.instance_url}/s/${root.share_token}</code>
        ${root.has_password ? "mit Passwort" : "ohne Passwort"}
        ${profile ? html`→ ${profile.name}: ${root.folder_path}` : nothing}
        <button
          class="btn"
          data-id=${root.id}
          ?disabled=${this.busy}
          @click=${this.editRoot}
        >
          Bearbeiten
        </button>
        <button
          class="btn danger"
          data-id=${root.id}
          ?disabled=${this.busy}
          @click=${this.deleteRoot}
        >
          Löschen
        </button>
      </div>`;
    });
    return html`<h3>Freigaben (Share-Roots)</h3>
      <p class="muted">
        Öffentliche Freigaben mit ihrem Passwort. Erlaubt eine Freigabe keine
        Downloads, ordne sie einem Profil und dessen Benutzerordner zu.
      </p>
      ${rows}
      <form @submit=${this.saveRoot}>
        <h4>${editing ? "Freigabe bearbeiten" : "Freigabe hinzufügen"}</h4>
        <input class="inline" name="instance_url" type="url" placeholder="https://cloud.example.org" aria-label="Nextcloud-URL" required .value=${editing?.instance_url ?? ""} />
        <input class="inline" name="share_token" placeholder="Token der Freigabe" aria-label="Token der Freigabe" required .value=${editing?.share_token ?? ""} />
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
        ${
          editing
            ? html`<button
                type="button"
                class="btn"
                @click=${this.cancelRoot}
              >
                Abbrechen
              </button>`
            : nothing
        }
      </form>`;
  }

  private saveRoot = async (event: SubmitEvent) => {
    event.preventDefault();
    const form = event.target as HTMLFormElement;
    const data = new FormData(form);
    const body = {
      id: this.editingRoot?.id ?? null,
      instance_url: text(data, "instance_url"),
      share_token: text(data, "share_token"),
      password: text(data, "password") || null,
      clear_password: data.has("clear_password"),
      profile_id: text(data, "profile_id") || null,
      folder_path: text(data, "folder_path") || null,
    };
    await this.run("Freigabe nicht gespeichert", () =>
      unwrap(client.saveVideoShareRoot({ body })),
    );
    if (!this.error) {
      this.editingRoot = null;
      form.reset();
    }
  };

  private editRoot(event: Event) {
    const id = (event.currentTarget as HTMLElement).dataset.id;
    this.editingRoot =
      this.loaded?.share_roots.find((r) => r.id === id) ?? null;
  }

  private cancelRoot() {
    this.editingRoot = null;
  }

  private deleteRoot = (event: Event) => {
    const id = (event.currentTarget as HTMLElement).dataset.id ?? "";
    return this.run("Freigabe nicht gelöscht", () =>
      unwrap(client.deleteVideoShareRoot({ body: { id } })),
    );
  };
}
