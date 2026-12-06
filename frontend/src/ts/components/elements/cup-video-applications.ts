import { css, html, LitElement, nothing } from "lit";
import { customElement, state } from "lit/decorators.js";
import { failureText, unwrap } from "../../api";
import { client, type schemas } from "../../apiClient";
import { adminStyles } from "../../styles/admin";
import { iconStyles, resetStyles } from "../../styles/base";

type Application = schemas.VideoApplicationSummary;

const STATUS: [string, string][] = [
  ["pending", "In Prüfung"],
  ["confirmed", "Bestätigt"],
  ["denied", "Abgelehnt"],
];

const DOWNLOAD: Record<string, string> = {
  queued: "Wartet auf den Download",
  downloading: "Wird heruntergeladen",
  ready: "Heruntergeladen",
  failed: "Download fehlgeschlagen",
  needs_password: "Passwort der Freigabe fehlt",
  disabled: "Download auf diesem Server nicht aktiviert",
  deleted: "Medien gelöscht",
};

const size = (bytes: number) =>
  bytes >= 1 << 20
    ? `${(bytes / (1 << 20)).toFixed(1)} MB`
    : `${Math.ceil(bytes / 1024)} kB`;

const KIND: Record<string, string> = {
  submitted: "Eingereicht",
  resubmitted: "Erneut eingereicht",
  password_updated: "Passwort nachgereicht",
  decided: "Entscheidung",
};

const time = (iso: string) =>
  new Date(iso).toLocaleString("de-DE", {
    dateStyle: "medium",
    timeStyle: "short",
  });

/**
 * The video qualification applications of the clubs (Admin, #416): the video
 * URL, the completed PDF and the history, and the representatives' external
 * decision with a public note. Share passwords are never shown; they are in
 * the mails to the recipients. Available in every mode and after the deadline.
 */
@customElement("cup-video-applications")
export default class CupVideoApplications extends LitElement {
  static override styles = [
    resetStyles,
    iconStyles,
    adminStyles,
    css`
      section {
        max-width: 64rem;
        margin-top: 1rem;
      }

      .application {
        padding: 0.5rem 0;
        border-top: 1px solid var(--color-border);
      }

      form {
        display: flex;
        flex-wrap: wrap;
        gap: 0.5rem;
        align-items: center;
      }
    `,
  ];

  @state() private applications: Application[] | null = null;
  @state() private busy = false;
  @state() private error = "";

  override connectedCallback() {
    super.connectedCallback?.();
    void this.run("Anträge nicht geladen", () => Promise.resolve());
  }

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

  private deleteMedia = (event: Event) => {
    const button = event.currentTarget as HTMLElement;
    if (
      !confirm(
        `Video und PDF von „${button.dataset.actName}“ endgültig vom Server löschen? Entscheidung und Verlauf bleiben erhalten.`,
      )
    ) {
      return Promise.resolve();
    }
    return this.run("Medien nicht gelöscht", () =>
      unwrap(
        client.deleteVideoMedia({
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
          },
        }),
      ),
    );
  };

  override render() {
    return html`<section>
      <h2>Anträge auf Videoqualifikation</h2>
      ${
        this.error
          ? html`<div class="error-banner" role="alert">${this.error}</div>`
          : nothing
      }
      ${
        this.applications?.length === 0
          ? html`<p class="muted">Noch keine Anträge.</p>`
          : nothing
      }
      ${this.applications?.map((a) => this.renderApplication(a))}
    </section>`;
  }

  private renderDownload(a: Application) {
    const download = a.download;
    if (!download && !a.video_url && !a.has_pdf) {
      return nothing;
    }
    const canRetry =
      download &&
      ["queued", "failed", "needs_password", "disabled"].includes(
        download.state,
      );
    return html`<p>
      ${
        download
          ? html`Download: <b>${DOWNLOAD[download.state] ?? download.state}</b>
              ${download.size != null ? html`(${size(download.size)})` : nothing}
              ${download.error ? html`– ${download.error}` : nothing}`
          : nothing
      }
      ${
        canRetry && a.video_url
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
        a.video_url || a.has_pdf
          ? html`<button
              class="btn"
              type="button"
              ?disabled=${this.busy}
              data-act-id=${a.act_id}
              data-act-name=${a.act_name}
              @click=${this.deleteMedia}
            >
              Medien löschen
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
    const history = a.history.map(
      (entry) =>
        html`<li>${time(entry.at)}: ${KIND[entry.kind] ?? entry.kind}</li>`,
    );
    return html`<div class="application">
      <p>
        <b>${a.act_name}</b> (${a.clubs}) – eingereicht
        ${time(a.submitted_at)}
      </p>
      <p>
        Video:
        ${
          a.video_url
            ? html`<a href=${a.video_url} target="_blank" rel="noopener noreferrer"
                >${a.video_url}</a
              >`
            : html`<span class="muted">(gelöscht)</span>`
        }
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
      <form data-act-id=${a.act_id} @submit=${this.decide}>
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
        <button class="btn" type="submit" ?disabled=${this.busy}>
          Speichern
        </button>
      </form>
      <ul class="muted">
        ${history}
      </ul>
    </div>`;
  }
}
