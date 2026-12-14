import { css, html, LitElement, nothing } from "lit";
import { customElement, state } from "lit/decorators.js";
import { failureText, unwrap } from "../../api";
import { client, type schemas } from "../../apiClient";
import { toLocalInput, toOffsetTime } from "../../competition";
import { text } from "../../form-data";
import { adminStyles } from "../../styles/admin";
import { iconStyles, resetStyles } from "../../styles/base";
import { videoModeUses } from "../../video-qualification";
import "./cup-nextcloud-profiles.js";
import "./cup-video-share-roots.js";

type Loaded = schemas.VideoQualificationSettings;
type Settings = Loaded["settings"];
type Mode = Settings["mode"];
type Source = NonNullable<Settings["form_source"]>;
type ActType = Settings["eligible_act_types"][number];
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

/**
 * The event's video qualification settings (Admin, #415, ADR 0030): mode,
 * form source, instructions, contacts, eligible act types and deadline. In
 * the modes that download videos it adds the Nextcloud profiles and share
 * roots they are fetched from; their edits reload only those lists, so
 * unsaved changes in the settings form stay.
 */
@customElement("cup-video-qualification-settings")
export default class CupVideoQualificationSettings extends LitElement {
  static override styles = [
    resetStyles,
    iconStyles,
    adminStyles,
    css`
      /* Framed: its own Speichern saves only what's inside. */
      section {
        max-width: 64rem;
        margin-top: 1.5rem;
        padding: 0.75rem 1rem;
        border: 1px solid var(--color-border);
        border-radius: 6px;
      }

      h2 {
        margin-top: 0;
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
    `,
  ];

  @state() private loaded: Loaded | null = null;
  @state() private mode: Mode = "off";
  @state() private source: Source | "" = "";
  @state() private eventContacts: Contact[] = [];
  @state() private stateRepresentatives: Contact[] = [];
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

  /**
   * Loads the profiles and share roots again after one of them changed. A
   * deleted profile can change share roots too. Leaves the settings form
   * alone.
   */
  private reloadLists = async () => {
    try {
      const fresh = await unwrap(client.getVideoQualificationSettings());
      if (this.loaded) {
        this.loaded = {
          ...this.loaded,
          nextcloud_profiles: fresh.nextcloud_profiles,
          share_roots: fresh.share_roots,
        };
      }
    } catch (error) {
      this.error = failureText("Profile und Freigaben nicht geladen", error);
    }
  };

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
                ? html`<cup-nextcloud-profiles
                      .profiles=${loaded.nextcloud_profiles}
                      @changed=${this.reloadLists}
                    ></cup-nextcloud-profiles>
                    <cup-video-share-roots
                      .roots=${loaded.share_roots}
                      .profiles=${loaded.nextcloud_profiles}
                      @changed=${this.reloadLists}
                    ></cup-video-share-roots>`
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
          class="inline"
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
          class="inline"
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
        <textarea class="inline" name="instructions" .value=${s.instructions}></textarea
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
}
