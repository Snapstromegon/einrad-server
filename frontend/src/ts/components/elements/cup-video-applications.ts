import { css, html, LitElement, nothing } from "lit";
import { customElement, state } from "lit/decorators.js";
import { repeat } from "lit/directives/repeat.js";
import { failureText, unwrap } from "../../api";
import { client, type schemas } from "../../apiClient";
import { adminStyles } from "../../styles/admin";
import { iconStyles, resetStyles } from "../../styles/base";
import { DOWNLOAD, STATUS } from "../../video-qualification";
import "./cup-video-upload.js";
import "./cup-video-watch.js";

type Application = schemas.VideoApplicationSummary;

type Status = Application["status"];

const size = (bytes: number) =>
  bytes >= 1 << 20
    ? `${(bytes / (1 << 20)).toFixed(1)} MB`
    : `${Math.ceil(bytes / 1024)} kB`;

const KIND: Record<string, string> = {
  submitted: "Eingereicht",
  resubmitted: "Erneut eingereicht",
  password_updated: "Passwort nachgereicht",
  url_corrected: "URL korrigiert",
  decided: "Entscheidung",
};

const time = (iso: string) =>
  new Date(iso).toLocaleString("de-DE", {
    dateStyle: "medium",
    timeStyle: "short",
  });

/**
 * The video qualification applications of the clubs (Admin, #416): the video
 * URL, the completed PDF and the history, and the federation representatives'
 * external decision with a public note. Share passwords are never shown; they
 * are in the mails to the event contacts and representatives. Available in
 * every mode and after the deadline. One collapsible row per application,
 * open while it waits for a decision; filter chips narrow the list by status.
 */
@customElement("cup-video-applications")
export default class CupVideoApplications extends LitElement {
  static override styles = [
    resetStyles,
    iconStyles,
    adminStyles,
    css`
      /* Framed like the video qualification settings above it. */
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

      .body {
        padding: 0.5rem 8px;
      }

      .body p {
        margin: 0.25rem 0;
      }

      form {
        display: flex;
        flex-wrap: wrap;
        gap: 0.5rem;
        align-items: center;
        margin: 0.5rem 0;
      }

      form input[type="text"] {
        flex: 1 1 16rem;
      }

      summary .muted {
        font-weight: 400;
      }
    `,
  ];

  @state() private applications: Application[] | null = null;
  @state() private busy = false;
  @state() private error = "";
  /** The status shown, or null for all. */
  @state() private filter: Status | null = null;

  override connectedCallback() {
    super.connectedCallback?.();
    void this.reload();
  }

  private reload = () =>
    this.run("Anträge nicht geladen", () => Promise.resolve());

  /** Runs `change`, then shows the applications it leaves. */
  private async run(context: string, change: () => Promise<unknown>) {
    this.error = "";
    this.busy = true;
    try {
      await change();
      this.applications = (
        await unwrap(client.listVideoApplications())
      ).applications;
    } catch (error) {
      this.error = failureText(context, error);
    } finally {
      this.busy = false;
    }
  }

  private retry = (event: Event) => {
    const actId = (event.currentTarget as HTMLElement).dataset.actId ?? "";
    return this.run("Download nicht neu gestartet", () =>
      unwrap(client.retryVideoDownload({ body: { act_id: actId } })),
    );
  };

  private deleteVideo = (event: Event) => {
    const button = event.currentTarget as HTMLElement;
    if (
      !confirm(
        `Die heruntergeladene Kopie des Videos von „${button.dataset.actName}“ vom Server löschen? Link, Passwort der Freigabe, PDF, Entscheidung und Verlauf bleiben erhalten. Die Kopie wird nur durch „Erneut versuchen“ wieder geladen.`,
      )
    ) {
      return Promise.resolve();
    }
    return this.run("Video nicht gelöscht", () =>
      unwrap(
        client.deleteVideoDownload({
          body: { act_id: button.dataset.actId ?? "" },
        }),
      ),
    );
  };

  private deletePdf = (event: Event) => {
    const button = event.currentTarget as HTMLElement;
    if (
      !confirm(
        `Das hochgeladene PDF von „${button.dataset.actName}“ vom Server löschen? Video-Link, heruntergeladene Kopie, Entscheidung und Verlauf bleiben erhalten. Der Verein kann ein neues PDF hochladen.`,
      )
    ) {
      return Promise.resolve();
    }
    return this.run("PDF nicht gelöscht", () =>
      unwrap(
        client.deleteVideoApplicationPdf({
          body: { act_id: button.dataset.actId ?? "" },
        }),
      ),
    );
  };

  private decide = async (event: SubmitEvent) => {
    event.preventDefault();
    const form = event.target as HTMLFormElement;
    const data = new FormData(form);
    const text = (name: string) => {
      const value = data.get(name);
      return typeof value === "string" ? value.trim() : "";
    };
    await this.run("Entscheidung nicht gespeichert", () =>
      unwrap(
        client.decideVideoApplication({
          body: {
            act_id: form.dataset.actId ?? "",
            status: text("status") as Application["status"],
            public_note: text("public_note"),
            video_url: text("video_url"),
          },
        }),
      ),
    );
  };

  override render() {
    const applications = this.applications ?? [];
    // The overview shows the panel only once there is something to check.
    if (!applications.length && !this.error) return nothing;
    const shown = applications.filter(
      (a) => !this.filter || a.status === this.filter,
    );
    return html`<section>
      <h2>Anträge auf Videoqualifikation</h2>
      ${
        this.error
          ? html`<div class="error-banner" role="alert">${this.error}</div>`
          : nothing
      }
      <div class="toolbar">${this.renderFilters(applications)}</div>
      ${
        // Keyed: a row's running upload stays with its act.
        repeat(
          shown,
          (a) => a.act_id,
          (a) => this.renderApplication(a),
        )
      }
    </section>`;
  }

  private pickFilter = (event: Event) => {
    const status = (event.currentTarget as HTMLElement).dataset.status;
    this.filter = (status || null) as Status | null;
  };

  private renderFilters(applications: Application[]) {
    const count = (status: Status | null) =>
      applications.filter((a) => !status || a.status === status).length;
    const chips: [Status | null, string][] = [
      [null, "Alle"],
      ...STATUS.map(([value, label]): [Status, string] => [value, label]),
    ];
    return chips.map(
      ([value, label]) =>
        html`<button
          class="chip"
          type="button"
          data-status=${value ?? ""}
          aria-pressed=${this.filter === value ? "true" : "false"}
          @click=${this.pickFilter}
        >
          ${label} ${count(value)}
        </button>`,
    );
  }

  private renderDownload(a: Application) {
    const download = a.download;
    const canRetry = [
      "queued",
      "failed",
      "needs_password",
      "disabled",
      "deleted",
    ].includes(download.state);
    return html`<p>
      Download: <b>${DOWNLOAD[download.state] ?? download.state}</b>
      ${download.size != null ? html`(${size(download.size)})` : nothing}
      ${download.error ? html`– ${download.error}` : nothing}
      ${
        download.video_deleted_at
          ? html`· Video gelöscht am ${time(download.video_deleted_at)}`
          : nothing
      }
      ${
        download.pdf_deleted_at
          ? html`· PDF gelöscht am ${time(download.pdf_deleted_at)}`
          : nothing
      }
      ${
        canRetry
          ? html`<button
              class="btn"
              type="button"
              ?disabled=${this.busy}
              data-act-id=${a.act_id}
              @click=${this.retry}
            >
              Erneut versuchen
            </button>`
          : nothing
      }
      ${
        download.state === "ready"
          ? html`<button
              class="btn"
              type="button"
              ?disabled=${this.busy}
              data-act-id=${a.act_id}
              data-act-name=${a.act_name}
              @click=${this.deleteVideo}
            >
              Video löschen
            </button>`
          : nothing
      }
      ${
        a.has_pdf
          ? html`<button
              class="btn"
              type="button"
              ?disabled=${this.busy}
              data-act-id=${a.act_id}
              data-act-name=${a.act_name}
              @click=${this.deletePdf}
            >
              PDF löschen
            </button>`
          : nothing
      }
    </p>`;
  }

  private renderApplication(a: Application) {
    const options = STATUS.map(
      ([value, label]) =>
        html`<option value=${value} ?selected=${a.status === value}>
          ${label}
        </option>`,
    );
    const [, label, tone] = STATUS.find(([value]) => value === a.status) ?? [
      a.status,
      a.status,
      "muted",
    ];
    // Changes with the video on the server; without one, `undefined`.
    const version =
      a.upload?.uploaded_at ??
      (a.download.state === "ready" ? a.download.downloaded_at : undefined);
    const history = a.history
      .map((entry) => `${time(entry.at)} ${KIND[entry.kind] ?? entry.kind}`)
      .join(" · ");
    return html`<details class="block" ?open=${a.status === "pending"}>
      <summary>
        ${a.act_name || html`<span class="muted">Ohne Titel</span>`}
        <span class="muted">${a.clubs}</span>
        <span class="chip ${tone}">${label}</span>
        ${
          a.status === "denied" && a.public_note
            ? html`<span class="muted">„${a.public_note}“</span>`
            : nothing
        }
        <span class="spacer"></span>
        <span class="muted">eingereicht ${time(a.submitted_at)}</span>
      </summary>
      <div class="body">
      <p>
        Video:
        <a href=${a.video_url} target="_blank" rel="noopener noreferrer"
          >${a.video_url}</a
        >
        ${a.has_password ? html`(mit Passwort der Freigabe)` : nothing}
        ${
          a.has_pdf
            ? html`·
                <a
                  href=${`/api/query/get_video_application_pdf?act_id=${a.act_id}`}
                  target="_blank"
                  >PDF ansehen</a
                >`
            : nothing
        }
      </p>
      ${this.renderDownload(a)}
      ${
        version
          ? html`<p>
              Video auf dem Server:
              <cup-video-watch
                act-id=${a.act_id}
                act-name=${a.act_name}
                .version=${version}
              ></cup-video-watch>
            </p>`
          : nothing
      }
      <p>
        ${a.upload ? "Hochgeladene Videodatei (hat Vorrang):" : nothing}
        <cup-video-upload
          act-id=${a.act_id}
          act-name=${a.act_name}
          takes-video
          ?uploaded=${!!a.upload}
          @changed=${this.reload}
        ></cup-video-upload>
      </p>
      <form data-act-id=${a.act_id} @submit=${this.decide}>
        <input
          class="inline"
          type="url"
          name="video_url"
          size="40"
          required
          aria-label="Video-URL"
          title="Korrigieren, falls der Verein sich vertippt hat; ein Passwort der alten Freigabe entfällt."
          .value=${a.video_url}
        />
        <select name="status">
          ${options}
        </select>
        <input
          class="inline"
          type="text"
          name="public_note"
          size="40"
          placeholder="Öffentliche Anmerkung (optional)"
          .value=${a.public_note}
        />
        <button class="btn primary" type="submit" ?disabled=${this.busy}>
          Speichern
        </button>
      </form>
      <p class="muted">Verlauf: ${history}</p>
      </div>
    </details>`;
  }
}
