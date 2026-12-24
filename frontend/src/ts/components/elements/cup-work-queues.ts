import { css, html, LitElement, nothing } from "lit";
import { customElement, state } from "lit/decorators.js";
import { repeat } from "lit/directives/repeat.js";
import { failureText, PollController, unwrap } from "../../api";
import { client, type schemas } from "../../apiClient";
import { adminStyles } from "../../styles/admin";
import { resetStyles } from "../../styles/base";
import { formatDateTime } from "../../utils";

type WorkQueue = schemas.WorkQueue;

/** What each queue is called and what a sysadmin should know about it. */
const QUEUES: Record<schemas.WorkQueueKind, { label: string; hint: string }> = {
  song_normalization: {
    label: "Musik normalisieren",
    hint: "Von oben nach unten. Wie viele gleichzeitig laufen, steht oben in den Einstellungen.",
  },
  video_downloads: {
    label: "Videos herunterladen",
    hint: "Ein Video nach dem anderen. Fehlgeschlagene stehen bei den Videoanträgen.",
  },
  club_mails: {
    label: "Rundmails versenden",
    hint: "Nach einem Neustart geht der Versand weiter, bei Rundmails der letzten 24 Stunden.",
  },
};

/**
 * The background work queues of the server with everything still waiting in
 * them (Systemadmin, `manage_system`).
 */
@customElement("cup-work-queues")
export class CupWorkQueues extends LitElement {
  static override styles = [
    resetStyles,
    adminStyles,
    css`
      p {
        padding: 0.25rem 0.5rem;
      }
    `,
  ];

  @state() private queues: WorkQueue[] | null = null;
  @state() private error = "";

  private poll = new PollController(this, 5000, (signal) => this.load(signal));

  override connectedCallback() {
    super.connectedCallback?.();
    this.poll.runNow();
  }

  private async load(signal?: AbortSignal) {
    try {
      this.queues = await unwrap(client.listWorkQueues({ signal }));
      this.error = "";
    } catch (error) {
      this.error = failureText(
        "Hintergrundaufgaben konnten nicht geladen werden",
        error,
      );
    }
  }

  private renderQueue({ kind, paused, jobs }: WorkQueue) {
    const { label, hint } = QUEUES[kind];
    const chips = html`<span class="chip ${jobs.length ? "info" : "muted"}"
        >${jobs.length || "leer"}</span
      >${paused ? html`<span class="chip warn">ausgeschaltet</span>` : nothing}`;
    if (!jobs.length) {
      return html`<p class="row"><b>${label}</b> ${chips}</p>`;
    }
    return html`<details class="block" open>
      <summary>${label} ${chips}</summary>
      <p class="muted">
        ${paused ? "Wartet, bis die Funktion wieder eingeschaltet ist." : hint}
      </p>
      <div class="scroll"><table class="dense">
        <thead>
          <tr>
            <th>Für</th>
            <th>Titel</th>
            <th>Seit</th>
          </tr>
        </thead>
        <tbody>
          ${repeat(
            jobs,
            (job) => job.id,
            (job) => html`<tr>
              <td>
                ${job.subject}
                ${job.running ? html`<span class="chip ok">läuft</span>` : nothing}
              </td>
              <td>${job.title || "–"}</td>
              <td>${formatDateTime(job.queued_at)}</td>
            </tr>`,
          )}
        </tbody>
      </table></div>
    </details>`;
  }

  override render() {
    return html`${
      this.error
        ? html`<p class="error" role="alert">${this.error}</p>`
        : nothing
    }${
      this.queues?.map((queue) => this.renderQueue(queue)) ??
      (this.error ? nothing : html`<p>Lädt …</p>`)
    }`;
  }
}
