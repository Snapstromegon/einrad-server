import { consume } from "@lit/context";
import { css, html, LitElement, nothing, type PropertyValues } from "lit";
import { customElement, property, state } from "lit/decorators.js";
import { keyed } from "lit/directives/keyed.js";
import { failureText, unwrap } from "../../api";
import { client, type schemas } from "../../apiClient";
import { keepsPhotoPassword, photoSourceKind } from "../../competition";
import { type User, userContext } from "../../contexts/user";
import { can } from "../../roles";
import { adminStyles } from "../../styles/admin";
import { iconStyles, resetStyles } from "../../styles/base";
import "./cup-folder-tree.js";
import { NEXTCLOUD_PROFILES_CHANGED } from "./cup-nextcloud-profiles.js";

type Profile = schemas.NextcloudProfile;

/**
 * The info board's photo source in the competition form (`settings`): a typed
 * address, share link or local folder, or a saved Nextcloud login with a
 * folder picked in the tree. Testable before saving. The fields of the other
 * kind keep their values; `value()` gives what to save.
 */
@customElement("cup-photo-source")
export default class CupPhotoSource extends LitElement {
  static override styles = [
    resetStyles,
    iconStyles,
    adminStyles,
    css`
      :host {
        display: block;
        margin-top: 0.5rem;
      }

      .fields {
        display: grid;
        grid-template-columns: repeat(auto-fill, minmax(15rem, 1fr));
        gap: 0.5rem 1rem;
        margin-bottom: 0.5rem;
      }

      label {
        display: flex;
        flex-direction: column;
        gap: 0.125rem;
      }

      label small {
        color: var(--color-text-muted);
      }

      .password {
        display: flex;
        gap: 0.25rem;
      }

      .password input {
        flex: 1;
        min-width: 0;
      }

      .tree {
        max-height: 20rem;
        overflow: auto;
        border: 1px solid var(--color-border);
        border-radius: 4px;
        margin-bottom: 0.5rem;
      }

      .test {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 0.5rem;
      }
    `,
  ];

  @property({ attribute: false }) settings!: schemas.CompetitionSettings;

  @consume({ context: userContext, subscribe: true })
  user: User | null = null;

  @state() private kind: "address" | "login" = "address";
  @state() private source = "";
  @state() private username = "";
  @state() private password = "";
  @state() private showPassword = false;
  @state() private profileId = "";
  @state() private folder = "";
  @state() private profiles: Profile[] = [];
  /** The loaded folders of the chosen login. */
  @state() private folders: schemas.PhotoFolder[] = [];
  @state() private loaded = new Set<string>();
  @state() private folderError = "";
  @state() private testing = false;
  @state() private result: schemas.TestPhotoSourceResponse | null = null;
  @state() private testError = "";

  /** Count up so late answers for an earlier choice are dropped. */
  private tests = 0;
  private trees = 0;

  override connectedCallback() {
    super.connectedCallback?.();
    window.addEventListener(NEXTCLOUD_PROFILES_CHANGED, this.loadProfiles);
    void this.loadProfiles();
  }

  override disconnectedCallback() {
    super.disconnectedCallback?.();
    window.removeEventListener(NEXTCLOUD_PROFILES_CHANGED, this.loadProfiles);
  }

  override willUpdate(changed: PropertyValues) {
    if (changed.has("settings")) {
      const { photos, photos_login } = this.settings;
      this.kind = photos_login ? "login" : "address";
      this.source = photos?.source ?? "";
      this.username = photos?.user ?? "";
      this.password = "";
      this.profileId = photos_login?.profile_id ?? "";
      this.folder = photos_login?.folder ?? "";
    }
  }

  /** What to save; `null` for a login that isn't chosen yet. */
  value(): {
    photos: schemas.PhotosSettings | null;
    photos_login: schemas.PhotosLogin | null;
  } | null {
    if (this.kind === "login") {
      return this.profileId
        ? {
            photos: null,
            photos_login: {
              profile_id: this.profileId,
              folder: this.folder,
            },
          }
        : null;
    }
    const kind = photoSourceKind(this.source);
    const source = this.source.trim();
    return {
      photos: source
        ? {
            source,
            user: kind === "webdav" ? this.username.trim() || null : null,
            password: kind === "local" ? null : this.password || null,
          }
        : null,
      photos_login: null,
    };
  }

  private get profile() {
    return this.profiles.find((profile) => profile.id === this.profileId);
  }

  /** The system's logins are the system admin's. */
  private usable(profile: Profile) {
    return profile.scope === "event" || can(this.user, "manage_system");
  }

  private loadProfiles = async () => {
    try {
      const { nextcloud_profiles } = await unwrap(
        client.getVideoQualificationSettings(),
      );
      this.profiles = nextcloud_profiles;
      this.folderError = "";
      void this.loadTree();
    } catch (error) {
      this.folderError = failureText("Profile nicht geladen", error);
    }
  };

  /** The root's folders and those above the chosen one. */
  private async loadTree() {
    const tree = ++this.trees;
    this.folders = [];
    this.loaded = new Set();
    const profile = this.profile;
    if (this.kind !== "login" || !profile || !this.usable(profile)) return;
    const parts = this.folder ? this.folder.split("/") : [];
    for (let depth = 0; depth < Math.max(parts.length, 1); depth++) {
      await this.loadFolder(parts.slice(0, depth).join("/"));
      if (tree !== this.trees) return;
    }
  }

  private async loadFolder(path: string) {
    const tree = this.trees;
    this.folderError = "";
    try {
      const { folders, error } = await unwrap(
        client.listNextcloudFolders({
          query: { profile_id: this.profileId, folder: path },
        }),
      );
      if (tree !== this.trees) return;
      if (error) {
        this.folderError = error;
        return;
      }
      const known = new Set(this.folders.map((folder) => folder.path));
      this.folders = [
        ...this.folders,
        ...folders
          .map((name) => ({ path: path ? `${path}/${name}` : name, photos: 0 }))
          .filter((folder) => !known.has(folder.path)),
      ];
      this.loaded = new Set([...this.loaded, path]);
    } catch (error) {
      if (tree === this.trees) {
        this.folderError = failureText("Ordner nicht geladen", error);
      }
    }
  }

  /** Any change outdates the test's result. */
  private edited() {
    this.tests++;
    this.testing = false;
    this.result = null;
    this.testError = "";
  }

  override render() {
    return html`<div class="fields">
        <label
          >Fotoquelle
          <select
            class="inline"
            .value=${this.kind}
            @change=${this.chooseKind}
          >
            <option value="address">
              Adresse, Freigabe-Link oder lokaler Ordner
            </option>
            <option value="login">Nextcloud-Profil</option>
          </select></label
        >
      </div>
      ${this.kind === "login" ? this.renderLogin() : this.renderAddress()}
      ${this.renderTest()}`;
  }

  private renderAddress() {
    const kind = photoSourceKind(this.source);
    const stored = this.settings.photos;
    const keeps =
      this.settings.photos_password_set &&
      !!stored &&
      keepsPhotoPassword(stored, this.source, this.username);
    return html`<div class="fields">
      <label
        >Adresse
        <input class="inline" .value=${this.source} @input=${this.typeSource} />
        <small>Nextcloud-Ordner (WebDAV), Freigabe-Link oder lokaler Ordner.
          Leer: keine Fotos.</small
        ></label
      >
      ${
        kind === "webdav"
          ? html`<label
              >Benutzer
              <input
                class="inline"
                autocomplete="off"
                .value=${this.username}
                @input=${this.typeUser}
            /></label>`
          : nothing
      }
      ${
        kind === "local"
          ? nothing
          : html`<label
              >Passwort
              <span class="password">
                <input
                  class="inline"
                  type=${this.showPassword ? "text" : "password"}
                  autocomplete="new-password"
                  placeholder=${keeps ? "unverändert" : ""}
                  .value=${this.password}
                  @input=${this.typePassword}
                />
                <button
                  type="button"
                  class="icon-btn"
                  title=${this.showPassword ? "Passwort verbergen" : "Passwort zeigen"}
                  aria-label=${this.showPassword ? "Passwort verbergen" : "Passwort zeigen"}
                  aria-pressed=${this.showPassword}
                  @click=${this.togglePassword}
                >
                  ${this.showPassword ? "visibility_off" : "visibility"}
                </button>
              </span>
              <small
                >${
                  kind === "share"
                    ? "Falls die Freigabe eines hat. Leer: das gespeicherte, solange der Link gleich bleibt."
                    : "App-Passwort. Leer: das gespeicherte, solange Server und Benutzer gleich bleiben."
                }</small
              ></label
            >`
      }
    </div>`;
  }

  private renderLogin() {
    const profile = this.profile;
    const locked = !!profile && !this.usable(profile);
    const offered = this.profiles.filter(
      (p) => this.usable(p) || p.id === this.profileId,
    );
    const options = offered.map(
      (p) =>
        html`<option value=${p.id} ?selected=${p.id === this.profileId}>
          ${p.name}${p.scope === "system" ? " (System)" : ""}
        </option>`,
    );
    return html`<div class="fields">
        <label
          >Profil
          <select class="inline" @change=${this.chooseProfile}>
            <option value="" ?selected=${!profile}>Bitte wählen</option>
            ${options}
          </select>
          <small>Profile werden unten bei der Videoqualifikation angelegt.</small></label
        >
      </div>
      ${
        !profile
          ? nothing
          : locked
            ? html`<p class="muted">
                Ordner: ${this.folder || "alle"}. Dieses Profil stellt der
                Systemadmin ein.
              </p>`
            : html`<p>Ordner: <b>${this.folder || "alle"}</b></p>
                <div class="tree">
                  ${keyed(
                    this.profileId,
                    html`<cup-folder-tree
                    single
                    .folders=${this.folders}
                    .loaded=${this.loaded}
                    .chosen=${[this.folder]}
                    @folders-change=${this.chooseFolder}
                    @folder-open=${this.openFolder}
                  ></cup-folder-tree>`,
                  )}
                </div>`
      }
      ${
        this.folderError
          ? html`<div class="error-banner" role="alert">
              ${this.folderError}
              <button type="button" class="btn small" @click=${this.loadProfiles}>
                Erneut versuchen
              </button>
            </div>`
          : nothing
      }`;
  }

  private renderTest() {
    const profile = this.profile;
    const testable =
      this.kind === "login"
        ? !!profile && this.usable(profile)
        : !!this.source.trim();
    if (!testable) return nothing;
    const result = this.result;
    const error = this.testError || result?.error;
    return html`<div class="test">
      <button
        type="button"
        class="btn"
        ?disabled=${this.testing}
        @click=${this.test}
      >
        Verbindung testen
      </button>
      <span role="status">
        ${
          this.testing
            ? "Wird geprüft…"
            : error
              ? html`<span class="text-bad">${error}</span>`
              : result
                ? html`<span class="text-ok"
                    >Erreichbar: ${result.partial ? "mindestens " : ""}${result.photos}
                    ${result.photos === 1 ? "Foto" : "Fotos"}</span
                  >`
                : nothing
        }
      </span>
    </div>`;
  }

  private chooseKind(event: Event) {
    this.kind = (event.target as HTMLSelectElement).value as
      | "address"
      | "login";
    this.edited();
    void this.loadTree();
  }

  private typeSource(event: Event) {
    this.source = (event.target as HTMLInputElement).value;
    this.edited();
  }

  private typeUser(event: Event) {
    this.username = (event.target as HTMLInputElement).value;
    this.edited();
  }

  private typePassword(event: Event) {
    this.password = (event.target as HTMLInputElement).value;
    this.edited();
  }

  private togglePassword() {
    this.showPassword = !this.showPassword;
  }

  private chooseProfile(event: Event) {
    this.profileId = (event.target as HTMLSelectElement).value;
    const stored = this.settings.photos_login;
    this.folder = stored?.profile_id === this.profileId ? stored.folder : "";
    this.edited();
    void this.loadTree();
  }

  private chooseFolder(event: CustomEvent<string[]>) {
    this.folder = event.detail[0];
    this.edited();
  }

  private openFolder(event: CustomEvent<string>) {
    void this.loadFolder(event.detail);
  }

  private async test() {
    const body = this.value();
    if (!body) return;
    this.edited();
    const test = this.tests;
    this.testing = true;
    try {
      const result = await unwrap(client.testPhotoSource({ body }));
      if (test === this.tests) this.result = result;
    } catch (error) {
      if (test === this.tests) {
        this.testError = failureText("Verbindung nicht getestet", error);
      }
    } finally {
      if (test === this.tests) this.testing = false;
    }
  }
}
