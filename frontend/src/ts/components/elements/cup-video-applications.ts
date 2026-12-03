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
 * URL, the completed PDF and the history, and the federation representatives'
 * external decision with a public note. Share passwords are never shown; they
 * are in the mails to the event contacts and representatives. Available in every mode and after the deadline.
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
