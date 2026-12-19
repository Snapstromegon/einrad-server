import { css, html, LitElement, nothing } from "lit";
import { customElement, property } from "lit/decorators.js";
import { directVideoType, videoMediaUrl } from "../../utils";

/**
 * Plays an act's video application with sound and normal controls: the
 * downloaded copy of the server when there is one, otherwise the submitted
 * URL, inline if the browser can play it directly and as an "open link"
 * button if not (a YouTube or Nextcloud page). The caller decides when to
 * render it: a video element starts loading at once.
 */
@customElement("cup-video-player")
export class CupVideoPlayer extends LitElement {
  static override styles = css`
    :host {
      display: block;
    }

    video {
      display: block;
      width: 100%;
      max-height: 70vh;
      background: var(--color-text);
    }
  `;

  @property({ attribute: "act-id" }) actId = "";
  /** The server has a downloaded copy. */
  @property({ type: Boolean, attribute: "has-copy" }) hasCopy = false;
  /** The submitted URL, the fallback without a copy. */
  @property() url: string | null = null;

  override render() {
    if (this.hasCopy) {
      return this.renderVideo(videoMediaUrl(this.actId));
    }
    if (!this.url) {
      return nothing;
    }
    const type = directVideoType(this.url);
    return type && document.createElement("video").canPlayType(type)
      ? this.renderVideo(this.url)
      : html`<a href=${this.url} target="_blank" rel="noopener noreferrer"
          >Video-Link öffnen</a
        >`;
  }

  private renderVideo(src: string) {
    return html`<video controls preload="metadata" src=${src}></video>`;
  }
}

declare global {
  interface HTMLElementTagNameMap {
    "cup-video-player": CupVideoPlayer;
  }
}
