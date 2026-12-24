import { consume } from "@lit/context";
import { css, html, LitElement, nothing } from "lit";
import { customElement, state } from "lit/decorators.js";
import { repeat } from "lit/directives/repeat.js";
import { ApiError, errorMessage, PollController, unwrap } from "../../api";
import { LivePoll } from "../../live-socket";
import { pairingUrl } from "../../displays";
import { client, type schemas } from "../../apiClient";
import { displayColors, lightColors } from "../../styles/theme";
import "../elements/cup-timeplan.js";
import "../elements/cup-clock.js";
import "../elements/cup-countdown.js";
import "../elements/cup-fotobox.js";
import "../elements/cup-kuerfoto-slideshow.js";
import "../elements/cup-qr.js";
import "../elements/cup-hall-video.js";
import { type HallPlayback, nextVideoAct } from "../../video-sync";
import {
  type SystemStatus,
  systemStatusContext,
} from "../../contexts/systemStatus";
import {
  actClubNames,
  actParticipantsLabel,
  awardPicture,
  blockOf,
  blockPlayedActs,
  breakEnd,
  customOf,
  breakImage,
  competitionLogo,
  competitionName,
  currentTimeplanAct,
  currentTimeplanBreak,
  currentTimeplanEntry,
  isFinalist,
  isGroupActType,
  lastTimeplanAct,
  lastTimeplanEntry,
  nextTimeplanEntry,
  participantName,
  sponsorImage,
  startCategory,
  RERUN_LABEL,
  startActId,
  startName,
  type TimeplanStart,
  TimeplanStatus,
  timeplanStatus,
} from "../../utils";

/** How often the info board asks for new sponsors, in ms. */
const SPONSORS_RELOAD_MS = 60_000;

type Act = schemas.Act;
type Timeplan = schemas.Timeplan;

@customElement("cup-view-info-board")
export default class CupViewInfoBoard extends LitElement {
  @consume({ context: systemStatusContext, subscribe: true })
  systemStatus: SystemStatus | null = null;

  static override styles = [
    // A display: the aside is dark, the main area with the sponsors' logos
    // stays light, also in dark mode.
    lightColors(":host"),
    displayColors("aside"),
    css`
      * {
        margin: 0;
        padding: 0;
        box-sizing: border-box;
        font-family: "Mona Sans";
      }
      #wrapper {
        display: grid;
        grid-template-columns: 1fr 3fr;
        grid-template-rows: 1fr auto;
        grid-template-areas: "aside main" "aside footer";
        height: 100dvh;
        overflow: hidden;
        gap: 5vh;
        background: radial-gradient(
          circle at center,
          var(--color-primary-strong) 0.1vh,
          transparent 0.1vh
        );
        background-color: var(--color-surface);
        color: var(--color-text);
        background-size: 5vh 5vh;
        background-repeat: repeat;
      }

      footer {
        grid-area: footer;
        display: flex;
        justify-content: space-evenly;
        padding: 1rem;

        img {
          height: 7vh;
        }
      }

      aside {
        display: grid;
        grid-template-columns: 3fr 2fr;
        grid-template-rows: auto auto 1fr;
        grid-template-areas: "title title" "logo qrcode" "timeplan timeplan";
        gap: 3dvh 0;
        padding-top: 3dvh;
        background: var(--color-surface);
        color: var(--color-text);
        align-items: center;
        position: relative;
        height: 100%;
        grid-area: aside;

        h1 {
          font-size: 5dvh;
          text-align: center;
          font-family: "Andy", sans-serif;
          grid-area: title;
          text-wrap: balance;
        }

        cup-timeplan {
          overflow: hidden;
          flex-shrink: 1;
          width: 100%;
          height: 100%;
          grid-area: timeplan;
        }

        &::after {
          content: "";
          display: block;
          position: absolute;
          left: 0;
          bottom: 0;
          height: 25vh;
          width: 100%;
          background: linear-gradient(to top, var(--color-surface), transparent);
        }

        &::before {
          content: "";
          display: block;
          position: absolute;
          left: 100%;
          top: 0;
          height: 100%;
          width: 10vh;
          background: var(--color-surface);
          --size: 5vh;
          --m: 2;
          --R: calc(var(--size) * sqrt(var(--m) * var(--m) + 1));

          mask:
            radial-gradient(
                var(--R) at calc(-1 * var(--size) * var(--m)) 50%,
                black 99.8%, /* color-literal-ok: mask */
                transparent 100.2%
              )
              0% calc(50% - 2 * var(--size)) / 50% calc(4 * var(--size)),
            radial-gradient(
                var(--R) at calc(var(--size) * (1 + var(--m))) 50%,
                transparent 99.8%,
                black 100.2% /* color-literal-ok: mask */
              )
              0 50% / 50% calc(4 * var(--size)) repeat-y;
        }

        #qrcode {
          grid-area: qrcode;
          place-self: center;
          display: grid;
          justify-items: center;
          cup-qr {
            width: 15dvh;
          }
          h2 {
            text-align: center;
            margin-bottom: 1vh;
          }
          .url {
            margin-top: 0.5vh;
            font-size: 1.6vh;
            max-width: 22vw;
            overflow-wrap: anywhere;
            text-align: center;
          }
        }
      }

      #logo {
        grid-area: logo;
        height: 20dvh;
        /* The competition's logo can have any shape. */
        max-width: 100%;
        object-fit: contain;
        place-self: center;
      }

      #pairing {
        display: flex;
        flex-direction: column;
        align-items: center;
        justify-content: center;
        gap: 4dvh;
        height: 100dvh;
        text-align: center;
        background-color: var(--color-surface);
        color: var(--color-text);

        h1 {
          font-size: 6dvh;
          font-family: "Andy", sans-serif;
        }
        h2 {
          font-size: 4dvh;
        }
        #logo {
          height: 15dvh;
        }
        .pin {
          font-size: 12dvh;
          letter-spacing: 0.2em;
          font-variant-numeric: tabular-nums;
        }
        cup-qr {
          width: 25dvh;
        }
        p {
          font-size: 2.5dvh;
          max-width: 60vw;
        }
      }

      main {
        min-height: 0;
        min-width: 0;
        grid-area: main;
        padding: 10vh;
        padding-bottom: 0;
        align-self: center;
        position: relative;
        width: 100%;
        height: 100%;
        .break cup-kuerfoto-slideshow {
          width: 100%;
          min-height: 0;
          flex: 1;
        }
        .break,
        .warmup,
        .block-break,
        .act {
          display: flex;
          flex-direction: column;
          align-items: center;
          gap: 5vh;
          text-align: center;
          justify-content: center;
          height: 100%;
          width: 100%;

          & h1 {
            font-size: 10vh;
          }
          & h2 {
            font-size: 6vh;
          }
          & h3 {
            font-size: 4vh;
          }
        }

        .act {
          gap: 10vh;
          & h1 {
            font-size: 8vh;
          }

          & h2 {
            font-size: 6vh;
          }

          & h3 {
            font-size: 3vh;
          }
        }
      }

      main .break {
        gap: 1vh;
      }

      .judging {
        display: grid;
        grid-template-columns: 50% 50%;
        text-align: center;
        gap: 3vh;
        height: 100%;
        width: 100%;
        animation: show-judge-image 1s;

        &:has(cup-fotobox[invisible]) {
          grid-template-columns: 25% 50% 25%;
          animation: none;
        }

        & cup-fotobox {
          animation: show-judge-image-inside 1s;
        }

        & section {
          display: flex;
          flex-direction: column;
          align-items: center;
          gap: 5vh;
          text-align: center;
          grid-column: 2 / 3;
        }

        & h1 {
          font-size: 8vh;
        }

        & h2 {
          font-size: 5vh;
        }

        & h3 {
          font-size: 3vh;
        }
      }

      .riders {
        display: flex;
        flex-direction: row;
        display: grid;
        grid-auto-columns: 1fr;
        grid-auto-flow: column;
        align-items: center;
        gap: 10vh;
        text-align: center;
      }

      .rider.group h3 {
        text-wrap: balance;
      }

      cup-fotobox {
        min-height: 0;
        width: 100%;
      }

      .video-heading {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        justify-content: center;
        gap: 1vh 4vh;
        padding: 1.5vh 2vh;
        background: var(--color-surface);
        color: var(--color-text);
        text-align: center;

        & h1 {
          font-size: 5vh;
        }
        & h2 {
          font-size: 4vh;
        }
        & h3 {
          font-size: 2.5vh;
        }
      }

      @keyframes show-judge-image-inside {
        from {
          opacity: 0;
          display: none;
        }
        49.9999% {
          opacity: 0;
          display: none;
        }
        50% {
          opacity: 0;
          display: block;
        }
        to {
          opacity: 1;
          display: block;
        }
      }

      @keyframes show-judge-image {
        from {
          grid-template-columns: 25% 50% 25%;
        }
        50% {
          grid-template-columns: 50% 50% 0%;
        }
        to {
          grid-template-columns: 50% 50%;
        }
      }
    `,
  ];

  /** The last timeplan as JSON, to only re-render when it changed. */
  private lastRawTimeplan?: string;
  /** Which acts were shown (current and last) when `acts` was loaded. */
  private actsLoadedFor?: string;

  @state() predictedTimeplan?: Timeplan;
  /**
   * What the board shows. It is computed with every poll, because the
   * judging after a block's last act ends by time, without any change to the
   * timeplan.
   */
  @state() status?: TimeplanStatus;
  @state() acts = new Map<string, Act>();
  /** The footer's sponsors, loaded now and then (#291). */
  @state() sponsors: schemas.Sponsor[] = [];
  private sponsorsLoadedAt = 0;
  /** The Kürfotos the music control shows during an award ceremony. */
  @state() kuerfotos: string[] = [];

  /**
   * Whether the board may show the event: a logged-in browser, or a paired
   * display (#591). Until then it only shows the pairing screen.
   */
  @state() access: "checking" | "granted" | "pairing" = "checking";
  /** The code the pairing screen shows. */
  @state() pairingPin?: string;
  /** Why the server gives no code, e.g. while the rack in the hall leads. */
  @state() private pairingRefused?: string;
  private loggedIn = false;
  /** Set once the login is known; the display poll waits for it. */
  private started = false;

  /** The video the hall shows, if one plays. */
  @state() videoPlayback: HallPlayback | null = null;

  /** On its own, so the video goes on even if the timeplan doesn't load. */
  videoPoll = new PollController(this, 1000, (signal) =>
    this.refreshVideo(signal),
  );
  poll = new LivePoll(
    this,
    () => ["startlist", "timeplan"],
    (signal, changed) => {
      if (changed.has("startlist")) {
        this.actsLoadedFor = undefined;
      }
      return this.refresh(signal);
    },
    1000,
    // Predicted times move with the clock, without an event.
    { slowMs: 10_000 },
  );
  // The status also changes with the clock alone, e.g. when judging ends.
  clock = new PollController(this, 1000, () => {
    if (this.predictedTimeplan) {
      this.status = timeplanStatus(this.predictedTimeplan);
    }
  });
  /** A paired display polls the server too, so it is seen and can be unpaired. */
  displayPoll = new PollController(this, 2000, (signal) =>
    this.refreshDisplay(signal),
  );

  override connectedCallback() {
    super.connectedCallback?.();
    void this.start();
  }

  private async start() {
    // The jwt cookie is a login; anything else needs to be a paired display.
    this.loggedIn = (await fetch("/api/query/whoami")).ok;
    this.started = true;
    if (this.loggedIn) {
      this.access = "granted";
    } else {
      await this.refreshDisplay();
    }
    this.poll.runNow();
  }

  /** Asks the server whether this browser is a paired display. */
  async refreshDisplay(signal?: AbortSignal) {
    if (!this.started || this.loggedIn) {
      return;
    }
    const status = await unwrap<schemas.DisplayStatus>(
      client.pollDisplay({ signal }),
    );
    if (status.state === "paired") {
      const newlyPaired = this.access === "pairing";
      this.access = "granted";
      // The slow poll would leave the board empty for a while.
      if (newlyPaired) {
        this.poll.request();
      }
      return;
    }
    if (this.access !== "pairing") {
      // Back from a display that was unpaired: start from an empty board.
      this.lastRawTimeplan = undefined;
      this.predictedTimeplan = undefined;
      this.actsLoadedFor = undefined;
      this.videoPlayback = null;
      this.sponsors = [];
      this.sponsorsLoadedAt = 0;
      this.kuerfotos = [];
    }
    this.access = "pairing";
    if (status.state === "pairing") {
      this.pairingPin = status.pin;
      return;
    }
    // Once refused, ask for a code again only when the server takes changes.
    if (
      this.pairingRefused &&
      (await unwrap(client.getRackStatus({ signal }))).in_charge
    ) {
      return;
    }
    try {
      this.pairingPin = (
        await unwrap(client.requestPairingCode({ signal }))
      ).pin;
      this.pairingRefused = undefined;
    } catch (error) {
      if (!(error instanceof ApiError && error.status === 409)) {
        throw error;
      }
      this.pairingPin = undefined;
      this.pairingRefused = errorMessage(error);
    }
  }

  async refreshVideo(signal?: AbortSignal) {
    if (this.access !== "granted") {
      return;
    }
    const { playback } = await unwrap(client.getVideoPlayback({ signal }));
    this.videoPlayback = playback
      ? { ...playback, receivedAt: performance.now() }
      : null;
  }

  /**
   * Loads the timeplan. The acts are only reloaded when another act is shown,
   * which also picks up late changes (e.g. to a group's members).
   */
  async refresh(signal?: AbortSignal) {
    if (this.access !== "granted") {
      return;
    }
    // A public screen: never the internal entries, whoever is logged in.
    const timeplan = await unwrap(
      client.predictTimeplan({ signal, query: { public: true } }),
    );
    const shownActs = `${startActId(currentTimeplanAct(timeplan))}/${startActId(lastTimeplanAct(timeplan))}`;
    if (shownActs !== this.actsLoadedFor) {
      try {
        const acts = await unwrap(client.listActs({ signal }));
        this.acts = new Map(acts.map((act) => [act.id, act]));
        this.actsLoadedFor = shownActs;
      } catch (error) {
        // Keep showing the timeplan; the acts are retried with the next poll.
        console.error(error);
      }
    }
    await this.refreshSponsors(signal);
    const status = timeplanStatus(timeplan);
    await this.refreshKuerfotos(status, signal);
    const raw = JSON.stringify(timeplan);
    if (raw !== this.lastRawTimeplan) {
      this.predictedTimeplan = timeplan;
      this.lastRawTimeplan = raw;
    }
    if (status !== this.status) {
      this.status = status;
    }
  }

  /** Only an award entry shows Kürfotos; the old ones stay if it fails. */
  private async refreshKuerfotos(status: TimeplanStatus, signal?: AbortSignal) {
    let kuerfotos: string[] = [];
    if (status === TimeplanStatus.Award) {
      try {
        kuerfotos = await unwrap(client.getShownKuerfotos({ signal }));
      } catch (error) {
        console.error(error);
        return;
      }
    }
    // A new array alone would render the whole board again with every poll.
    if (JSON.stringify(kuerfotos) !== JSON.stringify(this.kuerfotos)) {
      this.kuerfotos = kuerfotos;
    }
  }

  /** Reloads the sponsors once a minute; the old ones stay if it fails. */
  private async refreshSponsors(signal?: AbortSignal) {
    if (Date.now() - this.sponsorsLoadedAt < SPONSORS_RELOAD_MS) {
      return;
    }
    this.sponsorsLoadedAt = Date.now();
    try {
      const sponsors = await unwrap(client.listSponsors({ signal }));
      if (JSON.stringify(sponsors) !== JSON.stringify(this.sponsors)) {
        this.sponsors = sponsors;
      }
    } catch (error) {
      console.error(error);
    }
  }

  /**
   * The riders of an act with their clubs. A group shows its name and clubs
   * instead, since tiles for 9 or more riders don't fit on the board.
   */
  renderPerformers(actId: string | undefined) {
    const act = actId ? this.acts.get(actId) : undefined;
    if (!act) {
      return nothing;
    }
    if (isGroupActType(act.act_type)) {
      return html`<div class="riders">
        <div class="rider group">
          <h2>${actParticipantsLabel(act)}</h2>
          <h3>${actClubNames(act).join(" · ")}</h3>
        </div>
      </div>`;
    }
    return html`<div class="riders">
      ${repeat(
        act.participants,
        (p) => p.id,
        (p) => html`
          <div class="rider">
            <h2>${participantName(p)}</h2>
            <h3>${p.club_name}</h3>
          </div>
        `,
      )}
    </div>`;
  }

  renderMain() {
    if (!this.predictedTimeplan) {
      return html`<div class="break">
        <cup-fotobox
          src=${breakImage()}
          auto-reload
        ></cup-fotobox>
        <cup-clock></cup-clock>
      </div>`;
    }
    const timeplan = this.predictedTimeplan;
    const status = this.status ?? timeplanStatus(timeplan);
    const currentEntry = currentTimeplanEntry(timeplan);
    const currentAct = currentTimeplanAct(timeplan);
    // A block's last act is judged after the block has ended; the act and its
    // block are then the last ended ones.
    const lastAct = lastTimeplanAct(timeplan);
    const lastEntry = lastTimeplanEntry(timeplan);
    const nextEntry = nextTimeplanEntry(timeplan);
    const currentBlock = blockOf(currentEntry);
    const nextBlock = blockOf(nextEntry);
    switch (status) {
      case TimeplanStatus.Break:
        return html`<div class="break">
          <cup-fotobox
            src=${lastEntry ? "/api/photos/random" : breakImage()}
            auto-reload
          ></cup-fotobox>
          <cup-clock></cup-clock>
        </div>`;
      case TimeplanStatus.Warmup:
        return html`<div class="warmup">
          <h1>Einfahrzeit</h1>
          <h2>${currentBlock?.description}</h2>
          ${
            // The next block warms up together with this one.
            nextBlock?.einfahrzeit_seconds === 0
              ? html`<h2>${nextBlock.description}</h2>`
              : nothing
          }
          <cup-countdown
            .time=${new Date(
              new Date(currentEntry?.predicted_start || "").getTime() +
                (currentBlock?.warmup_seconds ?? 0) * 1000,
            )}
          ></cup-countdown>
        </div>`;
      case TimeplanStatus.BlockBreak: {
        // It runs until "Weiter"; the countdown stays at 0 after its time.
        const pause = currentTimeplanBreak(timeplan);
        return html`<div class="block-break">
          <h1>${pause?.label}</h1>
          <h2>${currentBlock?.description}</h2>
          ${
            pause
              ? html`<cup-countdown .time=${breakEnd(pause)}></cup-countdown>`
              : nothing
          }
        </div>`;
      }
      case TimeplanStatus.Act:
        return html`<div class="act">
          ${
            currentAct && this.isVideo(currentAct)
              ? html`<h2>Videokür</h2>`
              : nothing
          }
          ${currentAct && startName(currentAct) ? html`<h1>${startName(currentAct)}</h1>` : nothing}
          ${this.renderPerformers(startActId(currentAct))}
          <h3>${currentAct && startCategory(currentAct)}${currentAct?.rerun ? ` · ${RERUN_LABEL}` : nothing}</h3>
        </div>`;
      case TimeplanStatus.Judging:
        return html`<div class="judging">
          <cup-fotobox
            src="/api/photos/newest?date=${Math.floor(Date.now() / 1000 / 60)}"
          ></cup-fotobox>
          <section>
            <h3>Das war...</h3>
            ${lastAct && startName(lastAct) ? html`<h1>${startName(lastAct)}</h1>` : nothing}
            ${this.renderPerformers(startActId(lastAct))}
            <h3>${lastAct && startCategory(lastAct)}${lastAct?.rerun ? ` · ${RERUN_LABEL}` : nothing}</h3>
            <cup-clock></cup-clock>
          </section>
        </div>`;
      case TimeplanStatus.Award: {
        // A custom entry: its name and the clock, with the shown Kürfotos
        // or else the break image, unless it asks for the clock alone.
        const custom = customOf(currentEntry);
        const picture = awardPicture(custom);
        return html`<div class="break">
          ${
            picture || this.kuerfotos.length
              ? html`<cup-kuerfoto-slideshow .photos=${this.kuerfotos}>
                  ${
                    picture
                      ? html`<cup-fotobox
                          src=${picture}
                          auto-reload
                        ></cup-fotobox>`
                      : nothing
                  }
                </cup-kuerfoto-slideshow>`
              : nothing
          }
          <h1>${custom?.label ?? "Siegerehrung"}</h1>
          <cup-clock></cup-clock>
        </div>`;
      }
    }
    return nothing;
  }

  private isVideo(start: TimeplanStart) {
    const act = isFinalist(start) ? start.act : start;
    return act?.act_format === "video";
  }

  /** The hall's video, with the next one loading behind it. */
  private renderVideo() {
    const timeplan = this.predictedTimeplan;
    const acts = (timeplan?.items ?? []).flatMap(blockPlayedActs);
    const playing = this.videoPlayback?.act_id;
    // The running one: the act may also have run before (heat, rerun).
    const act = acts.find((a) => a.id === playing && a.status === "Started");
    const next = nextVideoAct(acts, playing);
    return html`<cup-hall-video
      .playback=${this.videoPlayback}
      .preload=${next?.id}
    >
      <div class="video-heading">
        ${act?.name ? html`<h1>${act.name}</h1>` : nothing}
        ${this.renderPerformers(playing)}
        <h3>${act?.category_description}${act?.rerun ? ` · ${RERUN_LABEL}` : nothing}</h3>
      </div>
    </cup-hall-video>`;
  }

  /** The QR code to the photos, if the event config has a link. */
  renderPhotosQr() {
    const url = this.systemStatus?.competition?.photos_url;
    if (!url) {
      return nothing;
    }
    return html`<div id="qrcode">
      <h2>Fotos</h2>
      <cup-qr .value=${url} label="QR-Code zu den Fotos"></cup-qr>
      <span class="url">${url.replace(/^https?:\/\//, "").replace(/\/$/, "")}</span>
    </div>`;
  }

  /** The sponsors' logos; no footer without sponsors (#291). */
  renderSponsors() {
    if (!this.sponsors.length) {
      return nothing;
    }
    return html`<footer>
      ${repeat(
        this.sponsors,
        (sponsor) => sponsor.id,
        (sponsor) =>
          html`<img
            src=${sponsorImage(sponsor.id, sponsor.version)}
            alt=${sponsor.name}
          />`,
      )}
    </footer>`;
  }

  /** Until paired or logged in: the code to pair the board with. */
  renderPairing() {
    const name = competitionName(this.systemStatus?.competition);
    return html`<div id="pairing">
      <img id="logo" src=${competitionLogo()} alt=${name} />
      <h1>${name}</h1>
      <h2>Nicht gekoppelt</h2>
      ${
        this.pairingPin
          ? html`<div class="pin">${this.pairingPin}</div>
              <cup-qr
                .value=${pairingUrl(location.origin, this.pairingPin)}
                label="QR-Code zum Koppeln"
              ></cup-qr>`
          : nothing
      }
      <p>
        ${
          this.pairingRefused ??
          "Zum Koppeln unter „Anzeigen“ in der Verwaltung den Code eingeben oder den QR-Code scannen."
        }
      </p>
    </div>`;
  }

  override render() {
    if (this.access !== "granted") {
      return this.access === "pairing" ? this.renderPairing() : nothing;
    }
    return html`
      <div id="wrapper">
        <aside>
          <h1>${competitionName(this.systemStatus?.competition)}</h1>
          <img
            id="logo"
            src=${competitionLogo()}
            alt=${competitionName(this.systemStatus?.competition)}
          />
          ${this.renderPhotosQr()}
          <cup-timeplan .timeplan=${this.predictedTimeplan}></cup-timeplan>
        </aside>
        <main>${this.renderMain()}</main>
        ${this.renderSponsors()}
      </div>
      ${this.renderVideo()}
    `;
  }
}
