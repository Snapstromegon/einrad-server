import { css, html, LitElement, nothing } from "lit";
import { customElement, property, query, state } from "lit/decorators.js";
import { errorMessage, failureText, unwrap } from "../../api";
import { client } from "../../apiClient";
import { adminStyles } from "../../styles/admin";
import { iconStyles, resetStyles } from "../../styles/base";

/**
 * The organizer's own video file of an act: upload with progress,
 * replace and delete. Fires `changed` after either.
 */
@customElement("cup-video-upload")
export default class CupVideoUpload extends LitElement {
  static override styles = [
    resetStyles,
    iconStyles,
    adminStyles,
    css`
      :host {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 0.25rem;
        /* Its own line that wraps, also in a table cell that doesn't. */
        white-space: normal;
      }

      progress {
        width: 8em;
      }
    `,
  ];

  @property({ attribute: "act-id" }) actId = "";
  /** For the question before deleting. */
  @property({ attribute: "act-name" }) actName = "";
  @property({ type: Boolean }) uploaded = false;
  /**
   * A live act without a video application takes no new video; an old upload
   * can still be deleted.
   */
  @property({ type: Boolean, attribute: "takes-video" }) takesVideo = false;

  /** The part sent of a running upload, 0 to 1. */
  @state() private progress: number | null = null;
  @state() private error = "";

  @query("input") private input!: HTMLInputElement;

  private choose() {
    this.input.click();
  }

  private upload() {
    const file = this.input.files?.[0];
    this.input.value = "";
    if (!file) {
      return;
    }
    const data = new FormData();
    data.append("file", file);
    // One per upload, so another one's end doesn't remove it.
    const stay = (e: BeforeUnloadEvent) => e.preventDefault();
    // `fetch` reports no upload progress.
    const request = new XMLHttpRequest();
    request.open(
      "POST",
      `/api/command/upload_act_video?act_id=${encodeURIComponent(this.actId)}`,
    );
    request.responseType = "json";
    request.upload.onprogress = (e) => {
      this.progress = e.lengthComputable ? e.loaded / e.total : 0;
    };
    request.onloadend = () => {
      window.removeEventListener("beforeunload", stay);
      this.progress = null;
      if (request.status === 200) {
        this.changed();
      } else {
        this.error = request.status
          ? errorMessage(request.response, request.status)
          : // A refusal mid-upload often reaches the browser only as a reset.
            "Hochladen abgebrochen: keine Verbindung, oder der Server hat die Datei abgelehnt (zu groß oder kein Video).";
      }
    };
    this.error = "";
    this.progress = 0;
    // Until the request ends, not the element: a filtered list removes it.
    window.addEventListener("beforeunload", stay);
    request.send(data);
  }

  private async deleteUpload() {
    if (
      !confirm(
        `Die hochgeladene Videodatei von „${this.actName}“ vom Server löschen? Falls es eine heruntergeladene Kopie gibt, wird wieder diese abgespielt.`,
      )
    ) {
      return;
    }
    this.error = "";
    try {
      await unwrap(
        client.deleteActVideoUpload({ body: { act_id: this.actId } }),
      );
      this.changed();
    } catch (error) {
      this.error = failureText("Videodatei nicht gelöscht", error);
    }
  }

  private changed() {
    this.dispatchEvent(new CustomEvent("changed"));
  }

  override render() {
    if (this.progress !== null) {
      return html`<progress
          max="1"
          .value=${this.progress}
          aria-label="Video wird hochgeladen"
        ></progress>
        <span class="small muted">${Math.floor(this.progress * 100)} %</span>`;
    }
    return html`${
      this.takesVideo
        ? html`<input
              type="file"
              accept="video/*"
              hidden
              @change=${this.upload}
            />${
              this.uploaded
                ? html`<button
                    class="icon-btn"
                    type="button"
                    title="Videodatei ersetzen"
                    aria-label="Videodatei ersetzen"
                    @click=${this.choose}
                  >
                    upload
                  </button>`
                : html`<button
                    class="btn small"
                    type="button"
                    @click=${this.choose}
                  >
                    Video hochladen
                  </button>`
            }`
        : nothing
    }${
      this.uploaded
        ? html`<button
            class="icon-btn danger"
            type="button"
            title="Videodatei löschen"
            aria-label="Videodatei löschen"
            @click=${this.deleteUpload}
          >
            delete
          </button>`
        : nothing
    }${
      this.error
        ? html`<span class="small text-bad" role="alert">${this.error}</span>`
        : nothing
    }`;
  }
}
