import { css, html, LitElement, nothing } from "lit";
import { customElement, state } from "lit/decorators.js";
import { repeat } from "lit/directives/repeat.js";
import { failureText, PollController, unwrap } from "../../api";
import { client, type schemas } from "../../apiClient";
import { kuerfotoStore } from "../../kuerfoto-store";
import {
  actPosition,
  entryTitle,
  type Live,
  liveState,
  phaseLabels,
  phaseTimer,
  phaseTones,
  scheduleOffset,
  type Timeplan,
} from "../../live";
import { adminStyles, touchStyles } from "../../styles/admin";
import { iconStyles, resetStyles } from "../../styles/base";
import {
  actMatchesSearch,
  actParticipantsLabel,
  formatDuration,
  formatTime,
  isFinalist,
} from "../../utils";
import "../elements/cup-act-participants.js";
import "../elements/cup-kuerfotos.js";
import "../elements/cup-photo-preview.js";
import "../elements/cup-timeplan.js";

type Act = schemas.Act;

const actTitle = (act: Act) => act.name || act.group_name || "Kür";

/**
 * The Fotograf's page, made for a phone: what is on now with the info board's
 * photo, and all acts to link Kürfotos to.
 */
@customElement("cup-view-admin-photographer")
export default class CupViewAdminPhotographer extends LitElement {
  static override styles = [
    resetStyles,
    iconStyles,
    adminStyles,
    touchStyles,
    css`
      /* Not on the host: the shell's reset takes its padding. */
      .page {
        max-width: 48rem;
        margin: 0 auto;
        padding: 0.5rem 0.75rem 2rem;
        font-size: 15px;
      }

      .tabs {
        display: flex;
        gap: 0.5rem;
      }

      .tabs .btn {
        flex: 1;
      }

      section {
        display: grid;
        grid-template-columns: minmax(0, 1fr);
        gap: 0.375rem;
        margin-top: 0.75rem;
      }

      h2,
      h3 {
        margin: 0;
      }

      .phase {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 0.25rem 0.5rem;
      }

      .time {
        font-size: 2rem;
        font-weight: 650;
        font-variant-numeric: tabular-nums;
      }

      .time small {
        font-size: 1rem;
        font-weight: 400;
      }

      input[type="search"].inline {
        width: 100%;
      }

      article {
        display: grid;
        grid-template-columns: minmax(0, 1fr);
        gap: 0.375rem;
        padding: 0.5rem 0;
        border-bottom: 1px solid var(--color-border);
      }

      cup-timeplan {
        border: 1px solid var(--color-border);
      }
    `,
  ];

  @state() private tab: "live" | "acts" = "live";
  @state() private timeplan?: Timeplan;
  @state() private acts: Act[] = [];
  @state() private now = Date.now();
  @state() private search = "";
  @state() private error = "";
  private actsLoadedAt = 0;

  timeplanPoll = new PollController(this, 2000, (signal) => this.load(signal));
  photosPoll = new PollController(this, 5000, (signal) =>
    kuerfotoStore.load(signal),
  );
  // Ticks the phase timer.
  clock = new PollController(this, 1000, () => {
    this.now = Date.now();
  });

  override connectedCallback() {
    super.connectedCallback?.();
    void this.timeplanPoll.runNow();
    void this.photosPoll.runNow();
  }

  private async load(signal: AbortSignal) {
    try {
      this.timeplan = await unwrap(client.predictTimeplan({ signal }));
      this.now = Date.now();
      // The riders: at the start, every half minute and for unseen acts.
      const live = liveState(this.timeplan, this.now);
      const unknown = [live.act?.id, live.next?.act.id].some(
        (id) => id && !this.acts.some((act) => act.id === id),
      );
      if (unknown || this.now - this.actsLoadedAt > 30_000) {
        this.acts = await unwrap(client.listActs({ signal }));
        this.actsLoadedAt = this.now;
      }
      this.error = "";
    } catch (error) {
      this.error = failureText("Abgleich gestört", error);
    }
  }

  override render() {
    return html`<div class="page">
      <div class="tabs" role="group" aria-label="Ansicht">
        ${this.renderTab("live", "Live")} ${this.renderTab("acts", "Küren")}
      </div>
      ${
        this.error
          ? html`<div class="error-banner" role="alert">${this.error}</div>`
          : nothing
      }
      ${this.tab === "live" ? this.renderLive() : this.renderActs()}
    </div>`;
  }

  private renderTab(tab: "live" | "acts", label: string) {
    return html`<button
      class="btn"
      aria-pressed=${this.tab === tab}
      data-tab=${tab}
      @click=${this.onTab}
    >
      ${label}
    </button>`;
  }

  private onTab(e: Event) {
    this.tab = (e.currentTarget as HTMLElement).dataset.tab as "live" | "acts";
  }

  private onSearch(e: Event) {
    this.search = (e.target as HTMLInputElement).value;
  }

  private renderLive() {
    if (!this.timeplan) {
      return html`<p class="muted">Lädt…</p>`;
    }
    const live = liveState(this.timeplan, this.now);
    const offset = scheduleOffset(this.timeplan.offset);
    return html`${this.renderCurrent(live, offset)}
      ${this.renderNext(live)}
      <section>
        <h2>Zeitplan</h2>
        <cup-timeplan
          dense
          include-active-act
          .timeplan=${this.timeplan}
          .acts=${this.acts}
        ></cup-timeplan>
      </section>`;
  }

  private renderCurrent(live: Live, offset: ReturnType<typeof scheduleOffset>) {
    const act = this.acts.find((a) => a.id === live.act?.id);
    const start = live.finalist ?? live.act;
    const position = live.acts && start ? actPosition(live.acts, start) : "";
    const title =
      live.pause?.label ??
      (live.block
        ? entryTitle(live.block)
        : live.phase === "before"
          ? "Wettbewerb noch nicht gestartet"
          : live.phase === "done"
            ? "Zeitplan beendet"
            : "Pause");
    return html`<section>
      <div class="phase">
        <span class="chip ${phaseTones[live.phase]}"
          >${phaseLabels[live.phase]}</span
        >
        <span class="chip ${offset.tone}">${offset.label} ${offset.value}</span>
        <span>${title}</span>
        <span class="muted">${position}</span>
      </div>
      ${
        live.act
          ? html`<h2>${act ? actTitle(act) : live.act.name || "Kür"}</h2>`
          : live.finalist
            ? html`<h2>${live.finalist.label}</h2>`
            : nothing
      }
      ${
        act
          ? html`<cup-act-participants
              layout="list"
              .act=${act}
            ></cup-act-participants>`
          : nothing
      }
      ${this.renderTime(live, !!act?.song_file)}
      <cup-photo-preview
        linkable
        .live=${live}
        .now=${this.now}
      ></cup-photo-preview>
      ${
        live.act
          ? html`<cup-kuerfotos
              act-id=${live.act.id}
              act-label=${act ? actParticipantsLabel(act) : ""}
            ></cup-kuerfotos>`
          : nothing
      }
    </section>`;
  }

  /** The time left of the current phase, or how far it ran over. */
  private renderTime(live: Live, hasSong: boolean) {
    const timer = phaseTimer(live, this.now, hasSong);
    if (!timer) {
      return nothing;
    }
    const { elapsed, planned, waiting } = timer;
    if (waiting) {
      return html`<div class="time"><small>wartet auf Musik</small></div>`;
    }
    if (!planned) {
      return html`<div class="time">
        <small>seit</small> ${formatDuration(elapsed)}
      </div>`;
    }
    const left = planned - elapsed;
    return left >= 0
      ? html`<div class="time"><small>noch</small> ${formatDuration(left)}</div>`
      : html`<div class="time text-bad">
          +${formatDuration(-left)} <small>länger als geplant</small>
        </div>`;
  }

  /** The next start: an act, or a final's slot, with its act once published. */
  private renderNext(live: Live) {
    const start = live.nextStart?.start;
    const finalist = start && isFinalist(start) ? start : undefined;
    // An open slot comes before `live.next`, which may be a later block's.
    const next = finalist && !finalist.act ? undefined : live.next;
    const act = this.acts.find((a) => a.id === next?.act.id);
    const entry = start ? undefined : live.nextEntry;
    const at =
      finalist?.predicted_start ??
      next?.act.predicted_start ??
      entry?.predicted_start;
    if (!at) {
      return nothing;
    }
    const about = finalist
      ? [finalist.final_description, next && finalist.label]
          .filter(Boolean)
          .join(" · ")
      : next?.act.category_description;
    const title = next
      ? act
        ? actTitle(act)
        : next.act.name || "Kür"
      : (finalist?.label ?? entryTitle(entry!));
    return html`<section>
      <span class="muted small"
        >Als Nächstes · ca. ${formatTime(at)}${about ? ` · ${about}` : nothing}</span
      >
      <h3>${title}</h3>
      ${
        act
          ? html`<cup-act-participants
              layout="list"
              .act=${act}
            ></cup-act-participants>`
          : nothing
      }
    </section>`;
  }

  private renderActs() {
    // `list_acts` returns them by category, in start order.
    const acts = this.acts.filter(
      (act) => !act.withdrawn && actMatchesSearch(act, this.search),
    );
    const categories = new Map<string, Act[]>();
    for (const act of acts) {
      const category = act.category ?? "Ohne Kategorie";
      categories.set(category, [...(categories.get(category) ?? []), act]);
    }
    return html`<section>
        <input
          class="inline"
          type="search"
          placeholder="Kür, FahrerIn oder Verein suchen"
          aria-label="Küren durchsuchen"
          .value=${this.search}
          @input=${this.onSearch}
        />
        ${acts.length ? nothing : html`<p class="muted">Keine Küren gefunden.</p>`}
      </section>
      ${repeat(
        categories,
        ([category]) => category,
        ([category, inCategory]) => html`<section>
          <h2>${category}</h2>
          ${repeat(
            inCategory,
            (act) => act.id,
            (act) => html`<article>
              <h3>${actTitle(act)}</h3>
              <cup-act-participants
                layout="list"
                .act=${act}
              ></cup-act-participants>
              <cup-kuerfotos
                act-id=${act.id}
                act-label=${actParticipantsLabel(act)}
              ></cup-kuerfotos>
            </article>`,
          )}
        </section>`,
      )}`;
  }
}
