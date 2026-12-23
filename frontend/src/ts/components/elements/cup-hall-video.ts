import { css, html, LitElement, type PropertyValues } from "lit";
import {
  customElement,
  property,
  query,
  queryAll,
  state,
} from "lit/decorators.js";
import { repeat } from "lit/directives/repeat.js";
import { videoMediaUrl } from "../../utils";
import { type HallPlayback, needsSeek, videoTarget } from "../../video-sync";

/**
 * The hall's video over the whole info board, muted and in step with the
 * music control; the heading goes in the default slot. It shows nothing while
 * no video plays, past its end or if it can't be played, so the board's usual
 * view shows. The `preload` video loads hidden and is kept when it plays.
 */
@customElement("cup-hall-video")
export default class CupHallVideo extends LitElement {
  static override styles = css`
    :host {
      display: none;
      position: fixed;
      inset: 0;
      z-index: 10;
      grid-template-rows: auto minmax(0, 1fr);
      background: black; /* color-literal-ok: letterbox */
    }

    :host([shown]) {
      display: grid;
    }

    video {
      grid-row: 2;
      grid-column: 1;
      width: 100%;
      height: 100%;
      object-fit: contain;
    }

    video:not(.active) {
      display: none;
    }
  `;

  @property({ attribute: false }) playback: HallPlayback | null = null;
  /** The act whose video plays next. */
  @property({ attribute: false }) preload?: string;
  /** The act whose video could not be played. */
  @state() private failed?: string;

  @query("video.active") private active?: HTMLVideoElement | null;
  @queryAll("video:not(.active)") private idle!: NodeListOf<HTMLVideoElement>;

  override updated(changed: PropertyValues<this>) {
    if (!changed.has("playback")) {
      return;
    }
    // A new start gets another try, e.g. after a network glitch.
    if (changed.get("playback")?.act_id !== this.playback?.act_id) {
      this.failed = undefined;
      if (this.active?.error) {
        this.active.load();
      }
    }
    this.sync();
  }

  /** Follows the music control: position, play and pause. */
  private sync() {
    const playback = this.playback;
    const video = this.active;
    // A stopped video stays loaded for the next start, but doesn't go on.
    for (const other of this.idle) {
      other.pause();
    }
    if (!playback || !video || this.failed === playback.act_id) {
      this.removeAttribute("shown");
      return;
    }
    if (video.readyState === HTMLMediaElement.HAVE_NOTHING) {
      // `loadedmetadata` comes back here.
      return;
    }
    const target = videoTarget(playback, performance.now());
    if (target >= video.duration) {
      // E.g. the music control was closed mid-video.
      this.removeAttribute("shown");
      return;
    }
    this.toggleAttribute("shown", true);
    if (!video.seeking && needsSeek(video.currentTime, target)) {
      video.currentTime = target;
    }
    if (playback.playing && video.paused) {
      video.play().catch((error) => console.error(error));
    } else if (!playback.playing && !video.paused) {
      video.pause();
    }
  }

  private onError(e: Event) {
    this.failed = (e.currentTarget as HTMLElement).dataset.act;
    this.sync();
  }

  override render() {
    const active = this.playback?.act_id;
    const acts = [...new Set([active, this.preload])].filter((id) => id);
    return html`<slot></slot>
      ${repeat(
        acts,
        (id) => id,
        (id) =>
          html`<video
            class=${id === active ? "active" : ""}
            data-act=${id}
            playsinline
            preload="auto"
            aria-label="Video der Kür"
            .muted=${true}
            src=${videoMediaUrl(id as string)}
            @loadedmetadata=${this.sync}
            @error=${this.onError}
          ></video>`,
      )}`;
  }
}
