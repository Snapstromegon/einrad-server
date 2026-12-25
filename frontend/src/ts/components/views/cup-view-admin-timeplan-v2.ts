import { Task, TaskStatus } from "@lit/task";
import { css, html, LitElement, nothing } from "lit";
import { customElement, query, state } from "lit/decorators.js";
import { repeat } from "lit/directives/repeat.js";
import {
  ApiError,
  errorMessage,
  failureText,
  PollController,
  unwrap,
} from "../../api";
import { client, type schemas } from "../../apiClient";
import { adminStyles } from "../../styles/admin";
import { iconStyles, resetStyles } from "../../styles/base";
import { disciplineStyles } from "../../styles/timeline";
import {
  type Axis,
  axis,
  type Clip,
  clips,
  type Discipline,
  disciplineNames,
  disciplineOf,
  inspected,
  levelNames,
  type Level,
  type Part,
  levelOf,
  levelZoom,
} from "../../timeline";
import { splitHeats, splitHeatsText } from "../../heats";
import {
  entryOf,
  type Intent,
  movable,
  plan,
  type Step,
} from "../../timeline-edit";
import {
  actClubNames,
  actParticipantsLabel,
  dayKey,
  formatDateTime,
  formatDay,
  formatDuration,
  formatTime,
} from "../../utils";
import "../elements/cup-timeline.js";
import "../elements/cup-timeline-form.js";
import "../elements/cup-timeline-inspector.js";
import type CupTimeline from "../elements/cup-timeline.js";
import type CupTimelineForm from "../elements/cup-timeline-form.js";
import type {
  Performer,
  TimelineSelect,
} from "../elements/cup-timeline-block.js";

interface Data {
  flow: schemas.TimeplanFlow;
  discipline: Parameters<typeof clips>[1];
  /** Delay in seconds. */
  delay: number;
  performers: Map<string, Performer>;
  entries: schemas.TimeplanListEntry[];
  categories: schemas.Category[];
  finals: schemas.Final[];
}

/** Sends the command of an edit. Returns whether it changed something. */
const send = async ({ command, body }: Step) => {
  const { changed } = await unwrap(client[command]({ body: body as never }));
  return changed;
};

const LEVELS = Object.keys(levelNames) as Level[];
const DISCIPLINES = ["male", "female", "pair", "group"] as const;
const phone = window.matchMedia("(max-width: 700px)");

/** The timeplan as a timeline ("Zeitplan V2"), next to the Zeitplan table. */
@customElement("cup-view-admin-timeplan-v2")
export default class CupViewAdminTimeplanV2 extends LitElement {
  static override styles = [
    resetStyles,
    iconStyles,
    adminStyles,
    disciplineStyles,
    css`
      :host {
        height: 100%;
      }

      .page {
        display: flex;
        flex-direction: column;
        gap: 0.5rem;
        height: 100%;
        padding: 0.5rem 0.75rem;
      }

      .toolbar h1 {
        margin: 0 0.5rem 0 0;
      }

      .seg {
        display: inline-flex;
        flex-wrap: wrap;
        gap: 2px;
      }

      .legend {
        display: flex;
        flex-wrap: wrap;
        gap: 0.25rem 0.75rem;
        color: var(--color-text-muted);
      }

      .legend span {
        display: inline-flex;
        align-items: center;
        gap: 0.25rem;
      }

      .legend i {
        width: 1rem;
        height: 0.75rem;
        border-radius: 3px;
        background: var(--c);
      }

      .legend i.warm {
        background: var(--hatch);
        border: 1px solid var(--c);
      }

      .legend i.judge {
        background: var(--mid);
      }

      .main {
        flex: 1;
        min-height: 0;
        display: flex;
        gap: 0.5rem;
      }

      cup-timeline {
        flex: 1;
        min-width: 0;
      }

      /* A horizontal timeline has one row: no need for the whole height. */
      cup-timeline:not([vertical]) {
        max-height: 26rem;
      }

      cup-timeline-inspector {
        width: 20rem;
        flex: none;
      }

      @media (max-width: 900px) {
        cup-timeline-inspector {
          position: fixed;
          inset: auto 0 0 0;
          width: auto;
          max-height: 60dvh;
          z-index: 20;
          box-shadow: 0 -4px 24px var(--color-shadow);
        }
      }

      /* The shell doesn't scroll, so the view does: the timeline keeps a
         height and its end stays reachable. */
      @media (max-width: 700px), (max-height: 500px) {
        :host {
          overflow: auto;
        }

        .page {
          height: auto;
        }

        .main {
          flex: none;
          height: 75dvh;
        }

        .btn {
          min-height: 40px;
        }
      }
    `,
  ];

  @state() private vertical = phone.matches;
  @state() private now = Date.now();
  @state() private zoom = 0;
  @state() private selected?: TimelineSelect;
  /** The form for a new entry is open; it goes behind entry `after`. */
  @state() private adding?: { after: number | null };
  /** The clips as they were when a drag began: nothing moves under it. */
  @state() private held?: Clip[];
  @state() private problem = "";

  @state() private busy = false;
  /** A change made here can be taken back. */
  @state() private undoable = false;

  @query("cup-timeline") private timeline?: CupTimeline;
  @query("cup-timeline-form") private form?: CupTimelineForm;

  private last?: Data;
  private placed = false;

  private data = new Task(this, {
    args: () => [],
    task: async (_args, { signal }): Promise<Data> => {
      const [flow, entries, categories, finals, acts] = await Promise.all([
        unwrap(client.timeplanFlow({ signal })),
        unwrap(client.listTimeplan({ signal })),
        unwrap(client.listCategories({ signal })),
        unwrap(client.listFinals({ signal })),
        unwrap(client.listActs({ signal })),
      ]);
      const byCategory = new Map(categories.map((c) => [c.id, c]));
      const byFinal = new Map(finals.map((f) => [f.id, f]));
      const discipline = (
        categoryId: string | null | undefined,
        finalId: string | null | undefined,
      ): Discipline =>
        disciplineOf(
          finalId ? byFinal.get(finalId) : byCategory.get(categoryId ?? ""),
        );
      this.last = {
        flow,
        entries,
        categories,
        finals,
        discipline,
        delay: flow.delay_seconds,
        performers: new Map(
          acts.map((act) => [
            act.id,
            {
              riders: actParticipantsLabel(act),
              club: actClubNames(act).join(", "),
              category: act.category ?? "",
              video: act.act_format === "video",
            },
          ]),
        ),
      };
      return this.last;
    },
  });

  poll = new PollController(this, 20_000, () =>
    this.busy || this.held ? undefined : this.data.run(),
  );

  /** The now line and what overruns move between the polls. */
  clock = new PollController(this, 5000, () => {
    this.now = Date.now();
  });

  /** The clips of the loaded timeplan as of now. */
  private get clips(): Clip[] {
    if (this.held) {
      return this.held;
    }
    const data = this.current;
    return data ? clips(data.flow, data.discipline, this.now) : [];
  }

  private get current() {
    return this.data.value ?? this.last;
  }

  private axisOf(list: Clip[]): Axis {
    return axis(list, (time) => dayKey(new Date(time)), this.now);
  }

  /** The day shown in the middle, or today, or the first. */
  private day(on: Axis) {
    const time = this.timeline?.centre || this.now;
    return on.days.findLast((day) => time >= day.start) ?? on.days[0];
  }

  /** The first view: phones see the acts, desktops a whole day, around now. */
  override async updated() {
    const timeline = this.timeline;
    if (this.placed || !timeline) {
      return;
    }
    this.placed = true;
    await timeline.updateComplete;
    requestAnimationFrame(() => this.setLevel(this.vertical ? "acts" : "day"));
  }

  private setLevel(level: Level) {
    const timeline = this.timeline;
    if (!timeline || !this.current) {
      return;
    }
    const on = this.axisOf(this.clips);
    const today = on.days.find(
      (day) => this.now >= day.start && this.now <= day.end,
    );
    const day = today && !this.zoom ? today : this.day(on);
    if (!day) {
      return;
    }
    if (level === "event") {
      timeline.zoomTo(timeline.fit(on.length), 0);
    } else if (level === "day") {
      timeline.zoomTo(timeline.fit((day.end - day.start) / 60_000), 0);
      timeline.scrollToTime(day.start);
    } else {
      // Zooming in from an overview goes to what runs now.
      const overview =
        timeline.pixelsPerMinute < levelZoom("categories", this.vertical) * 0.7;
      const centre = overview ? undefined : timeline.centre;
      timeline.zoomTo(levelZoom(level, this.vertical));
      if (centre) {
        timeline.scrollToTime(centre, 0.5);
      } else {
        timeline.scrollToTime(today ? this.now : day.start, today ? 0.25 : 0);
      }
    }
  }

  private onLevel(e: Event) {
    this.setLevel((e.currentTarget as HTMLElement).dataset.level as Level);
  }

  private onZoomIn() {
    this.timeline?.zoomTo(this.zoom * 1.4);
  }

  private onZoomOut() {
    this.timeline?.zoomTo(this.zoom / 1.4);
  }

  private onZoomed(e: CustomEvent<number>) {
    this.zoom = e.detail;
  }

  private onNow() {
    this.now = Date.now();
    this.timeline?.scrollToTime(this.now, 0.3);
  }

  private onDay(e: Event) {
    const key = (e.currentTarget as HTMLElement).dataset.day;
    const day = this.axisOf(this.clips).days.find((d) => d.key === key);
    if (day) {
      this.timeline?.scrollToTime(day.start);
    }
  }

  private onOrientation() {
    this.vertical = !this.vertical;
    this.zoom = 0;
    this.placed = false;
  }

  private onSelect(e: CustomEvent<TimelineSelect>) {
    this.adding = undefined;
    this.selected = e.detail;
  }

  private onDrag(e: CustomEvent<boolean>) {
    this.held = e.detail ? this.clips : undefined;
  }

  /** Behind the last entry that starts by then, else behind the first. */
  private openAdd(time: number) {
    const entries = this.clips.filter((c) => c.start <= time);
    const clip = entries.at(-1) ?? this.clips[0];
    this.selected = undefined;
    this.adding = { after: clip ? entryOf(clip) : null };
  }

  private onAddAt(e: CustomEvent<number>) {
    this.openAdd(e.detail);
  }

  /** Keyboard users go straight into the form, past every clip. */
  private async onAddButton() {
    const clip = this.clips.find((c) => c.key === this.selected?.clip);
    this.selected = undefined;
    this.adding = { after: clip ? entryOf(clip) : null };
    await this.updateComplete;
    await this.form?.updateComplete;
    this.form?.focus();
  }

  /**
   * Applies an edit to the timeplan as it is now, not as shown: someone else
   * may have changed it. Whatever happens, the view reloads afterwards.
   */
  private async onIntent(e: CustomEvent<Intent>) {
    if (this.busy) {
      return;
    }
    this.busy = true;
    this.problem = "";
    const intent = e.detail;
    let next: TimelineSelect | undefined;
    let saved = false;
    try {
      const [entries, prediction] = await Promise.all([
        unwrap(client.listTimeplan()),
        unwrap(client.predictTimeplan()),
      ]);
      const planned = plan(intent, { entries, items: prediction.items });
      if ("refusal" in planned) {
        this.problem = planned.refusal;
        return;
      }
      if (planned.step && (await send(planned.step))) {
        this.undoable = true;
      }
      if (intent.type === "add") {
        this.adding = undefined;
      }
      saved = ["edit", "warmup", "edit-break"].includes(intent.type);
      if (intent.type === "move-slot") {
        next = { clip: `block:${intent.to}`, part: intent.slot };
      }
    } catch (error) {
      this.problem = failureText("Speichern fehlgeschlagen", error);
    } finally {
      await this.data.run();
      // Only now is it there to select.
      this.selected = next ?? this.selected;
      this.busy = false;
      if (saved) {
        this.form?.saved();
      }
    }
  }

  private async onUndo() {
    if (this.busy) {
      return;
    }
    this.busy = true;
    this.problem = "";
    try {
      await unwrap(client.undoTimeplanChange());
      this.undoable = false;
    } catch (error) {
      // Refused, or never arrived: then it can be tried again.
      if (error instanceof ApiError && error.fromServer) {
        this.undoable = false;
      }
      this.problem = failureText("Rückgängig fehlgeschlagen", error);
    } finally {
      await this.data.run();
      this.busy = false;
    }
  }

  /** Closes the details and puts the focus back on what opened them. */
  private onClose() {
    const selected = this.selected;
    this.selected = undefined;
    this.adding = undefined;
    if (selected) {
      this.timeline?.focusStop(selected.clip, selected.part);
    }
  }

  private onKeyDown(e: KeyboardEvent) {
    if (e.key === "Escape" && (this.selected || this.adding)) {
      this.onClose();
    }
  }

  private dismiss() {
    this.problem = "";
  }

  private reload() {
    this.data.run();
  }

  /** Today's warning: the Vorlaufklassen whose categories run on two days. */
  private renderSplitHeats(data: Data) {
    const split = splitHeats(
      data.categories,
      movable(data.entries, data.flow.blocks).map((e) => ({
        category: e.category,
        start:
          data.flow.blocks.find((b) => b.id === e.id)?.planned_start ??
          e.earliest_start_time,
      })),
    );
    if (!split.length) {
      return nothing;
    }
    const { label, title } = splitHeatsText(split);
    return html`<span class="chip warn" title=${title}
      >${split.length} ${label}</span
    >`;
  }

  private renderToolbar(data: Data, list: Clip[], on: Axis) {
    const running = list.some((clip) => clip.status === "running");
    const whole = on.days.length > 1;
    const level = levelOf(
      this.zoom,
      this.vertical,
      whole && this.zoom <= (this.timeline?.fit(on.length) ?? 0) * 1.1,
    );
    const day = this.day(on);
    const delay = formatDuration(Math.abs(data.delay));
    return html`<div class="toolbar">
      <h1>Zeitplan V2</h1>
      ${
        running
          ? html`<span class="chip ${data.delay <= 0 ? "ok" : data.delay <= 900 ? "warn" : "bad"}"
              >${data.delay > 0 ? "Verzug" : "Vorsprung"} ${delay}</span
            >`
          : nothing
      }
      <span class="chip">${formatTime(new Date(this.now))} Uhr</span>
      ${this.renderSplitHeats(data)}
      ${
        whole
          ? html`<span class="seg" role="group" aria-label="Tag">
              ${repeat(
                on.days,
                (d) => d.key,
                (d) =>
                  html`<button class="btn small" data-day=${d.key} aria-pressed=${d === day} @click=${this.onDay}>
                    ${formatDay(new Date(d.start))}
                  </button>`,
              )}
            </span>`
          : nothing
      }
      <span class="seg" role="group" aria-label="Zoomstufe">
        ${repeat(
          LEVELS,
          (key) => key,
          (key) =>
            html`<button
              class="btn small"
              data-level=${key}
              aria-pressed=${level === key}
              @click=${this.onLevel}
            >
              ${levelNames[key]}
            </button>`,
        )}
      </span>
      <span class="seg">
        <button class="btn small" title="Kleiner (Strg + Mausrad)" aria-label="Kleiner" @click=${this.onZoomOut}>
          <span class="material-icon">zoom_out</span>
        </button>
        <button class="btn small" title="Größer (Strg + Mausrad)" aria-label="Größer" @click=${this.onZoomIn}>
          <span class="material-icon">zoom_in</span>
        </button>
      </span>
      <button class="btn small" @click=${this.onAddButton}>Hinzufügen</button>
      ${this.renderUndo()}
      <button class="btn small" @click=${this.onNow}>Zu jetzt</button>
      <button class="btn small" aria-pressed=${this.vertical} @click=${this.onOrientation}>
        Vertikal
      </button>
      <span class="spacer"></span>
      <span class="legend">
        ${repeat(
          DISCIPLINES,
          (d) => d,
          (d) => html`<span data-d=${d}><i></i>${disciplineNames[d]}</span>`,
        )}
        <span data-d="none"><i class="warm"></i>Einfahren</span>
        <span data-d="none"><i></i>Kür</span>
        <span data-d="none"><i class="judge"></i>Wertung</span>
      </span>
    </div>`;
  }

  private renderUndo() {
    return this.undoable
      ? html`<button class="btn small" ?disabled=${this.busy} @click=${this.onUndo}>
          Rückgängig
        </button>`
      : nothing;
  }

  private renderTimeline(data: Data, list: Clip[]) {
    if (!list.length) {
      return html`<p class="empty">Der Zeitplan ist noch leer.</p>
        ${this.renderUndo()}
        <cup-timeline-inspector @close=${this.onClose}>
          ${this.renderProblem()} ${this.renderForm(data, list)}
        </cup-timeline-inspector>`;
    }
    const on = this.axisOf(list);
    const panel = inspected(list, this.selected, !!this.adding);
    return html`${this.renderToolbar(data, list, on)}
      <div class="main">
        <cup-timeline
          ?vertical=${this.vertical}
          .clips=${list}
          .axis=${on}
          .performers=${data.performers}
          .now=${this.now}
          .selected=${this.selected}
          ?editable=${!this.busy}
          @timeline-intent=${this.onIntent}
          @timeline-add=${this.onAddAt}
          @timeline-drag=${this.onDrag}
          @timeline-zoomed=${this.onZoomed}
          @timeline-select=${this.onSelect}
        ></cup-timeline>
        ${
          panel
            ? html`<cup-timeline-inspector
                .clip=${panel.clip}
                .piece=${panel.piece}
                .performers=${data.performers}
                @close=${this.onClose}
              >
                ${this.renderProblem()}
                ${this.renderForm(data, list, panel.clip, panel.piece)}
              </cup-timeline-inspector>`
            : nothing
        }
      </div>`;
  }

  private renderProblem() {
    return this.problem
      ? html`<div class="error-banner" role="alert">
          <span>${this.problem}</span>
          <button class="btn small" @click=${this.dismiss}>OK</button>
        </div>`
      : nothing;
  }

  private renderForm(data: Data, list: Clip[], clip?: Clip, piece?: Part) {
    const order = movable(data.entries, data.flow.blocks).map((e) => e.id);
    const id = clip ? entryOf(clip) : 0;
    // With day and time: several entries may have the same title.
    const titles = new Map(
      list.map((c) => [
        entryOf(c),
        `${c.title} (${formatDateTime(new Date(c.start))})`,
      ]),
    );
    const after = this.adding?.after;
    return html`<cup-timeline-form
      ?busy=${this.busy}
      .clip=${clip}
      .piece=${piece}
      .entry=${data.entries.find((e) => e.id === id)}
      .order=${order}
      .behind=${this.adding?.after ?? null}
      .titles=${titles}
      place=${after ? `Hinter ${titles.get(after)}` : "Am Ende"}
      .blocks=${list.filter(
        (c) => c.kind === "block" && c.status !== "ended" && c !== clip,
      )}
      .categories=${data.categories}
      .finals=${data.finals}
      @timeline-intent=${this.onIntent}
    ></cup-timeline-form>`;
  }

  override render() {
    const data = this.current;
    const list = this.clips;
    const failed = this.data.status === TaskStatus.ERROR;
    return html`<div class="page" @keydown=${this.onKeyDown}>
      ${
        failed
          ? html`<div class="error-banner" role="alert">
              <span
                >${data ? "Neu laden fehlgeschlagen" : "Zeitplan konnte nicht geladen werden"}:
                ${errorMessage(this.data.error)}${data ? " – angezeigt wird der letzte Stand." : ""}</span
              >
              <button class="btn small" @click=${this.reload}>Erneut laden</button>
            </div>`
          : nothing
      }
      ${this.busy ? html`<p class="muted" role="status">Speichert …</p>` : nothing}
      ${
        data && inspected(list, this.selected, !!this.adding)
          ? nothing
          : this.renderProblem()
      }
      ${data ? this.renderTimeline(data, list) : failed ? nothing : html`<p class="empty">Lade Zeitplan …</p>`}
    </div>`;
  }
}
