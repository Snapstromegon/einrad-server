import { Task } from "@lit/task";
import { renderLoadingTask } from "../../task";
import { html, LitElement, nothing } from "lit";
import { customElement, state } from "lit/decorators.js";
import { repeat } from "lit/directives/repeat.js";
import { errorMessage, unwrap } from "../../api";
import { client, type schemas } from "../../apiClient";
import { adminStyles } from "../../styles/admin";
import { resetStyles } from "../../styles/base";
import { withRole } from "../../roles";
import { formatSize } from "../../utils";

/** "1 heruntergeladenes Video", "3 heruntergeladene Videos". */
const storedVideos = (count: number) =>
  count === 1
    ? "1 heruntergeladenes Video"
    : `${count} heruntergeladene Videos`;
const uploadedVideos = (count: number) =>
  count === 1
    ? "1 hochgeladene Videodatei"
    : `${count} hochgeladene Videodateien`;
import "../elements/cup-federation-representatives.js";
import "../elements/cup-nextcloud-profiles.js";
import "../elements/cup-video-share-roots.js";
import "../elements/cup-work-queues.js";

/** One row per setting; a new setting is one more line here. */
const rows = (
  s: schemas.SystemSettingsView,
): [label: string, value: string][] => [
  [
    "JWT-Secret",
    s.jwt_secret_set ? "gesetzt (nicht angezeigt)" : "nicht gesetzt",
  ],
];

/**
 * System settings (Systemadmin, `manage_system`): the official video form
 * URL, how many ffmpeg jobs run at once, whether the server downloads videos and the Nextcloud profiles and
 * share roots of all events, and the background work queues. Secrets never
 * leave the server; the API only says whether they are set.
 */
@customElement("cup-view-admin-system")
export default class CupViewAdminSystem extends LitElement {
  static override styles = [resetStyles, adminStyles];

  settings = new Task(this, {
    task: async () => unwrap(client.getSystemSettings()),
    args: () => [],
  });

  users = new Task(this, {
    task: async () => unwrap(client.listUsers()),
    args: () => [],
  });

  representatives = new Task(this, {
    task: async () => unwrap(client.getFederationRepresentatives()),
    args: () => [],
  });

  private reloadRepresentatives = () => this.representatives.run();
  private reloadSettings = () => this.settings.run();

  /** Users whose role update is in flight. */
  @state() updating = new Set<string>();
  @state() error: string | null = null;

  /** Saves the official video form URL; blank resets to the built-in default. */
  async onSaveFormUrl(e: SubmitEvent) {
    e.preventDefault();
    const form = e.currentTarget as HTMLFormElement;
    this.error = null;
    try {
      await unwrap(
        client.setOfficialVideoFormUrl({
          body: { url: new FormData(form).get("url") as string },
        }),
      );
    } catch (e) {
      this.error = `Formular-URL konnte nicht gespeichert werden: ${errorMessage(e)}`;
    }
    await this.settings.run();
  }

  /** Switches the server-side video downloads. */
  async onToggleDownloads(e: Event) {
    const input = e.currentTarget as HTMLInputElement;
    this.error = null;
    try {
      await unwrap(
        client.setVideoDownloads({ body: { enabled: input.checked } }),
      );
    } catch (e) {
      input.checked = !input.checked;
      this.error = `Video-Downloads konnten nicht geändert werden: ${errorMessage(e)}`;
    }
    await this.settings.run();
  }

  /** Saves the size limits of the downloads; an empty field is "no value". */
  async onSaveSizeLimits(e: SubmitEvent) {
    e.preventDefault();
    const data = new FormData(e.currentTarget as HTMLFormElement);
    const gib = (name: string) =>
      data.get(name) === "" ? null : Number(data.get(name));
    this.error = null;
    try {
      await unwrap(
        client.setVideoSizeLimits({
          body: {
            max_video_gib: gib("max_video_gib"),
            storage_cap_gib: gib("storage_cap_gib"),
          },
        }),
      );
    } catch (e) {
      this.error = `Größengrenzen konnten nicht gespeichert werden: ${errorMessage(e)}`;
    }
    await this.settings.run();
  }

  /** Saves how many ffmpeg jobs run at once; empty is the default. */
  async onSaveFfmpegMaxJobs(e: SubmitEvent) {
    e.preventDefault();
    const data = new FormData(e.currentTarget as HTMLFormElement);
    this.error = null;
    try {
      await unwrap(
        client.setFfmpegMaxJobs({
          body: { max_jobs: Number(data.get("max_jobs")) || null },
        }),
      );
    } catch (e) {
      this.error = `Anzahl konnte nicht gespeichert werden: ${errorMessage(e)}`;
    }
    await this.settings.run();
  }

  /** Deletes every downloaded video copy; links, PDFs and decisions stay. */
  async onDeleteAllVideos(e: Event) {
    const stored = Number((e.currentTarget as HTMLButtonElement).dataset.count);
    if (
      !confirm(
        `${stored === 1 ? "Das heruntergeladene Video" : `Alle ${stored} heruntergeladenen Videos`} vom Server löschen? Links, PDFs, Entscheidungen und Verlauf der Anträge bleiben erhalten.`,
      )
    ) {
      return;
    }
    this.error = null;
    try {
      await unwrap(client.deleteAllVideoDownloads());
    } catch (e) {
      this.error = `Videos konnten nicht gelöscht werden: ${errorMessage(e)}`;
    }
    await this.settings.run();
  }

  /** Sends the user's full role set, so only `system_admin` changes. */
  async onToggle(e: Event) {
    const input = e.currentTarget as HTMLInputElement;
    const user = this.users.value?.find((u) => u.id === input.dataset.userId);
    if (!user) {
      return;
    }
    this.updating = new Set(this.updating).add(user.id);
    this.error = null;
    try {
      await unwrap(
        client.setUserRoles({
          body: {
            user_id: user.id,
            roles: withRole(user.roles, "system_admin", input.checked),
          },
        }),
      );
    } catch (e) {
      input.checked = !input.checked; // lit would not reset an unchanged binding
      this.error = `Systemadmin konnte nicht geändert werden: ${errorMessage(e)}`;
    }
    this.updating.delete(user.id);
    this.updating = new Set(this.updating);
    await this.users.run();
  }

  override render() {
    return html`<div class="page-pad">
      <h1>System</h1>
      ${this.error ? html`<p class="error" role="alert">${this.error}</p>` : nothing}
      ${renderLoadingTask(this.settings, {
        pending: () => html`<p>Lädt …</p>`,
        error: (e) => html`<p class="error">${errorMessage(e)}</p>`,
        complete: (s) =>
          html`<dl>
            ${repeat(
              rows(s),
              ([label]) => label,
              ([label, value]) => html`<dt>${label}</dt>
                <dd>${value}</dd>`,
            )}
          </dl>
          <form @submit=${this.onSaveFormUrl}>
            <label
              >Offizielles Videoqualifikations-Formular (URL)
              <input
                type="url"
                name="url"
                size="70"
                .value=${s.official_video_form_url ?? ""}
                placeholder=${s.official_video_form_url_default}
              />
            </label>
            <button type="submit">Speichern</button>
            <p class="muted">Leer lassen für den eingebauten Standard.</p>
          </form>
          <form @submit=${this.onSaveFfmpegMaxJobs}>
            <label
              >Lieder gleichzeitig normalisieren (ffmpeg)
              <input
                type="number"
                name="max_jobs"
                min="1"
                step="1"
                .value=${s.ffmpeg_max_jobs?.toString() ?? ""}
                placeholder="${s.ffmpeg_max_jobs_default} (Standard)"
              />
            </label>
            <button type="submit">Speichern</button>
            <p class="muted">
              Mehr geht schneller, lastet den Server aber stärker aus.
            </p>
          </form>
          <label
            ><input
              type="checkbox"
              .checked=${s.video_downloads}
              @change=${this.onToggleDownloads}
            />
            Videos der Videoqualifikation auf dem Server herunterladen</label
          >
          <!-- The limits apply to uploaded videos too, also while downloads are off. -->
          <form @submit=${this.onSaveSizeLimits}>
              <label
                >Maximale Größe pro Video (GiB)
                <input
                  type="number"
                  name="max_video_gib"
                  min="1"
                  step="1"
                  .value=${s.video_max_size_gib?.toString() ?? ""}
                  placeholder="${s.video_max_size_gib_default} (Standard)"
                />
              </label>
              <label
                >Speicher insgesamt (GiB)
                <input
                  type="number"
                  name="storage_cap_gib"
                  min="1"
                  step="1"
                  .value=${s.video_storage_cap_gib?.toString() ?? ""}
                  placeholder="unbegrenzt"
                />
              </label>
              <button type="submit">Speichern</button>
            </form>
          ${
            s.stored_videos + s.uploaded_videos > 0
              ? html`<p>
                  Auf dem Server:
                  <b
                    >${formatSize(s.stored_video_bytes + s.uploaded_video_bytes)}</b
                  >, davon ${storedVideos(s.stored_videos)}
                  (${formatSize(s.stored_video_bytes)}) und
                  ${uploadedVideos(s.uploaded_videos)}
                  (${formatSize(s.uploaded_video_bytes)}). Beides zählt gegen
                  „Speicher insgesamt“.
                </p>`
              : nothing
          }
          ${
            !s.video_downloads && s.stored_videos > 0
              ? html`<button
                  class="btn danger"
                  type="button"
                  data-count=${s.stored_videos}
                  @click=${this.onDeleteAllVideos}
                >
                  Alle heruntergeladenen Videos löschen
                </button>`
              : nothing
          }
          <cup-nextcloud-profiles
            scope="system"
            .profiles=${s.nextcloud_profiles}
            @changed=${this.reloadSettings}
          ></cup-nextcloud-profiles>
          <cup-video-share-roots
            scope="system"
            .roots=${s.share_roots}
            .profiles=${s.nextcloud_profiles}
            @changed=${this.reloadSettings}
          ></cup-video-share-roots>`,
      })}
      <h2>Hintergrundaufgaben</h2>
      <cup-work-queues></cup-work-queues>
      <h2>Verbandsvertreter für die Videoqualifikation</h2>
      ${renderLoadingTask(this.representatives, {
        pending: () => html`<p>Lädt …</p>`,
        error: (e) => html`<p class="error">${errorMessage(e)}</p>`,
        complete: (data) =>
          html`<cup-federation-representatives
            .data=${data}
            @changed=${this.reloadRepresentatives}
          ></cup-federation-representatives>`,
      })}
      <h2>Livestream</h2>
      <p>
        <a href="/assets/livestream/cup_livestream.py" download
          >Skript für das Livestream-Overlay herunterladen</a
        >
        (Python 3, schreibt die laufende Kür in Textdateien)
      </p>
      <h2>Nutzer</h2>
      ${renderLoadingTask(this.users, {
        pending: () => html`<p>Lädt …</p>`,
        error: (e) => html`<p class="error">${errorMessage(e)}</p>`,
        complete: (users) =>
          html`<table class="dense fit">
            <thead>
              <tr>
                <th>Name</th>
                <th>E-Mail</th>
                <th class="role">Systemadmin</th>
              </tr>
            </thead>
            <tbody>
              ${repeat(
                users,
                (u) => u.id,
                (u) => html`<tr>
                  <td>${u.name}</td>
                  <td><a href="mailto:${u.email}">${u.email}</a></td>
                  <td class="role">
                    <input
                      type="checkbox"
                      aria-label="${u.name}: Systemadmin"
                      .checked=${u.roles.includes("system_admin")}
                      ?disabled=${this.updating.has(u.id)}
                      data-user-id=${u.id}
                      @change=${this.onToggle}
                    />
                  </td>
                </tr>`,
              )}
            </tbody>
          </table>`,
      })}
    </div>`;
  }
}
