import { css, html, LitElement, nothing } from "lit";
import { customElement, property, query, state } from "lit/decorators.js";
import { adminStyles } from "../../styles/admin";
import { iconStyles, resetStyles } from "../../styles/base";
import { videoDownloadUrl, videoMediaUrl } from "../../utils";

/**
 * Plays an act's video on the server in a dialog, and downloads it. In a new
 * tab browsers download some formats (e.g. .mov) that a player can show.
 */
@customElement("cup-video-watch")
export default class CupVideoWatch extends LitElement {
  static override styles = [
    resetStyles,
    iconStyles,
    adminStyles,
    css`
      :host {
        display: inline-flex;
        /* The dialog's text wraps, also in a table cell that doesn't. */
        white-space: normal;
        text-align: left;
        vertical-align: middle;
      }

      dialog {
        width: min(64rem, 100vw);
        max-width: 100vw;
        margin: auto;
        padding: 0.75rem;
        border: 1px solid var(--color-border);
        border-radius: 4px;
        background: var(--color-surface);
        color: var(--color-text);
      }

      video {
        display: block;
        width: 100%;
        max-height: 75vh;
        margin-top: 0.5rem;
        background: black; /* color-literal-ok: letterbox */
      }
    `,
  ];

  @property({ attribute: "act-id" }) actId = "";
  @property({ attribute: "act-name" }) actName = "";
  /** Changes with the video, so a replaced one isn't played from the cache. */
  @property() version: string | null = null;

  @state() private open = false;
  @state() private failed = false;

  @query("dialog") private dialog?: HTMLDialogElement;

  override updated() {
    if (this.dialog && !this.dialog.open) {
      this.dialog.showModal();
    }
  }

  private onOpen() {
    this.failed = false;
    this.open = true;
  }

  private close() {
    this.dialog?.close();
  }

  private onClosed() {
    this.open = false;
  }

  private onError() {
    this.failed = true;
  }

  private renderDialog() {
    const title = `Video – ${this.actName || "ohne Titel"}`;
    return html`<dialog closedby="any" aria-label=${title} @close=${this.onClosed}>
      <div class="row">
        <h2>${title}</h2>
        <span class="spacer"></span>
        <button class="btn" type="button" @click=${this.close}>Schließen</button>
      </div>
      ${
        this.failed
          ? html`<p class="error-banner" role="alert">
              Dieser Browser kann das Video nicht abspielen. Bitte herunterladen
              und in einem Videoplayer öffnen.
            </p>`
          : html`<video
              controls
              autoplay
              playsinline
              src=${videoMediaUrl(this.actId, this.version)}
              @error=${this.onError}
            ></video>`
      }
    </dialog>`;
  }

  override render() {
    return html`<button
        class="icon-btn"
        type="button"
        title="Video ansehen"
        aria-label="Video ansehen"
        @click=${this.onOpen}
      >
        play_circle</button
      ><a
        class="icon-btn"
        href=${videoDownloadUrl(this.actId, this.version)}
        download
        title="Video herunterladen"
        aria-label="Video herunterladen"
        >download</a
      >${this.open ? this.renderDialog() : nothing}`;
  }
}
