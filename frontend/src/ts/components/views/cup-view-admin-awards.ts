import { consume } from "@lit/context";
import { css, html, LitElement, nothing } from "lit";
import { customElement, state } from "lit/decorators.js";
import { classMap } from "lit/directives/class-map.js";
import { keyed } from "lit/directives/keyed.js";
import { live } from "lit/directives/live.js";
import { repeat } from "lit/directives/repeat.js";
import { failureText, PollController, unwrap } from "../../api";
import { nextFreeSong, stepText } from "../../awards";
import { LivePoll } from "../../live-socket";
import { client } from "../../apiClient";
import { kuerfotoStore, watchKuerfotos } from "../../kuerfoto-store";
import { thumbnailUrl } from "../../kuerfotos";
import { type User, userContext } from "../../contexts/user";
import { can } from "../../roles";
import type { schemas } from "../../apiClient";
import {
  type ControllerMessage,
  connectionLabel,
  type HubState,
  interpolatePosition,
  type PlayerStatus,
  PlayerSocket,
  playbackLabels,
  playbackTones,
  playerSocketUrl,
  type ToController,
} from "../../player";
import { adminStyles } from "../../styles/admin";
import { iconStyles, resetStyles } from "../../styles/base";
import {
  actMatchesSearch,
  actParticipantsLabel,
  songFile,
  songUrl,
} from "../../utils";
import { songDurationChip } from "../../song-duration-chip";
import "../elements/cup-waveform.js";

type Act = schemas.Act;
type Category = schemas.Category;

/**
 * The award ceremony (ADR 0043): the groups with their places, the info
 * board's ceremony screen and the music, played on demand on the active
 * player (chosen in the music control) or else in this browser. All of it is
 * the server's, so every open view and a reload see the same. The jury lead
 * only enters places; screen and music are the music control's.
 */
@customElement("cup-view-admin-awards")
export default class CupViewAdminAwards extends LitElement {
  static override styles = [
    resetStyles,
    iconStyles,
    adminStyles,
    css`
      #wrapper {
        display: grid;
        grid-template-columns: minmax(16rem, 2fr) minmax(0, 3fr);
        grid-template-areas:
          "header header"
          "screen screen"
          "side groups";
        align-content: start;
        gap: 0.5rem 1rem;
        padding: 0.5rem 0.75rem;
      }

      #wrapper.places-only {
        grid-template-columns: minmax(0, 48rem);
        grid-template-areas: "header" "screen" "groups";
        justify-content: center;
      }

      header {
        grid-area: header;
        align-items: center;
      }

      header h1 {
        margin: 0;
        font-size: 1.6em;
      }

      /* What the hall sees and what comes next, always in view. */
      #screen {
        grid-area: screen;
        position: sticky;
        top: var(--admin-sticky-top, 0px);
        z-index: 1;
        display: grid;
        gap: 0.25rem;
        padding: 0.375rem 0.625rem;
        border: 1px solid var(--color-border);
        border-left: 6px solid var(--color-primary-strong);
        border-radius: 4px;
        background: var(--color-surface);
        font-size: 1.1em;

        & .btn {
          min-height: 2.75rem;
        }

        & .next {
          flex: 1 1 14rem;
          justify-content: center;
          text-align: center;
          white-space: normal;
        }
      }

      /* The running song stays with it, as small as it gets. */
      #screen .now {
        --wave-height: 2rem;
        padding: 0.25rem 0 0;
        border: 0;
        border-top: 1px solid var(--color-border);
        font-size: 0.9em;

        & .row:first-child {
          flex-wrap: nowrap;
        }

        & .title {
          min-width: 0;
          overflow: hidden;
          text-overflow: ellipsis;
          white-space: nowrap;
          font-size: 1.1em;
        }
      }

      section,
      .side {
        display: flex;
        flex-direction: column;
        gap: 0.375rem;
        min-width: 0;
      }

      .side {
        grid-area: side;
      }

      #groups {
        grid-area: groups;
        gap: 0.75rem;
      }

      .group {
        padding: 0.375rem 0.625rem;
        border: 1px solid var(--color-border);
        border-radius: 4px;

        & h3 {
          margin: 0;
          overflow-wrap: anywhere;
        }

        & select {
          min-height: 2.25rem;
          font-size: 16px;
        }
      }

      li.shown {
        outline: 2px solid var(--color-primary-strong);
        outline-offset: -2px;
      }

      h2 {
        margin: 0;
        font-size: 1.1em;
      }

      input[type="search"] {
        width: 100%;
        font-size: 1.1em;
        padding: 0.25rem 0.5rem;
      }

      .group ol {
        max-height: none;
      }

      ul,
      ol {
        display: grid;
        align-content: start;
        gap: 2px;
        max-height: 60vh;
        overflow: auto;
        list-style: none;
      }

      li {
        flex-wrap: wrap;
        display: flex;
        align-items: center;
        gap: 0.375rem;
        padding: 3px 4px;
        border-bottom: 1px solid var(--color-border);
      }

      li .label {
        flex: 1 1 10rem;
        min-width: 0;
        overflow-wrap: anywhere;
      }

      li .label .muted {
        display: block;
      }

      .photos {
        display: inline-flex;
        align-items: center;
        gap: 2px;
      }

      .photos img {
        width: 2.5rem;
        height: 2rem;
        object-fit: cover;
        border-radius: 2px;
      }

      ol li .label {
        font-size: 1.15em;
      }

      li.played .label {
        color: var(--color-text-muted);
        text-decoration: line-through;
      }

      li.playing {
        background: var(--color-ok-soft);
      }

      li.playing .label {
        font-weight: 650;
      }

      /* The song that plays now. */
      .now {
        display: grid;
        gap: 0.25rem;
        padding: 0.375rem 0.625rem;
        border: 1px solid var(--color-border);
        border-left: 6px solid var(--color-warning);
        border-radius: 4px;
      }

      .now .title {
        font-size: 1.3em;
        font-weight: 650;
      }

      .volume {
        display: inline-flex;
        align-items: center;
        gap: 0.25rem;
      }

      @media (max-width: 50rem) {
        #wrapper,
        #wrapper.places-only {
          grid-template-columns: minmax(0, 1fr);
          grid-template-areas: "header" "screen" "groups" "side";
        }

        .icon-btn,
        li .btn {
          min-width: 2.75rem;
          min-height: 2.75rem;
        }

        /* Place and name on one line, what can be done with it below. */
        ol li .label {
          flex-basis: calc(100% - 6rem);
        }

        .group h3 {
          flex-basis: 100%;
        }

        .photos img {
          display: none;
        }

        #screen {
          font-size: 1em;

          & .next {
            flex-basis: 10rem;
          }

          & .back {
            flex: 0 1 8rem;
            white-space: normal;
          }

          & .word {
            display: none;
          }

          & input[type="range"] {
            width: 6rem;
          }
        }
      }
    `,
  ];

  @state() private acts: Act[] = [];
  @state() private categories: Category[] = [];
  @state() private hub?: HubState;
  @state() private search = "";
  @state() private error = "";
  /** The entry playing in this browser, and when it started (to restart it). */
  @state() private playingHere?: { id: string; start: number };
  @state() private volumeDraft?: number;
  /** For the jury lead; the music control gets them from the hub. */
  @state() private polled?: schemas.Awards;
  /** A screen command is on its way. */
  @state() private busy = false;
  /** The step just changed: a second tap must not show the next one early. */
  @state() private settling = false;
  private settleTimer?: ReturnType<typeof setTimeout>;
  private lastScreen?: string;
  /** The group "Einreihen" adds to; empty for a free song. */
  @state() private target = "";
  @state() private newGroup = "";
  @consume({ context: userContext, subscribe: true })
  @state()
  private user: User | null = null;
  /** The active player's last status and when it came, for the playhead. */
  private anchor?: { json: string; status: PlayerStatus; at: number };

  private remote = new PlayerSocket<ToController, ControllerMessage>({
    url: () => playerSocketUrl(location, "controller"),
    onMessage: (message) => this.onMessage(message),
    onChange: () => this.requestUpdate(),
  });

  actsPoll = new LivePoll(
    this,
    () => ["startlist"],
    async (signal) => {
      if (!this.controls) {
        return;
      }
      [this.acts, this.categories] = await Promise.all([
        unwrap(client.listActs({ signal })),
        unwrap(client.listCategories({ signal })),
      ]);
    },
    60_000,
  );
  photosPoll = new PollController(this, 10_000, async (signal) => {
    if (this.controls) {
      await kuerfotoStore.load(signal);
    }
  });
  awardsPoll = new PollController(this, 2000, async (signal) => {
    if (this.user && !this.controls) {
      this.polled = await unwrap(client.getAwards({ signal }));
    }
  });
  // The connection label counts down to the next attempt.
  clock = new PollController(this, 1000, () => this.requestUpdate());

  constructor() {
    super();
    watchKuerfotos(this);
  }

  override connectedCallback() {
    super.connectedCallback?.();
    this.start();
  }

  override disconnectedCallback() {
    super.disconnectedCallback?.();
    this.remote.close();
    this.started = false;
    this.unlock();
  }

  private started = false;

  override willUpdate() {
    if (!this.awards) {
      return;
    }
    const screen = JSON.stringify(this.awards.screen ?? null);
    if (this.lastScreen !== undefined && screen !== this.lastScreen) {
      clearTimeout(this.settleTimer);
      this.settling = true;
      this.settleTimer = setTimeout(() => (this.settling = false), 1000);
    }
    this.lastScreen = screen;
  }

  private unlock() {
    clearTimeout(this.settleTimer);
    this.settling = false;
  }

  /** Whether a song is loaded on the active player or in this browser. */
  private get songLoaded() {
    return this.activePlayer
      ? !!this.hub?.cue
      : !!this.hub?.queue.some((entry) => entry.id === this.playingHere?.id);
  }

  private get controls() {
    return can(this.user, "control_music");
  }

  override updated(changed: Map<PropertyKey, unknown>) {
    super.updated(changed);
    if (changed.has("user")) {
      this.remote.allow(this.controls);
      // A role granted while the page is open.
      if (this.started && this.controls) {
        this.remote.open();
      }
    }
    this.start();
  }

  /** Once the user is known: the socket is only the music control's. */
  private start() {
    if (this.started || !this.user || !this.isConnected) {
      return;
    }
    this.started = true;
    if (this.controls) {
      this.remote.open();
    }
    // The polls' first run is only after their interval.
    void this.actsPoll.runNow();
    void this.photosPoll.runNow();
    void this.awardsPoll.runNow();
  }

  private onMessage(message: ToController) {
    if (message.type === "error") {
      this.error = message.message;
      return;
    }
    const active = message.players.find(
      (player) => player.id === message.active_player,
    );
    if (active) {
      const json = JSON.stringify(active.status);
      if (this.anchor?.json !== json) {
        this.anchor = { json, status: active.status, at: performance.now() };
      }
    } else {
      this.anchor = undefined;
    }
    if (
      this.volumeDraft !== undefined &&
      Math.abs(message.volume - this.volumeDraft) < 0.001
    ) {
      this.volumeDraft = undefined;
    }
    this.hub = message;
  }

  /** Sends a command; says so if it couldn't. */
  private send(message: ControllerMessage) {
    if (this.remote.send(message)) {
      this.error = "";
      return true;
    }
    this.error =
      "Keine Verbindung zum Server – der Befehl wurde nicht gesendet.";
    return false;
  }

  private get activePlayer() {
    const id = this.hub?.active_player;
    return id
      ? this.hub?.players.find((player) => player.id === id)
      : undefined;
  }

  private get awards(): schemas.Awards | undefined {
    return this.controls ? this.hub : this.polled;
  }

  /** Runs an HTTP command; says so if it failed. */
  private async run(context: string, command: () => Promise<unknown>) {
    this.error = "";
    try {
      await command();
    } catch (error) {
      this.error = failureText(context, error);
    }
    await this.awardsPoll.runNow();
  }

  override render() {
    const controls = this.controls;
    const connected = this.remote.state === "open";
    const player = this.activePlayer;
    const awards = this.awards;
    const loaded = this.songLoaded;
    return html`<div id="wrapper" class=${controls ? "" : "places-only"}>
      <header class="row">
        <h1>Siegerehrung</h1>
        ${
          controls
            ? html`<span class="muted">Musik über</span>
                ${
                  player
                    ? html`<span
                        class="chip info"
                        title="Gewählt in der Musiksteuerung"
                        >„${player.name}“</span
                      >`
                    : html`<span class="chip muted">diesen Browser</span>`
                }
                <span
                  class="chip ${connected ? "ok" : this.remote.state === "connecting" ? "info" : "bad"}"
                  >Fernsteuerung ${connectionLabel(this.remote)}</span
                >
                <span class="spacer"></span>
                <a class="small" href="/admin-music-control"
                  >Player in der Musiksteuerung wählen</a
                >`
            : html`<span class="muted">Plätze eintragen</span>`
        }
      </header>
      ${awards ? this.renderScreen(awards, controls, connected, loaded) : nothing}
      ${
        controls
          ? html`<div class="side">
              ${loaded ? nothing : this.renderNow(connected)}
              ${this.renderFreeSongs(connected)}
              ${this.renderSearch(connected)}
            </div>`
          : nothing
      }
      ${awards ? this.renderGroups(awards, controls, connected) : nothing}
    </div>`;
  }

  private renderScreen(
    awards: schemas.Awards,
    controls: boolean,
    connected: boolean,
    loaded: boolean,
  ) {
    const { screen, next, ceremony } = awards;
    const locked = !connected || this.busy || this.settling;
    return html`<div id="screen">
      <div aria-live="polite">
        Halle zeigt:
        <strong
          >${ceremony ? stepText(awards, screen) : "keine Siegerehrung"}</strong
        >
      </div>
      ${
        screen?.entry_id && !awards.show_details
          ? html`<span class="muted small"
              >${
                awards.show_photos
                  ? "Die Halle sieht nur Fotos, ohne Platz und Namen; ohne Foto den Gruppentitel."
                  : "Die Halle sieht nur den Gruppentitel."
              }</span
            >`
          : nothing
      }
      ${
        this.error
          ? html`<div class="error-banner" role="alert">${this.error}</div>`
          : nothing
      }
      ${
        !ceremony
          ? html`<span class="muted small"
              >Anzeigen geht, während das Info-Board im Zeitplan die
              Siegerehrung vorsieht.</span
            >`
          : controls
            ? html`<div class="row">
                <button
                  class="btn primary next"
                  ?disabled=${locked || (!next && !screen)}
                  @click=${this.showNext}
                >
                  ${
                    next || screen
                      ? `Weiter: ${stepText(awards, next)}`
                      : awards.queue.some(
                            (e) => e.group_id && e.place && e.place <= 3,
                          )
                        ? "Alle Gruppen mit Plätzen gezeigt"
                        : "Noch keine Plätze eingetragen"
                  }
                </button>
                <button
                  class="btn back"
                  ?disabled=${locked || !screen}
                  @click=${this.showNothing}
                >
                  Zurück zu „Siegerehrung“
                </button>
              </div>`
            : html`<span class="muted small"
                >Als Nächstes: ${stepText(awards, next)}</span
              >`
      }
      ${loaded && controls ? this.renderNow(connected) : nothing}
    </div>`;
  }

  private renderGroups(
    awards: schemas.Awards,
    controls: boolean,
    connected: boolean,
  ) {
    return html`<section id="groups">
      ${repeat(
        awards.groups,
        (group) => group.id,
        (group, index) =>
          this.renderGroup(awards, group, index, controls, connected),
      )}
      ${
        awards.groups.length
          ? nothing
          : html`<span class="muted">Noch keine Gruppen.</span>`
      }
      ${
        controls
          ? html`<form class="row" @submit=${this.addGroup}>
              <button type="button" class="btn" @click=${this.createGroups}>
                Aus Kategorien und Finals übernehmen
              </button>
              <input
                class="inline"
                aria-label="Name der neuen Gruppe"
                placeholder="Eigene Gruppe"
                .value=${live(this.newGroup)}
                @input=${this.onNewGroup}
              />
              <button class="btn" ?disabled=${!this.newGroup.trim()}>
                Anlegen
              </button>
            </form>`
          : nothing
      }
    </section>`;
  }

  private renderGroup(
    awards: schemas.Awards,
    group: schemas.AwardGroup,
    index: number,
    controls: boolean,
    connected: boolean,
  ) {
    const entries = awards.queue.filter((e) => e.group_id === group.id);
    const titleShown =
      awards.screen?.group_id === group.id && !awards.screen.entry_id;
    const showable =
      controls && connected && awards.ceremony && !this.busy && !this.settling;
    return html`<div class="group">
      <div class="row">
        <h3>${group.name}</h3>
        ${group.done ? html`<span class="chip ok">gezeigt</span>` : nothing}
        <span class="spacer"></span>
        ${
          controls
            ? html`<button
                  class="btn small"
                  data-group=${group.id}
                  aria-pressed=${titleShown}
                  ?disabled=${!showable}
                  @click=${this.showStep}
                >
                  Titel zeigen
                </button>
                <button
                  class="icon-btn"
                  data-group=${group.id}
                  data-to=${index - 1}
                  aria-label="Gruppe ${group.name} nach oben"
                  ?disabled=${index === 0}
                  @click=${this.moveGroup}
                >
                  arrow_upward
                </button>
                <button
                  class="icon-btn"
                  data-group=${group.id}
                  data-to=${index + 1}
                  aria-label="Gruppe ${group.name} nach unten"
                  ?disabled=${index === awards.groups.length - 1}
                  @click=${this.moveGroup}
                >
                  arrow_downward
                </button>
                <button
                  class="icon-btn"
                  data-group=${group.id}
                  aria-label="Gruppe ${group.name} umbenennen"
                  @click=${this.renameGroup}
                >
                  edit
                </button>
                <button
                  class="icon-btn danger"
                  data-group=${group.id}
                  aria-label="Gruppe ${group.name} löschen"
                  @click=${this.deleteGroup}
                >
                  delete
                </button>`
            : nothing
        }
      </div>
      <ol aria-label="Küren in ${group.name}">
        ${repeat(
          entries,
          (entry) => entry.id,
          (entry) => {
            const shown = awards.screen?.entry_id === entry.id;
            return html`<li class=${classMap(this.entryClasses(entry, shown))}>
              <select
                class="inline"
                data-id=${entry.id}
                aria-label="Platz für ${entry.label}"
                @change=${this.onPlace}
              >
                ${this.renderPlaces(entry.place, entries.length)}
              </select>
              <span class="label">${entry.label}</span>
              ${
                controls
                  ? html`${this.renderPhotos(entry.act_id)}
                      ${this.renderPlay(entry, connected)}
                      <button
                        class="btn small"
                        data-group=${group.id}
                        data-entry=${entry.id}
                        aria-label="${entry.label} zeigen"
                        aria-pressed=${shown}
                        ?disabled=${!showable || !entry.place || entry.place > 3}
                        @click=${this.showStep}
                      >
                        Zeigen
                      </button>
                      <button
                        class="icon-btn danger"
                        data-id=${entry.id}
                        aria-label="${entry.label} aus der Gruppe entfernen"
                        ?disabled=${!connected}
                        @click=${this.onRemove}
                      >
                        close
                      </button>`
                  : nothing
              }
            </li>`;
          },
        )}
      </ol>
    </div>`;
  }

  private entryClasses(entry: schemas.QueueEntry, shown: boolean) {
    return {
      shown,
      played: entry.state === "played",
      playing: this.activePlayer
        ? entry.state === "playing" || entry.state === "paused"
        : entry.id === this.playingHere?.id,
    };
  }

  /** "–" and the places, at least the three shown ones. */
  private renderPlaces(place: number | null | undefined, acts: number) {
    const places = Array.from(
      { length: Math.max(3, acts, place ?? 0) },
      (_, i) => i + 1,
    );
    return html`<option value="" .selected=${live(!place)}>–</option>${repeat(
      places,
      (n) => n,
      (n) =>
        html`<option value=${n} .selected=${live(place === n)}>
            ${n}.
          </option>`,
    )}`;
  }

  private renderPlay(entry: schemas.QueueEntry, connected: boolean) {
    const act = this.acts.find((a) => a.id === entry.act_id);
    return html`<button
      class="icon-btn primary"
      data-id=${entry.id}
      title=${act?.song_file ? "Abspielen" : "Keine Musik"}
      aria-label="${entry.label} abspielen"
      ?disabled=${!connected || !act?.song_file}
      @click=${this.onPlay}
    >
      play_arrow
    </button>`;
  }

  private renderSearch(connected: boolean) {
    const groups = this.awards?.groups ?? [];
    // A group may also take an act without music.
    const results = this.acts.filter(
      (act) =>
        (this.target || act.song_file) && actMatchesSearch(act, this.search),
    );
    return html`<section id="search">
      <h2>Küren suchen</h2>
      <label
        >Einreihen in
        <select class="inline" @change=${this.onTarget}>
          <option value="" .selected=${!this.target}>Freie Songs</option>
          ${repeat(
            groups,
            (group) => group.id,
            (group) =>
              html`<option
                value=${group.id}
                .selected=${this.target === group.id}
              >
                ${group.name}
              </option>`,
          )}
        </select></label
      >
      <input
        class="inline"
        type="search"
        placeholder="Kür, FahrerInnen, Verein, Kategorie oder Song"
        aria-label="Kür suchen"
        .value=${this.search}
        @input=${this.onSearch}
      />
      <ul aria-label="Gefundene Küren">
        ${repeat(
          results,
          (act) => act.id,
          (act) => html`<li>
            <span class="label"
              >${act.name ? `${act.name} – ` : ""}${actParticipantsLabel(act)}
              <span class="muted small"
                >${act.category ?? "ohne Kategorie"} ·
                ${act.song_file_name ?? "ohne Musik"} ·
                ${songDurationChip(act, this.categories)}</span
              ></span
            >
            <button
              class="btn small"
              data-id=${act.id}
              ?disabled=${!connected}
              @click=${this.onAdd}
            >
              Einreihen
            </button>
          </li>`,
        )}
      </ul>
      ${
        results.length
          ? nothing
          : html`<span class="muted">Keine Kür gefunden.</span>`
      }
    </section>`;
  }

  private renderFreeSongs(connected: boolean) {
    const queue = this.hub?.queue ?? [];
    const free = queue.filter((entry) => !entry.group_id);
    const open = free.filter((entry) => entry.state === "queued").length;
    return html`<section id="queue">
      <div class="row">
        <h2>Freie Songs</h2>
        <span class="muted small"
          >${free.length ? `${open} von ${free.length} offen` : ""}</span
        >
        <span class="spacer"></span>
        <button
          class="btn primary"
          ?disabled=${!connected || !open}
          title="Den nächsten offenen Song abspielen"
          @click=${this.playNext}
        >
          <span class="material-icon" aria-hidden="true">skip_next</span>
          Nächster
        </button>
        <button
          class="btn"
          ?disabled=${!connected || !free.length}
          @click=${this.clear}
        >
          Leeren
        </button>
      </div>
      <ol aria-label="Freie Songs der Siegerehrung">
        ${repeat(
          free,
          (entry) => entry.id,
          (entry, index) => {
            // Positions are those of the whole queue.
            const above = free[index - 1];
            const below = free[index + 1];
            return html`<li
              class=${classMap(this.entryClasses(entry, false))}
            >
              <button
                class="icon-btn primary"
                data-id=${entry.id}
                title="Abspielen"
                aria-label="${entry.label} abspielen"
                ?disabled=${!connected}
                @click=${this.onPlay}
              >
                play_arrow
              </button>
              <span class="label">${entry.label}</span>
              ${this.renderPhotos(entry.act_id)}
              ${songDurationChip(
                this.acts.find((a) => a.id === entry.act_id) ?? {},
                this.categories,
              )}
              <button
                class="icon-btn"
                data-id=${entry.id}
                data-to=${above ? queue.indexOf(above) : ""}
                title="Nach oben"
                aria-label="${entry.label} nach oben"
                ?disabled=${!connected || !above}
                @click=${this.onMove}
              >
                arrow_upward
              </button>
              <button
                class="icon-btn"
                data-id=${entry.id}
                data-to=${below ? queue.indexOf(below) : ""}
                title="Nach unten"
                aria-label="${entry.label} nach unten"
                ?disabled=${!connected || !below}
                @click=${this.onMove}
              >
                arrow_downward
              </button>
              <button
                class="icon-btn danger"
                data-id=${entry.id}
                title="Entfernen"
                aria-label="${entry.label} entfernen"
                ?disabled=${!connected}
                @click=${this.onRemove}
              >
                close
              </button>
            </li>`;
          },
        )}
      </ol>
    </section>`;
  }

  /** Which entries have Kürfotos: the first ones and how many. */
  private renderPhotos(actId: string) {
    const photos = kuerfotoStore
      .of(actId)
      .filter((photo) => photo.status === "available");
    if (!photos.length) {
      return nothing;
    }
    const label = photos.length === 1 ? "1 Foto" : `${photos.length} Fotos`;
    return html`<span class="photos" title="Kürfotos"
      >${repeat(
        photos.slice(0, 3),
        (photo) => photo.id,
        (photo) =>
          html`<img
            src=${thumbnailUrl(photo.image_url)}
            loading="lazy"
            alt=""
          />`,
      )}<span class="chip info">${label}</span></span
    >`;
  }

  /** What plays now: on the active player, or in this browser. */
  private renderNow(connected: boolean) {
    const hub = this.hub;
    const player = this.activePlayer;
    if (player && hub) {
      const status = player.status;
      const cue = hub.cue;
      const playing = status.state === "playing";
      const anchor = this.anchor;
      const position = anchor
        ? interpolatePosition(anchor.status, performance.now() - anchor.at)
        : status.position;
      const volume = this.volumeDraft ?? hub.volume;
      return html`<div class="now">
        <div class="row">
          <span class="title">${cue?.label ?? "Kein Song geladen"}</span>
          <span class="chip ${playbackTones[status.state]}"
            >${playbackLabels[status.state]}</span
          >
        </div>
        <cup-waveform
          .src=${cue?.url ?? ""}
          .position=${position}
          .playing=${playing && connected}
          .duration=${status.duration ?? 0}
          @seek=${this.onSeek}
        ></cup-waveform>
        <div class="row">
          <button
            aria-label="Abspielen"
            class="btn primary"
            ?disabled=${!connected || !cue || playing}
            @click=${this.play}
          >
            <span class="material-icon" aria-hidden="true">play_arrow</span>
            <span class="word">Abspielen</span>
          </button>
          <button
            aria-label="Pause"
            class="btn"
            ?disabled=${!connected || !playing}
            @click=${this.pause}
          >
            <span class="material-icon" aria-hidden="true">pause</span>
            <span class="word">Pause</span>
          </button>
          <button
            aria-label="Stopp"
            class="btn"
            ?disabled=${!connected || !cue}
            @click=${this.stop}
          >
            <span class="material-icon" aria-hidden="true">stop</span>
            <span class="word">Stopp</span>
          </button>
          <span class="spacer"></span>
          <label class="volume" title="Lautstärke des Players">
            <span class="material-icon" aria-hidden="true"
              >${volume > 0 ? "volume_up" : "volume_off"}</span
            >
            <input
              type="range"
              min="0"
              max="1"
              step="0.01"
              aria-label="Lautstärke"
              .value=${String(volume)}
              ?disabled=${!connected}
              @input=${this.onVolumeInput}
              @change=${this.onVolumeChange}
            />
            ${Math.round(volume * 100)} %
          </label>
        </div>
      </div>`;
    }
    const entry = hub?.queue.find((e) => e.id === this.playingHere?.id);
    const act = entry && this.acts.find((a) => a.id === entry.act_id);
    const file = act && entry && songFile(act, entry.original);
    if (!entry || !file || !this.playingHere) {
      return html`<div class="now">
        <span class="muted"
          >Hier im Browser läuft nichts. Ein Song startet mit ▶ oder
          „Nächster“.</span
        >
      </div>`;
    }
    return html`<div class="now">
      <span class="title">${entry.label}</span>
      ${keyed(
        `${this.playingHere.id}|${this.playingHere.start}`,
        html`<cup-waveform
          ><audio controls autoplay src=${songUrl(file)}></audio
        ></cup-waveform>`,
      )}
    </div>`;
  }

  private onSearch(e: Event) {
    this.search = (e.target as HTMLInputElement).value;
  }

  private onAdd(e: Event) {
    const id = (e.currentTarget as HTMLElement).dataset.id;
    if (id) {
      this.send({
        type: "queue_add",
        act_id: id,
        group_id: this.target || null,
      });
    }
  }

  private onTarget(e: Event) {
    this.target = (e.target as HTMLSelectElement).value;
  }

  private onNewGroup(e: Event) {
    this.newGroup = (e.target as HTMLInputElement).value;
  }

  private async show(to: schemas.AwardStep | null) {
    this.busy = true;
    await this.run("Nicht angezeigt", () =>
      unwrap(
        client.showAward({
          body: { from: this.awards?.screen ?? null, to },
          // A request lost on bad Wi-Fi must not keep the buttons locked.
          signal: AbortSignal.timeout(10_000),
        }),
      ),
    );
    this.busy = false;
    if (this.error) {
      this.unlock();
    }
  }

  private showNext() {
    void this.show(this.awards?.next ?? null);
  }

  private showNothing() {
    void this.show(null);
  }

  private showStep(e: Event) {
    const { group, entry } = (e.currentTarget as HTMLElement).dataset;
    void this.show({ group_id: group!, entry_id: entry ?? null });
  }

  private onPlace(e: Event) {
    const select = e.target as HTMLSelectElement;
    const entry_id = select.dataset.id!;
    const place = select.value ? Number(select.value) : null;
    void this.run("Platz nicht gespeichert", () =>
      unwrap(client.setAwardPlace({ body: { entry_id, place } })),
    ).then(() => this.requestUpdate());
  }

  private createGroups() {
    void this.run("Nicht übernommen", () => unwrap(client.createAwardGroups()));
  }

  private addGroup(e: Event) {
    e.preventDefault();
    const name = this.newGroup.trim();
    if (!name) {
      return;
    }
    void this.run("Gruppe nicht angelegt", async () => {
      await unwrap(client.saveAwardGroup({ body: { id: null, name } }));
      this.newGroup = "";
    });
  }

  private groupOf(e: Event) {
    const id = (e.currentTarget as HTMLElement).dataset.group;
    return this.awards?.groups.find((group) => group.id === id);
  }

  private moveGroup(e: Event) {
    const group = this.groupOf(e);
    const to = Number((e.currentTarget as HTMLElement).dataset.to);
    if (group) {
      void this.run("Gruppe nicht verschoben", () =>
        unwrap(client.moveAwardGroup({ body: { id: group.id, to } })),
      );
    }
  }

  private renameGroup(e: Event) {
    const group = this.groupOf(e);
    const name = group && prompt("Name der Gruppe", group.name)?.trim();
    if (group && name) {
      void this.run("Gruppe nicht umbenannt", () =>
        unwrap(client.saveAwardGroup({ body: { id: group.id, name } })),
      );
    }
  }

  private deleteGroup(e: Event) {
    const group = this.groupOf(e);
    if (group && confirm(`Gruppe „${group.name}“ mit ihren Plätzen löschen?`)) {
      void this.run("Gruppe nicht gelöscht", () =>
        unwrap(client.deleteAwardGroup({ body: { id: group.id } })),
      );
    }
  }

  private onPlay(e: Event) {
    const id = (e.currentTarget as HTMLElement).dataset.id;
    if (id) {
      this.playEntry(id);
    }
  }

  private playNext() {
    const next = nextFreeSong(this.hub?.queue ?? []);
    if (next) {
      this.playEntry(next.id);
    }
  }

  /** On the active player, or else in this browser from the start. */
  private playEntry(id: string) {
    if (this.activePlayer) {
      this.send({ type: "queue_play", id });
      return;
    }
    this.playingHere = { id, start: Date.now() };
    this.send({ type: "queue_played", id });
  }

  private onMove(e: Event) {
    const { id, to } = (e.currentTarget as HTMLElement).dataset;
    if (id && to) {
      this.send({ type: "queue_move", id, to: Number(to) });
    }
  }

  private onRemove(e: Event) {
    const id = (e.currentTarget as HTMLElement).dataset.id;
    const entry = this.awards?.queue.find((entry) => entry.id === id);
    if (
      entry &&
      (!entry.place ||
        confirm(`„${entry.label}“ mit dem eingetragenen Platz entfernen?`))
    ) {
      this.send({ type: "queue_remove", id: entry.id });
    }
  }

  private clear() {
    if (confirm("Alle freien Songs entfernen?")) {
      this.send({ type: "queue_clear" });
    }
  }

  private play() {
    this.send({ type: "play" });
  }

  private pause() {
    this.send({ type: "pause" });
  }

  private stop() {
    this.send({ type: "stop" });
  }

  private onSeek(e: CustomEvent<number>) {
    this.send({ type: "seek", position: e.detail });
  }

  private onVolumeInput(e: Event) {
    this.volumeDraft = Number((e.target as HTMLInputElement).value);
  }

  private onVolumeChange(e: Event) {
    const volume = Number((e.target as HTMLInputElement).value);
    this.volumeDraft = volume;
    this.send({ type: "volume", volume });
  }
}
