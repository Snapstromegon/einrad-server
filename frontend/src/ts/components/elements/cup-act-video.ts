import { css, html, LitElement, type PropertyValues } from "lit";
import { customElement, property, query } from "lit/decorators.js";
import { keyed } from "lit/directives/keyed.js";
import { errorMessage, unwrap } from "../../api";
import { client, type schemas } from "../../apiClient";
import { iconStyles, resetStyles } from "../../styles/base";
import { adminStyles } from "../../styles/admin";
import { videoMediaUrl } from "../../utils";

/**
 * A video act's video in the music control, always muted. While the act runs,
 * what it does is stored for the info boards (`set_video_playback`), and a
 * reload goes on where the boards are. Fires `video-started` and
 * `video-error` (detail: the message).
 */
@customElement("cup-act-video")
export default class CupActVideo extends LitElement {
  static override styles = [
    resetStyles,
    iconStyles,
    adminStyles,
    css`
      :host {
        display: flex;
        flex-direction: column;
        align-items: flex-start;
        gap: 0.375rem;
      }

      video {
        width: 100%;
        max-height: 40vh;
        background: black; /* color-literal-ok: letterbox */
      }

      /* The hall has no audio path. */
      video::-webkit-media-controls-mute-button,
      video::-webkit-media-controls-volume-slider {
        display: none;
      }
    `,
  ];

  @property({ attribute: "act-id" }) actId = "";
  /** The act runs, so its video is the hall's. */
  @property({ type: Boolean }) running = false;
  /** When the act started; another start begins the video again. */
  @property({ attribute: "started-at" }) startedAt: string | null = null;

  @query("video") private video?: HTMLVideoElement;
  /** Commands go out one after the other, in the order they happened. */
  private queue = Promise.resolve();
  /** "Stopp" is on its way: the events of the pause before it don't count. */
  private stopping = false;

  get playing() {
    return !!this.video && !this.video.paused && !this.video.ended;
  }

  override updated(changed: PropertyValues<this>) {
    if (changed.get("running") === true && !this.running) {
      // The act is judged now.
      this.video?.pause();
    }
    if (changed.get("startedAt") && this.startedAt) {
      // A rerun: back to the start.
      this.video?.load();
    }
  }

  private send(playback: schemas.VideoState | null) {
    // A removed or ended act's late events must not reach the boards.
    if (!this.running || !this.isConnected) {
      return;
    }
    const actId = this.actId;
    this.queue = this.queue.then(async () => {
      try {
        await unwrap(
          client.setVideoPlayback({ body: { act_id: actId, playback } }),
        );
        if (playback?.playing) {
          this.dispatchEvent(new CustomEvent("video-started"));
        }
      } catch (error) {
        this.dispatchEvent(
          new CustomEvent("video-error", {
            detail: `Video nicht an die Anzeigen gemeldet: ${errorMessage(error)}`,
          }),
        );
      }
    });
  }

  private onStateChange() {
    const video = this.video;
    // At the end "pause" comes first; "ended" says it all.
    if (!video || video.ended || this.stopping) {
      return;
    }
    this.send({ position: video.currentTime, playing: !video.paused });
  }

  private onEnded() {
    this.send(null);
  }

  private onStop() {
    this.stopping = true;
    this.video?.pause();
    this.send(null);
    this.queue = this.queue.then(() => {
      this.video?.load();
      this.stopping = false;
    });
  }

  /** Goes on where the hall's video is, e.g. after a reload of the page. */
  private async onLoaded() {
    const video = this.video;
    if (!video || !this.running) {
      return;
    }
    const { playback } = await unwrap(client.getVideoPlayback());
    if (playback?.act_id !== this.actId || this.stopping) {
      return;
    }
    video.currentTime = playback.position;
    if (playback.playing) {
      await video.play();
    }
  }

  private onVolumeChange() {
    if (this.video && !this.video.muted) {
      this.video.muted = true;
    }
  }

  private onError() {
    this.dispatchEvent(
      new CustomEvent("video-error", {
        detail: "Das Video lässt sich in diesem Browser nicht abspielen.",
      }),
    );
  }

  override render() {
    return html`${keyed(
      this.actId,
      html`<video
          controls
          playsinline
          preload="auto"
          aria-label="Video der Kür (ohne Ton)"
          .muted=${true}
          src=${videoMediaUrl(this.actId)}
          @loadedmetadata=${this.onLoaded}
          @playing=${this.onStateChange}
          @pause=${this.onStateChange}
          @seeked=${this.onStateChange}
          @ended=${this.onEnded}
          @volumechange=${this.onVolumeChange}
          @error=${this.onError}
        ></video>`,
    )}
      <button class="btn" @click=${this.onStop}>
        <span class="material-icon" aria-hidden="true">stop</span>
        Stopp
      </button>`;
  }
}
