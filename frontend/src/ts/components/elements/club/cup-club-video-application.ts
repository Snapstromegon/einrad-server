import { css, html, LitElement, nothing } from "lit";
import { customElement, property, state } from "lit/decorators.js";
import { failureText, unwrap } from "../../../api";
import { client, type schemas } from "../../../apiClient";
import { iconStyles, resetStyles } from "../../../styles/base";
import { clubPortalStyles } from "../../../styles/club-portal";
import { videoViewUrl } from "../../../utils";
import { clubMailto } from "../../../video-qualification";

type View = schemas.VideoApplicationView;

const STATUS: Record<string, string> = {
  pending: "In Prüfung",
  confirmed: "Bestätigt",
  denied: "Abgelehnt",
};

const STATUS_CHIP: Record<string, string> = {
  pending: "warn",
  confirmed: "ok",
  denied: "error",
};

const DOWNLOAD: Record<string, string> = {
  queued: "Wartet auf den Download",
  downloading: "Wird heruntergeladen",
  ready: "Auf dem Server gespeichert",
  failed: "Download fehlgeschlagen",
  needs_password: "Für den Download wird das Passwort der Freigabe benötigt",
  disabled:
    "Der Download ist auf diesem Server nicht aktiviert; der Link bleibt gespeichert",
  deleted:
    "Die Kopie auf dem Server wurde gelöscht; der Link bleibt gespeichert",
};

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
 * The video qualification application of one act (#416): the form and
 * instructions, the video URL with an optional share password (asked only for
 * a Nextcloud share the event doesn't know), an optional completed PDF (only
 * for the upload submissions) and, with club tracking, the status with the
 * club's history. When the club sends the application mail itself it gets a
 * notice and a prepared mail link. Collapsed to one line until opened. Shows nothing for an act that can't apply and has no
 * application.
 */
@customElement("cup-club-video-application")
export default class CupClubVideoApplication extends LitElement {
  static override styles = [
    resetStyles,
    iconStyles,
    clubPortalStyles,
    css`
      :host {
        display: block;
      }

      h4 {
        font-size: 0.875rem;
        color: var(--color-text-muted);
      }

      .summary {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 0.5rem;
        margin-bottom: 0.375rem;
      }

      /* The banner keeps line breaks for messages; this text is markup. */
      .mail-notice {
        white-space: normal;
      }

      .mail-notice > .grow {
        display: flex;
        flex-direction: column;
        align-items: flex-start;
        gap: 0.5rem;
      }

      form {
        display: flex;
        flex-direction: column;
        gap: 0.75rem;
        margin-top: 0.75rem;
      }

      input[type="file"] {
        font: inherit;
        font-size: 0.875rem;
      }

      ul {
        margin: 0.25rem 0;
        padding-left: 1.25rem;
      }
    `,
  ];

  @property({ attribute: "act-id" }) actId = "";

  @state() private view: View | null = null;
  @state() private asksForPassword = false;
  /** The URL as typed, for the prepared mail. */
  @state() private videoUrl = "";
  @state() private busy = false;
  @state() private error = "";
  @state() private saved = false;
  @state() private open = false;
  private hintTimer: number | undefined;

  override connectedCallback() {
    super.connectedCallback?.();
    void this.load();
  }

  private async load() {
    try {
      this.view = await unwrap(
        client.getVideoApplication({ query: { act_id: this.actId } }),
      );
      this.asksForPassword = this.view.application?.asks_for_password ?? false;
      this.videoUrl = this.view.application?.video_url ?? "";
    } catch (error) {
      this.error = failureText("Videoqualifikation nicht geladen", error);
    }
  }

  /** Asks the server whether the typed URL needs a password field. */
  private urlInput = (event: Event) => {
    const url = (event.target as HTMLInputElement).value.trim();
    this.videoUrl = url;
    clearTimeout(this.hintTimer);
    this.hintTimer = window.setTimeout(async () => {
      try {
        const hint = await unwrap(client.getVideoUrlHint({ query: { url } }));
        this.asksForPassword = hint.asks_for_password;
      } catch {
        this.asksForPassword = false;
      }
    }, 300);
  };

  private save = async (event: SubmitEvent) => {
    event.preventDefault();
    const form = event.target as HTMLFormElement;
    const data = new FormData();
    data.append("act_id", this.actId);
    const field = (name: string) =>
      (form.elements.namedItem(name) as HTMLInputElement | null) ?? null;
    data.append("video_url", field("video_url")?.value.trim() ?? "");
    const password = field("share_password")?.value ?? "";
    if (password) {
      data.append("share_password", password);
    }
    const pdf = field("file")?.files?.[0];
    if (pdf) {
      data.append("file", pdf);
    }
    this.busy = true;
    this.error = "";
    this.saved = false;
    try {
      // The generated types don't describe the multipart body.
      this.view = await unwrap(
        client.saveVideoApplication({ body: data as never }),
      );
      this.asksForPassword = this.view.application?.asks_for_password ?? false;
      this.saved = true;
      // Write-only: what is stored shows as the placeholder and the PDF link.
      for (const name of ["share_password", "file"]) {
        const input = field(name);
        if (input) {
          input.value = "";
        }
      }
    } catch (error) {
      this.error = failureText("Antrag nicht gespeichert", error);
    } finally {
      this.busy = false;
    }
  };

  override render() {
    const view = this.view;
    if (!view) {
      return this.error
        ? html`<p class="banner error" role="alert">${this.error}</p>`
        : nothing;
    }
    const application = view.application;
    if (!view.enabled && !application) {
      return nothing;
    }
    if (!view.eligible && !application) {
      return nothing;
    }
    if (!this.open) {
      return this.renderSummary(view);
    }
    return html`<div>
      <div class="summary">
        <h4>Videoqualifikation</h4>
        <button class="btn small" type="button" @click=${this.toggle}>
          <i class="material-icon">expand_less</i> Schließen
        </button>
      </div>
      ${
        this.error
          ? html`<p class="banner error" role="alert">${this.error}</p>`
          : nothing
      }
      ${this.renderInfo(view)} ${this.renderStatus(view)}
      ${this.renderDownload(view)}
      ${view.can_edit ? this.renderForm(view) : this.renderClosed(view)}
    </div>`;
  }

  private toggle = () => {
    this.open = !this.open;
  };

  /** One line: a button to apply, or the application's state with a way in. */
  private renderSummary(view: View) {
    const application = view.application;
    if (!application) {
      return view.can_edit
        ? html`<div class="summary">
            <button class="btn small" type="button" @click=${this.toggle}>
              <i class="material-icon">videocam</i> Videoqualifikation
              beantragen
            </button>
            ${
              view.deadline
                ? html`<span class="hint">bis ${time(view.deadline)}</span>`
                : nothing
            }
          </div>`
        : nothing;
    }
    const status = application.status;
    return html`<div class="summary">
      <h4>Videoqualifikation</h4>
      ${
        status
          ? html`<span class="chip ${STATUS_CHIP[status] ?? "muted"}"
              >${STATUS[status] ?? status}</span
            >`
          : html`<span class="chip muted">Video eingetragen</span>`
      }
      <button class="btn small" type="button" @click=${this.toggle}>
        <i class="material-icon">expand_more</i>
        ${view.can_edit ? "Ansehen und ändern" : "Ansehen"}
      </button>
    </div>`;
  }

  private renderInfo(view: View) {
    return html`${
      view.instructions
        ? html`<p style="white-space: pre-line">${view.instructions}</p>`
        : nothing
    }
    ${
      view.form
        ? html`<p>
            <a
              href=${view.form.url}
              target="_blank"
              rel="noopener noreferrer"
              >Antragsformular öffnen</a
            >
          </p>`
        : nothing
    }
    ${
      view.deadline
        ? html`<p class="hint">Frist: ${time(view.deadline)}</p>`
        : nothing
    }
    ${this.renderPeople("Ansprechpersonen", view.event_contacts)}
    ${this.renderPeople("Verbandsvertreter/innen", view.federation_representatives)}`;
  }

  private renderPeople(
    title: string,
    people: { name: string; email: string; label?: string }[],
  ) {
    if (!people.length) {
      return nothing;
    }
    const items = people.map(
      (p) =>
        html`<li>
          ${p.name}${p.label ? html` (${p.label})` : nothing},
          <a href=${`mailto:${p.email}`}>${p.email}</a>
        </li>`,
    );
    return html`<p class="hint">${title}:</p>
      <ul class="hint">
        ${items}
      </ul>`;
  }

  private renderStatus(view: View) {
    const application = view.application;
    if (!application?.status) {
      return nothing;
    }
    const history = application.history.map(
      (entry) =>
        html`<li>${time(entry.at)}: ${KIND[entry.kind] ?? entry.kind}</li>`,
    );
    return html`<p>
        Status: <b>${STATUS[application.status] ?? application.status}</b>
        ${application.public_note ? html`– ${application.public_note}` : nothing}
      </p>
      ${history.length ? html`<ul class="hint">${history}</ul>` : nothing}`;
  }

  private renderDownload(view: View) {
    const application = view.application;
    const download = application?.download;
    if (!application || !download) {
      return nothing;
    }
    const href = videoViewUrl(
      this.actId,
      download.state === "ready",
      application.video_url,
    );
    return html`${
      href
        ? html`<p>
            <a
              class="btn small"
              href=${href}
              target="_blank"
              rel="noopener noreferrer"
              >Video ansehen ↗</a
            >
          </p>`
        : nothing
    }
      <p class="hint">
      Video: ${DOWNLOAD[download.state] ?? download.state}
      ${download.error ? html`– ${download.error}` : nothing}
      ${
        download.pdf_deleted_at
          ? html`<br />PDF: Wurde gelöscht (${time(download.pdf_deleted_at)})`
          : nothing
      }
    </p>`;
  }

  private renderClosed(view: View) {
    return view.application
      ? html`<p class="hint">
          Video: ${view.application.video_url}. Änderungen sind nicht mehr
          möglich.
        </p>`
      : nothing;
  }

  /** The club sends the mail itself: say so and prepare it. */
  private renderMailNotice(view: View, uploads: boolean) {
    if (view.submission === "upload_auto_mail") {
      return nothing;
    }
    return html`<div class="banner warn mail-notice" role="status">
      <i class="material-icon">mail</i>
      <div class="grow">
        <p>
          Die Mail mit dem Antrag schickst du selbst an die Verbandsvertreter.
          Die App sendet sie nicht${
            uploads ? ", auch wenn du das Formular hier hochlädst" : ""
          }.
        </p>
        <a class="btn small" href=${clubMailto(view, this.videoUrl)}
          ><i class="material-icon">mail</i> Mail vorbereiten</a
        >
      </div>
    </div>`;
  }

  private renderForm(view: View) {
    const application = view.application;
    const uploads = view.submission !== "club_mail";
    return html`<form @submit=${this.save}>
      <label class="field"
        ><span>Video-URL für den Veranstalter</span>
        <input
          type="url"
          name="video_url"
          required
          aria-describedby="video-url-hint"
          .value=${application?.video_url ?? ""}
          @input=${this.urlInput}
      /></label>
      <p class="hint" id="video-url-hint">
        Ersetzt nicht den Eintrag im Antragsformular: Die URL dort auch angeben.
      </p>
      ${
        this.asksForPassword
          ? html`<label class="field"
              ><span>Passwort der Freigabe (optional)</span>
              <input
                type="password"
                name="share_password"
                autocomplete="off"
                placeholder=${
                  application?.has_password
                    ? "Gespeichert – leer lassen zum Behalten"
                    : ""
                }
            /></label>`
          : nothing
      }
      ${
        uploads
          ? html`<label class="field"
              ><span>Ausgefüllter Antrag als PDF (optional)</span>
              <input type="file" name="file" accept="application/pdf" />
              ${
                application?.has_pdf
                  ? html`<a
                      href=${`/api/query/get_video_application_pdf?act_id=${this.actId}`}
                      target="_blank"
                      >Hochgeladenes PDF ansehen</a
                    >`
                  : nothing
              }</label
            >`
          : nothing
      }
      ${
        view.club_tracking && application
          ? html`<p class="hint">
              Eine geänderte URL oder ein neues PDF setzt die Entscheidung
              zurück auf „In Prüfung“.
            </p>`
          : nothing
      }
      ${this.renderMailNotice(view, uploads)}
      <div class="toolbar">
        <button class="btn primary" type="submit" ?disabled=${this.busy}>
          ${application ? "Speichern" : "Einreichen"}
        </button>
        ${
          this.saved
            ? html`<span class="hint" role="status">Gespeichert.</span>`
            : nothing
        }
      </div>
    </form>`;
  }
}
