import { css, html, LitElement, nothing } from "lit";
import { customElement, state } from "lit/decorators.js";
import { failureText, unwrap } from "../../api";
import { client, type schemas } from "../../apiClient";
import { toLocalInput, toOffsetTime } from "../../competition";
import { text } from "../../form-data";
import { formatDateTime } from "../../utils";
import { adminStyles } from "../../styles/admin";
import { iconStyles, resetStyles } from "../../styles/base";
import "./cup-nextcloud-profiles.js";
import "./cup-video-share-roots.js";

type Loaded = schemas.VideoQualificationSettings;
type Settings = Loaded["settings"];
type Submission = Settings["submission"];
type Source = NonNullable<Settings["form_source"]>;
type ActType = Settings["eligible_act_types"][number];
type Representative = Settings["federation_representatives"][number];
type ContactList = "eventContacts" | "federationRepresentatives";
type Kept = schemas.FederationRepresentatives;

/** Each way clubs submit, with its label and what it does (#416). */
const SUBMISSIONS: [Submission, string, string][] = [
  [
    "club_mail",
    "Manuell per Mail durch den Verein",
    "Der Verein trägt die Video-URL ein und schickt den Antrag selbst per Mail an die Verbandsvertreter; die App bereitet die Mail vor. Kein PDF-Upload.",
  ],
  [
    "upload_club_mail",
    "Formular-Upload, Mail durch den Verein",
    "Der Verein trägt die Video-URL ein und lädt das ausgefüllte Formular hoch, schickt die Mail aber selbst; die App bereitet sie vor.",
  ],
  [
    "upload_auto_mail",
    "Formular-Upload mit automatischer Mail",
    "Der Verein trägt die Video-URL ein und lädt das ausgefüllte Formular hoch; die App schickt den Antrag an die Verbandsvertreter und die Kontakte der Veranstaltung.",
  ],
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

/** A link that opens a form in a new tab, showing the full address it leads to. */
function formLink(url: string) {
  const full = new URL(url, location.href).href;
  return html`<a class="form-link" href=${full} target="_blank" rel="noopener"
    >${full} <span class="material-icon">open_in_new</span></a
  >`;
}

/**
 * The event's video qualification settings (Admin, #415, ADR 0030): whether
 * it is active, how clubs submit, whether clubs track their application, form
 * source, instructions, contacts, federation representatives (own ones and
 * groups the system admins keep), eligible act types and deadline. While
 * active it adds the event's Nextcloud profiles and share roots, and the
 * system's read-only; their edits reload only those lists, so unsaved changes
 * in the settings form stay.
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
        flex-wrap: wrap;
        gap: 0.5rem;
        margin-bottom: 0.5rem;
      }

      .hint {
        display: block;
        margin-top: 0.25rem;
      }

      .form-link .material-icon {
        font-size: 1em;
        vertical-align: -0.125em;
      }

      .group {
        margin-bottom: 0.5rem;
      }

      .group ul {
        margin: 0.25rem 0 0;
        padding-left: 1.25rem;
      }

      .toolbar.left {
        justify-content: flex-start;
        flex-wrap: wrap;
      }

      textarea {
        width: 100%;
        min-height: 4rem;
      }
    `,
  ];

  @state() private loaded: Loaded | null = null;
  @state() private enabled = false;
  @state() private submission: Submission = "upload_auto_mail";
  @state() private tracking = false;
  @state() private source: Source | "" = "";
  @state() private kept: Kept | null = null;
  @state() private formUrl = "";
  @state() private eventContacts: Representative[] = [];
  @state() private federationRepresentatives: Representative[] = [];
  @state() private groupIds: string[] = [];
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
      const [loaded, kept] = await Promise.all([
        unwrap(client.getVideoQualificationSettings()),
        unwrap(client.getFederationRepresentatives()),
      ]);
      this.enabled = loaded.settings.enabled;
      this.submission = loaded.settings.submission;
      this.tracking = loaded.settings.club_tracking;
      this.source = loaded.settings.form_source ?? "";
      this.formUrl = loaded.settings.form_url ?? "";
      this.eventContacts = loaded.settings.event_contacts;
      this.federationRepresentatives =
        loaded.settings.federation_representatives;
      this.groupIds = loaded.settings.federation_representative_groups;
      this.kept = kept;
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
        this.error && !loaded
          ? html`<div class="error-banner" role="alert">${this.error}</div>`
          : nothing
      }
      ${
        loaded
          ? html`${this.renderSettings(loaded)}
            ${this.renderNextcloud(loaded)}`
          : nothing
      }
    </section>`;
  }

  /**
   * The event's own profiles and share roots, then the system's read-only. The
   * profiles also serve as photo source, so they show without the videos.
   */
  private renderNextcloud(loaded: Loaded) {
    const own = <T extends { scope: string }>(list: T[]) =>
      list.filter((item) => item.scope === "event");
    const system = <T extends { scope: string }>(list: T[]) =>
      list.filter((item) => item.scope === "system");
    return html`<cup-nextcloud-profiles
        .profiles=${own(loaded.nextcloud_profiles)}
        @changed=${this.reloadLists}
      ></cup-nextcloud-profiles>
      ${
        this.enabled
          ? html`<cup-video-share-roots
              .roots=${own(loaded.share_roots)}
              .profiles=${loaded.nextcloud_profiles}
              @changed=${this.reloadLists}
            ></cup-video-share-roots>`
          : nothing
      }
      <cup-nextcloud-profiles
        readonly
        scope="system"
        .profiles=${system(loaded.nextcloud_profiles)}
      ></cup-nextcloud-profiles>
      ${
        this.enabled
          ? html`<cup-video-share-roots
              readonly
              scope="system"
              .roots=${system(loaded.share_roots)}
              .profiles=${system(loaded.nextcloud_profiles)}
            ></cup-video-share-roots>`
          : nothing
      }`;
  }

  private renderSettings(loaded: Loaded) {
    const s = loaded.settings;
    const needsSource = this.enabled && !this.source;
    const submissionOptions = SUBMISSIONS.map(
      ([value, label]) =>
        html`<option value=${value} ?selected=${this.submission === value}>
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
        Ausschalten löscht nichts: Anträge und Videos bleiben erhalten, es
        verhindert nur neue Anträge der Vereine.
      </p>
      <label
        ><input
          type="checkbox"
          name="enabled"
          .checked=${this.enabled}
          @change=${this.chooseEnabled}
        />
        Videoqualifikation aktiv</label
      >
      <!-- Hidden, not left out: the save reads every value from the form. -->
      <div ?hidden=${!this.enabled}>
      <label
        >Einreichung
        <select
          class="inline"
          name="submission"
          .value=${this.submission}
          @change=${this.chooseSubmission}
        >
          ${submissionOptions}
        </select></label
      >
      <p class="muted">${SUBMISSIONS.find(([value]) => value === this.submission)?.[2]}</p>
      <label
        ><input
          type="checkbox"
          name="club_tracking"
          .checked=${this.tracking}
          @change=${this.chooseTracking}
        />
        Verfolgung für Vereine (Status sichtbar, Mails bei Entscheidung)</label
      >
      <p class="muted">
        Ohne Verfolgung tragen Admins Entscheidungen trotzdem ein, die Vereine
        sehen aber keinen Status und bekommen keine Mails dazu.
      </p>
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
        this.source === "bundled"
          ? html`<p>${formLink("/api/video-form/bundled")}</p>`
          : nothing
      }
      ${
        this.source === "official"
          ? html`<p>${formLink(loaded.official_form_url)}</p>`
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
                  ?required=${this.enabled}
                  .value=${this.formUrl}
                  @input=${this.editFormUrl}
              /></label>
              ${this.formUrl ? html`<p>${formLink(this.formUrl)}</p>` : nothing}`
          : nothing
      }
      ${
        this.source === "uploaded"
          ? html`<p>
                ${
                  loaded.uploaded_form_present
                    ? html`Ein PDF ist hochgeladen:
                      ${formLink("/api/video-form/uploaded")}`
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
      ${this.renderContacts("Kontakte der Veranstaltung", "eventContacts", this.renderDefaultContact(loaded))}
      ${this.renderContacts("Verbandsvertreter", "federationRepresentatives", this.renderGroups())}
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
        />
        ${
          loaded.default_deadline
            ? html`<small class="hint"
                >Leer: <b>${formatDateTime(loaded.default_deadline)}</b><br />12
                Stunden vor Beginn (erster Eintrag im Zeitplan, sonst Mitternacht
                des ersten Tages)</small
              >`
            : nothing
        }</label
      >
      </div>
      <!-- Next to its button: the top of the form may be scrolled away. -->
      ${
        this.error
          ? html`<div class="error-banner" role="alert">${this.error}</div>`
          : nothing
      }
      <div class="toolbar">
        <button class="btn primary" ?disabled=${this.busy}>Speichern</button>
        ${
          this.saved
            ? html`<span class="ok-banner" role="status">Gespeichert.</span>`
            : nothing
        }
      </div>
    </form>`;
  }

  /** While the event has no contact of its own, its contact address stands in. */
  private renderDefaultContact(loaded: Loaded) {
    const fallback = loaded.default_event_contact;
    if (this.eventContacts.length > 0) {
      return nothing;
    }
    return html`<p class="muted">
      ${
        fallback
          ? html`Standard: ${fallback.name} &lt;${fallback.email}&gt;`
          : "Ohne Kontakt: Die Veranstaltung hat keine Kontaktadresse."
      }
    </p>`;
  }

  /**
   * The groups the system admins keep: the event uses them as they stand,
   * so their members show read-only; one button adds each unused group.
   */
  private renderGroups() {
    const kept = this.kept;
    if (!kept) {
      return nothing;
    }
    const people = new Map(kept.representatives.map((r) => [r.id, r]));
    const used = kept.groups
      .filter((g) => this.groupIds.includes(g.id))
      .map((g) => this.renderUsedGroup(g, people));
    const addButtons = kept.groups
      .filter((g) => !this.groupIds.includes(g.id))
      .map(
        (group) =>
          html`<button
            type="button"
            class="btn"
            data-id=${group.id}
            @click=${this.addGroup}
          >
            <span class="material-icon">group_add</span> ${group.name}
          </button>`,
      );
    return html`${used}
      ${
        addButtons.length
          ? html`<div class="toolbar left">${addButtons}</div>`
          : nothing
      }`;
  }

  private renderUsedGroup(
    group: Kept["groups"][number],
    people: Map<string, Kept["representatives"][number]>,
  ) {
    const members = group.members.flatMap((id) => {
      const person = people.get(id);
      return person
        ? [
            html`<li>
              ${person.name} &lt;${person.email}&gt;${
                person.label ? html` · ${person.label}` : nothing
              }
            </li>`,
          ]
        : [];
    });
    return html`<div class="group">
      <strong>Gruppe ${group.name}</strong>
      <button
        type="button"
        class="btn"
        title="Gruppe entfernen"
        aria-label="Gruppe ${group.name} entfernen"
        data-id=${group.id}
        @click=${this.removeGroup}
      >
        <span class="material-icon">delete</span>
      </button>
      <ul>
        ${members}
      </ul>
    </div>`;
  }

  private addGroup(event: Event) {
    const id = (event.currentTarget as HTMLElement).dataset.id ?? "";
    this.groupIds = [...this.groupIds, id];
  }

  private removeGroup(event: Event) {
    const id = (event.currentTarget as HTMLElement).dataset.id;
    this.groupIds = this.groupIds.filter((g) => g !== id);
  }

  private editFormUrl(event: Event) {
    this.formUrl = (event.target as HTMLInputElement).value;
  }

  /**
   * A list of contacts with name and address; clubs see them all.
   * Representatives also get a label, e.g. their federation.
   */
  private renderContacts(legend: string, list: ContactList, extra: unknown) {
    const withLabel = list === "federationRepresentatives";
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
          ${
            withLabel
              ? html`<input
                  class="inline"
                  size="28"
                  placeholder="Bezeichnung, z. B. Verband"
                  aria-label="Bezeichnung"
                  data-list=${list}
                  data-index=${i}
                  data-field="label"
                  .value=${contact.label ?? ""}
                  @input=${this.editContact}
                />`
              : nothing
          }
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
      ${extra}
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
      field: keyof Representative;
    };
    this[list] = this[list].map((c, i) =>
      i === Number(index) ? { ...c, [field]: input.value } : c,
    );
  }

  private addContact(event: Event) {
    const list = (event.currentTarget as HTMLElement).dataset
      .list as ContactList;
    this[list] = [...this[list], { name: "", email: "", label: "" }];
  }

  private removeContact(event: Event) {
    const { list, index } = (event.currentTarget as HTMLElement).dataset;
    this[list as ContactList] = this[list as ContactList].filter(
      (_, i) => i !== Number(index),
    );
  }

  private chooseEnabled(event: Event) {
    this.enabled = (event.target as HTMLInputElement).checked;
  }

  private chooseSubmission(event: Event) {
    this.submission = (event.target as HTMLSelectElement).value as Submission;
  }

  private chooseTracking(event: Event) {
    this.tracking = (event.target as HTMLInputElement).checked;
  }

  private chooseSource(event: Event) {
    this.source = (event.target as HTMLSelectElement).value as Source | "";
  }

  private save = async (event: SubmitEvent) => {
    event.preventDefault();
    const data = new FormData(event.target as HTMLFormElement);
    const deadline = text(data, "deadline");
    const settings: Settings = {
      enabled: this.enabled,
      submission: this.submission,
      club_tracking: this.tracking,
      form_source: this.source || null,
      form_url: text(data, "form_url") || null,
      instructions: text(data, "instructions"),
      event_contacts: this.eventContacts.map(({ name, email }) => ({
        name,
        email,
      })),
      federation_representatives: this.federationRepresentatives,
      federation_representative_groups: this.groupIds,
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
