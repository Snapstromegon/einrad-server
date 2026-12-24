import { consume } from "@lit/context";
import { Task, TaskStatus } from "@lit/task";
import { css, html, LitElement, nothing } from "lit";
import { customElement, query, state } from "lit/decorators.js";
import { classMap } from "lit/directives/class-map.js";
import { repeat } from "lit/directives/repeat.js";
import { errorMessage, unwrap } from "../../api";
import { LivePoll } from "../../live-socket";
import { client, type schemas } from "../../apiClient";
import { heatsOnSeveralDays, skippedWithoutPlannedFinal } from "../../heats";
import {
  SYSTEM_STATUS_CHANGED,
  type SystemStatus,
  systemStatusContext,
} from "../../contexts/systemStatus";
import { type User, userContext } from "../../contexts/user";
import { can } from "../../roles";
import { songDurationChip } from "../../song-duration-chip";
import { adminStyles } from "../../styles/admin";
import { iconStyles, resetStyles } from "../../styles/base";
import {
  type ActsEntry,
  actClubNames,
  actParticipantsLabel,
  blockOf,
  blockStarts,
  startCountLabel,
  dayKey,
  formatDateTime,
  formatDay,
  formatDuration,
  formatTime,
  parseDuration,
  slotItem,
  slotKey,
  slotStart,
  startName,
  INTERNAL_ENTRY_TITLE,
  RERUN_LABEL,
} from "../../utils";
import { DEFAULT_BREAK_STATE, DEFAULT_ENTRY_STATE } from "../../info-board";

type Act = schemas.Act;
type Category = schemas.Category;
type Final = schemas.Final;
type Heat = schemas.Heat;
type Entry = schemas.TimeplanListEntry;
type TimeplanItem = schemas.TimeplanItem;
type TimeplanSlot = schemas.TimeplanSlot;
type TimeplanFinalist = schemas.TimeplanFinalist;
type SlotInput = schemas.BlockSlotInput;

/** The select value for a start block without a category, e.g. "Nachstarter". */
const BLOCK = "__block__";

/** Select values for a final's block: this prefix and the final's id. */
const FINAL_PREFIX = "__final__:";

/** The final a draft's select value plans, if any. */
const draftFinal = (value: string) =>
  value.startsWith(FINAL_PREFIX) ? value.slice(FINAL_PREFIX.length) : null;

/** The number of reserved slots of a final. */
const finalSlotCount = (final: Final | undefined) =>
  final?.slot_groups.reduce((sum, group) => sum + group.count, 0) ?? 0;

/** The row being edited, with the values as typed. */
interface EntryDraft {
  /** `datetime-local` value in local time, "" for none. */
  earliest: string;
  /**
   * Category name, `BLOCK` for a start block without a category,
   * `FINAL_PREFIX` + id for a final's block, "" for a custom entry (break,
   * award ceremony, …).
   */
  category: string;
  label: string;
  /** Custom entries only: "m:ss" or plain seconds. */
  duration: string;
  /** Custom entries only: the info board state, by id. */
  state: string;
  /** Custom entries only: an internal timeplan entry, for the orga team. */
  internal: boolean;
}

interface Editing {
  /** The edited entry, `null` for a new one. */
  original: Entry | null;
  /** New entries: insert after this entry; `null` at the end. */
  afterId: number | null;
  draft: EntryDraft;
  /** Whether the earliest start was touched; otherwise it is kept as it is. */
  earliestChanged: boolean;
}

/** A break of a start block being added or edited. */
interface BreakDraft {
  blockId: number;
  /** The edited break, `null` for a new one. */
  id: number | null;
  /** New breaks: where they go in the block. */
  index: number;
  label: string;
  /** "m:ss" or plain seconds. */
  duration: string;
  /** The info board state, by id. */
  state: string;
}

interface WarmupEdit {
  entryId: number;
  value: string;
}

/** A slot being dragged. */
interface Dragging {
  blockId: number;
  index: number;
}

/** A rerun (Wiederholung) being scheduled, in the dialog. */
interface RerunDraft {
  start: schemas.RerunStart;
  /** Whose start it is, for the dialog. */
  who: string;
  targetId: number;
}

interface Data {
  /** The entries that show. */
  entries: Entry[];
  /** Emptied blocks that show as part of another one, under both names. */
  merged: Entry[];
  categories: Map<string, Category>;
  finals: Map<string, Final>;
  heats: Heat[];
  states: schemas.InfoBoardStateListEntry[];
  acts: Map<string, Act>;
  actCounts: Map<string, number>;
  /** Acts no category matches; no block ever calls them. */
  uncategorized: number;
  /** The prediction per entry id, if it is available. */
  predictions: Map<number, TimeplanItem>;
  /** Delay of the running timeplan in seconds, if predicted. */
  offset: number | null;
  /** Why there is no prediction, "" if there is one. */
  predictionError: string;
}

const statusChips = {
  planned: { label: "geplant", tone: "muted" },
  started: { label: "läuft", tone: "info" },
  ended: { label: "beendet", tone: "ok" },
} as const;

const entryStatus = (entry: Entry) =>
  entry.ended_at ? "ended" : entry.started_at ? "started" : "planned";

/** A date-time as the value of a `datetime-local` input, in local time. */
const toLocalInput = (value: string | null | undefined) => {
  const date = value ? new Date(value) : null;
  if (!date || Number.isNaN(date.getTime())) {
    return "";
  }
  const pad = (n: number) => String(n).padStart(2, "0");
  return (
    `${date.getFullYear()}-${pad(date.getMonth() + 1)}-` +
    `${pad(date.getDate())}T${pad(date.getHours())}:${pad(date.getMinutes())}`
  );
};

/**
 * The value of a `datetime-local` input (local time) for the backend, as
 * RFC 3339 in UTC; `null` if empty or invalid. The backend stores the string
 * as it is, so it must not be built by appending to the input's value.
 */
const toServerTime = (value: string) => {
  const date = value ? new Date(value) : null;
  return date && !Number.isNaN(date.getTime()) ? date.toISOString() : null;
};

/** The backend's (English) reasons why there is no prediction, in German. */
const predictionErrorMessage = (message: string) => {
  if (message.includes("Earliest start time is not set")) {
    return "Der erste Eintrag braucht eine früheste Startzeit.";
  }
  if (message.includes("No first entry")) {
    return "";
  }
  if (message.includes("Invalid timeplan entry")) {
    return "Ein Eintrag ist unvollständig: eigene Einträge brauchen Bezeichnung und Dauer.";
  }
  return message;
};

/** A slot as `set_block_order` takes it back. */
const slotInput = (slot: TimeplanSlot): SlotInput => {
  if ("Break" in slot) {
    return {
      Break: {
        id: slot.Break.id,
        label: slot.Break.label,
        duration_seconds: slot.Break.duration_seconds,
      },
    };
  }
  const rerun = slotStart(slot)?.rerun;
  if (rerun) {
    return { Rerun: { id: rerun } };
  }
  return "Act" in slot
    ? { Act: { act_id: slot.Act.id } }
    : {
        Finalist: {
          heat_id: slot.Finalist.heat_id,
          number: slot.Finalist.number,
        },
      };
};

/** The started and ended slots: they come first and stay where they are. */
const lockedCount = (block: ActsEntry) => {
  const index = block.slots.findIndex(
    (slot) => slotItem(slot).status === "Planned",
  );
  return index === -1 ? block.slots.length : index;
};

/**
 * The prediction starts at the first entry's earliest start. When `next`
 * becomes the first entry (moving or deleting the current first one) and has
 * no earliest start, it takes over the current first entry's; `null` if
 * nothing has to be carried over.
 */
const carryOver = (entries: Entry[], next: Entry | undefined) => {
  const start = entries[0]?.earliest_start_time;
  return next && next !== entries[0] && start && !next.earliest_start_time
    ? { entry: next, start }
    : null;
};

/** Sets the carried-over earliest start (see `carryOver`). */
const applyCarryOver = async (carry: ReturnType<typeof carryOver>) => {
  if (!carry) {
    return;
  }
  const { entry, start } = carry;
  // edit_timeplan_entry overwrites every field: send the others back as the
  // server returned them.
  await unwrap(
    client.editTimeplanEntry({
      body: {
        id: entry.id,
        earliest_start_time: start,
        category_id: entry.category_id ?? null,
        final_id: entry.final_id ?? null,
        label: entry.label ?? null,
        duration_seconds: entry.duration_seconds ?? null,
        kind: entry.kind,
        einfahrzeit_seconds: entry.einfahrzeit_seconds ?? null,
        // Omitted, the info board state stays.
        internal: entry.internal,
      },
    }),
  );
};

@customElement("cup-view-admin-timeplan")
export default class CupViewAdminTimeplan extends LitElement {
  static override styles = [
    resetStyles,
    iconStyles,
    adminStyles,
    css`
      .toolbar h1 {
        margin: 0 0.5rem 0 0;
      }

      .combine-controls {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 0.5rem;
        margin: 0.5rem 0;
      }

      .combine-controls label {
        display: flex;
        align-items: center;
        gap: 0.25rem;
      }

      .combine-controls select {
        max-width: 18rem;
      }

      input.dur {
        width: 4.5em;
      }

      input.label {
        width: 14em;
      }

      label.flag {
        display: inline-flex;
        align-items: center;
        gap: 0.25em;
        white-space: nowrap;
      }

      .entry-edit {
        display: flex;
        flex-wrap: wrap;
        gap: 0.25rem;
      }

      tr.editing > td {
        background: var(--color-primary-soft);
      }

      /* Day headings of events over several days. */
      tr.day-row > td {
        background: var(--color-surface-2);
        font-weight: 700;
      }

      button.toggle {
        display: inline-flex;
        align-items: center;
        gap: 0.125rem;
        border: none;
        background: none;
        padding: 0;
        font: inherit;
        color: inherit;
        cursor: pointer;
      }

      tr.drop-into > td {
        box-shadow: inset 0 0 0 2px var(--color-primary-strong);
      }

      .dense tbody tr.slots-row > td {
        background: var(--color-surface-2);
        padding: 0.25rem 0.5rem 0.5rem 2.5rem;
      }

      .slots-head {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 0.5rem;
        margin-bottom: 0.25rem;
      }

      ol.slots {
        list-style: none;
        margin: 0;
        padding: 0;
        display: grid;
        gap: 2px;
      }

      ol.slots > li {
        display: grid;
        grid-template-columns: 1.25rem 3.25rem minmax(3.5rem, auto) 1fr auto;
        align-items: center;
        gap: 0.5rem;
        padding: 0.125rem 0.25rem;
        background: var(--color-surface);
        border: 1px solid var(--color-border);
        border-radius: 0.25rem;
      }

      ol.slots > li[draggable="true"] {
        cursor: grab;
      }

      ol.slots > li.break {
        background: var(--color-primary-soft);
      }

      ol.slots > li.locked {
        color: var(--color-text-muted);
      }

      ol.slots > li.current {
        border-color: var(--color-primary-strong);
        box-shadow: inset 3px 0 0 var(--color-primary-strong);
      }

      ol.slots > li.dragging {
        opacity: 0.4;
      }

      ol.slots > li.drop-before {
        box-shadow: 0 -3px 0 var(--color-primary-strong);
      }

      ol.slots > li.end-zone {
        display: block;
        border-style: dashed;
        text-align: center;
        color: var(--color-text-muted);
      }

      ol.slots > li.empty-hint {
        display: block;
        color: var(--color-text-muted);
        background: none;
        border-style: dashed;
      }

      ol.slots > li.break-edit {
        display: flex;
        flex-wrap: wrap;
        gap: 0.25rem;
        background: var(--color-primary-soft);
      }

      ol.slots > li.warmup {
        grid-template-columns: 1.25rem minmax(0, 1fr) auto;
        background: var(--color-primary-soft);
      }

      .warmup-actions {
        display: flex;
        align-items: center;
        gap: 0.125rem;
      }

      dialog.rerun {
        margin: auto;
        padding: 1rem;
        max-width: min(30rem, 90vw);
        border: 1px solid var(--color-border);
        border-radius: 0.5rem;
        background: var(--color-surface);
        color: var(--color-text);
      }

      dialog.rerun label {
        display: flex;
        flex-direction: column;
        gap: 0.25rem;
        margin: 1rem 0;
      }

      dialog.rerun .buttons {
        display: flex;
        justify-content: flex-end;
        gap: 0.5rem;
      }

      .slot-who {
        min-width: 0;
        overflow: hidden;
        text-overflow: ellipsis;
        white-space: nowrap;
      }

      .slot-actions {
        display: flex;
        align-items: center;
        gap: 0.125rem;
      }

      .slot-actions select {
        max-width: 9rem;
      }

      .chip.foreign {
        background: var(--color-warning-soft);
        color: var(--color-warning-strong);
      }
    `,
  ];

  @consume({ context: systemStatusContext, subscribe: true })
  systemStatus: SystemStatus | null = null;

  @consume({ context: userContext, subscribe: true })
  user: User | null = null;

  @state() private editing: Editing | null = null;
  @state() private breakDraft: BreakDraft | null = null;
  @state() private rerunDraft: RerunDraft | null = null;
  @state() private busy = false;
  @state() private error = "";
  /** The failed reload whose banner was closed. */
  @state() private dismissedError: unknown;
  /** The start blocks whose slots are shown, by entry id. */
  @state() private expanded = new Set<number>();
  @state() private dragging: Dragging | null = null;
  /** The two start blocks to combine, by entry id. */
  @state() private combineFirst: number | null = null;
  @state() private combineSecond: number | null = null;
  @state() private warmupEdit: WarmupEdit | null = null;
  /** Where a dragged slot would go: before `index` of the block. */
  @state() private dropTarget: { blockId: number; index: number } | null = null;

  @query("tr.editing input[data-field=earliest]")
  private editEarliestInput?: HTMLInputElement | null;

  @query("dialog.rerun") private rerunDialog?: HTMLDialogElement;

  @query("li.break-edit input[data-field=label]")
  private breakLabelInput?: HTMLInputElement | null;

  /** The last loaded data: a failed reload keeps showing it. */
  private last?: Data;

  private data = new Task(this, {
    args: () => [],
    // The next run aborts a hanging one through `signal`, e.g. the next poll
    // after the PollController gave up on it.
    task: async (_args, { signal }): Promise<Data> => {
      const [entries, categories, finals, heats, states, acts, prediction] =
        await Promise.all([
          unwrap(client.listTimeplan({ signal })),
          unwrap(client.listCategories({ signal })),
          unwrap(client.listFinals({ signal })),
          unwrap(client.listHeats({ signal })),
          unwrap(client.listInfoBoardStates({ signal })),
          unwrap(client.listActs({ signal })),
          // The prediction fails while the timeplan is incomplete; the list
          // is still shown then.
          unwrap(client.predictTimeplan({ signal })).then(
            (timeplan) => ({ timeplan, error: "" }),
            (error: unknown) => ({
              timeplan: null,
              error: predictionErrorMessage(errorMessage(error)),
            }),
          ),
        ]);
      const allActs = acts;
      const actCounts = new Map<string, number>();
      let uncategorized = 0;
      for (const act of allActs) {
        if (act.category) {
          actCounts.set(act.category, (actCounts.get(act.category) ?? 0) + 1);
        } else if (!act.withdrawn) {
          uncategorized++;
        }
      }
      const { timeplan, error: predictionError } = prediction;
      const predictions = new Map(
        timeplan?.items.map((item) => [item.id, item]),
      );
      const isMerged = (e: Entry) =>
        typeof blockOf(predictions.get(e.id))?.merged_into === "number";
      this.last = {
        entries: entries.filter((e) => !isMerged(e)),
        merged: entries.filter(isMerged),
        categories: new Map(categories.map((c) => [c.name, c])),
        finals: new Map(finals.map((f) => [f.id, f])),
        heats,
        states,
        acts: new Map(allActs.map((act) => [act.id, act])),
        actCounts,
        uncategorized,
        predictions,
        offset: timeplan?.offset ?? null,
        predictionError,
      };
      return this.last;
    },
  });

  // Started/ended entries and the predicted times change during the event.
  // Not while something is edited or dragged, so nothing changes under it.
  poll = new LivePoll(
    this,
    () => ["startlist", "timeplan"],
    async () => {
      if (
        this.busy ||
        this.editing ||
        this.warmupEdit ||
        this.breakDraft ||
        this.dragging
      ) {
        return false;
      }
      await this.data.run();
      return this.data.status !== TaskStatus.ERROR;
    },
    20000,
  );

  /**
   * What an entry is called; a block that others are merged into has the names
   * of all of them ("EWU13 + EMU13").
   */
  private entryName(entry: Entry) {
    return (
      blockOf(this.current?.predictions.get(entry.id))?.name ||
      entry.label ||
      entry.category ||
      entry.final_name ||
      ""
    );
  }

  /** The current data, or the last loaded one while a reload failed. */
  private get current() {
    return this.data.value ?? this.last;
  }

  override render() {
    const data = this.current;
    const blocks = data?.entries.filter((e) => e.kind === "acts") ?? [];
    const controlsDisabled =
      this.busy || this.editing !== null || this.warmupEdit !== null;
    const allOpen =
      blocks.length > 0 && blocks.every((e) => this.expanded.has(e.id));
    return html`<div class="page-pad">
      <div class="toolbar">
        <h1>Zeitplan</h1>
        ${data ? this.renderKpis(data) : nothing}
        <span class="spacer"></span>
        <button
          class="btn small"
          title="Küren und Pausen aller Startblöcke zeigen oder verbergen"
          ?disabled=${!blocks.length || controlsDisabled}
          @click=${allOpen ? this.collapseAll : this.expandAll}
        >
          <span class="material-icon"
            >${allOpen ? "unfold_less" : "unfold_more"}</span
          >
          ${allOpen ? "Alle zuklappen" : "Alle aufklappen"}
        </button>
        <span class="row">${this.renderPublication()}</span>
        <span class="row">${this.renderStartNumbers()}</span>
        <button
          class="btn primary small"
          title=${this.editing ? "Erst speichern oder abbrechen" : nothing}
          ?disabled=${!data || controlsDisabled}
          @click=${this.onNewEntry}
        >
          <span class="material-icon">add</span> Neuer Eintrag
        </button>
      </div>
      ${data ? this.renderCombine(data) : nothing}
      ${
        this.error
          ? html`<div class="error-banner" role="alert">
            <span>${this.error}</span>
            <button
              class="icon-btn"
              title="Schließen"
              aria-label="Schließen"
              @click=${this.clearError}
            >
              close
            </button>
          </div>`
          : nothing
      }
      ${this.renderReloadError()}
      ${
        data?.predictionError
          ? html`<div class="warn-banner">
              Keine Zeitprognose: ${data.predictionError}
            </div>`
          : data?.entries[0] && !data.entries[0].earliest_start_time
            ? html`<div class="warn-banner">
                Der erste Eintrag braucht eine früheste Startzeit: ab ihr
                wird der Zeitplan berechnet.
              </div>`
            : nothing
      }
      ${
        data
          ? this.renderTable(data)
          : this.data.render({
              pending: () => html`<p class="empty">Lade Zeitplan …</p>`,
              error: (error) =>
                html`<div class="error-banner" role="alert">
                  Zeitplan konnte nicht geladen werden: ${errorMessage(error)}
                </div>`,
            })
      }
      ${data ? this.renderRerunDialog(data) : nothing}
    </div>`;
  }

  /** A failed reload keeps the last data; this says so and offers a retry. */
  private renderReloadError() {
    const error = this.data.error;
    if (
      this.data.status !== TaskStatus.ERROR ||
      !this.last ||
      error === this.dismissedError
    ) {
      return nothing;
    }
    return html`<div class="error-banner" role="alert">
      <span
        >Neu laden fehlgeschlagen: ${errorMessage(error)} – angezeigt wird der
        letzte Stand.</span
      >
      <button class="btn small" ?disabled=${this.busy} @click=${this.reload}>
        Erneut laden
      </button>
      <button
        class="icon-btn"
        title="Schließen"
        aria-label="Schließen"
        @click=${this.dismissReloadError}
      >
        close
      </button>
    </div>`;
  }

  private renderKpis(data: Data) {
    const first = data.entries[0] && data.predictions.get(data.entries[0].id);
    const lastEntry = data.entries.at(-1);
    const last = lastEntry && data.predictions.get(lastEntry.id);
    const planned = new Set(
      [...data.entries, ...data.merged].map((e) => e.category),
    );
    const missing = [...data.categories.keys()].filter((c) => !planned.has(c));
    const missingFinals = [...data.finals.values()]
      .filter((f) => f.timeplan_id === null || f.timeplan_id === undefined)
      .map((f) => f.name);
    const running = data.entries.find((e) => entryStatus(e) === "started");
    const splitHeats = this.heatsOnSeveralDays(data);
    const unplannedSkips = skippedWithoutPlannedFinal(
      data.heats,
      new Set(
        [...data.entries, ...data.merged].flatMap((e) =>
          e.final_id ? [e.final_id] : [],
        ),
      ),
    );
    return html`<div class="kpis">
      <span class="kpi"><b>${data.entries.length}</b> Einträge</span>
      ${
        first
          ? html`<span class="kpi" title="Geplanter Beginn"
              >Beginn <b>${formatDateTime(first.planned_start)}</b></span
            >`
          : nothing
      }
      ${
        last
          ? html`<span class="kpi" title="Voraussichtliches Ende"
              >Ende <b>${formatDateTime(last.predicted_end)}</b></span
            >`
          : nothing
      }
      ${
        data.offset !== null && running
          ? html`<span
              class=${classMap({
                kpi: true,
                ok: data.offset <= 0,
                warn: data.offset > 0 && data.offset <= 900,
                bad: data.offset > 900,
              })}
              title="Abweichung vom geplanten Ablauf"
              >${data.offset > 0 ? "Verzug" : "Vorsprung"}
              <b>${formatDuration(Math.abs(data.offset))}</b></span
            >`
          : nothing
      }
      ${
        running
          ? html`<span class="kpi">läuft: <b>${this.entryName(running)}</b></span>`
          : nothing
      }
      ${
        data.uncategorized
          ? html`<span
              class="kpi warn"
              title="Diese Küren passen in keine Kategorie und werden nie aufgerufen (siehe Kürenübersicht)"
              ><b>${data.uncategorized}</b>
              ${data.uncategorized === 1 ? "Kür" : "Küren"} ohne Kategorie</span
            >`
          : nothing
      }
      ${
        missing.length
          ? html`<span class="kpi warn" title=${missing.join(", ")}
              ><b>${missing.length}</b>
              ${missing.length === 1 ? "Kategorie" : "Kategorien"} nicht im
              Zeitplan</span
            >`
          : nothing
      }
      ${
        splitHeats.length
          ? html`<span
              class="kpi warn"
              title=${`Die Kategorien einer Vorlaufklasse sollten am selben Tag laufen, damit ihre Küren zusammen gewertet werden:\n${splitHeats
                .map(
                  (heat) =>
                    `${heat.name}: ${heat.days.map((day) => formatDay(day)).join(", ")}`,
                )
                .join("\n")}`}
              ><b>${splitHeats.length}</b>
              ${splitHeats.length === 1 ? "Vorlaufklasse" : "Vorlaufklassen"} an mehreren
              Tagen</span
            >`
          : nothing
      }
      ${
        unplannedSkips.length
          ? html`<span
              class="kpi warn"
              title=${`Der Vorlauf entfällt, aber das Finale ist nicht im Zeitplan; die Küren starten deshalb weiter in ihren Kategorien:\n${unplannedSkips.join("\n")}`}
              ><b>${unplannedSkips.length}</b> Vorlauf entfällt ohne Finale im
              Zeitplan</span
            >`
          : nothing
      }
      ${
        missingFinals.length
          ? html`<span class="kpi warn" title=${missingFinals.join(", ")}
              ><b>${missingFinals.length}</b>
              ${missingFinals.length === 1 ? "Finale" : "Finals"} nicht im
              Zeitplan</span
            >`
          : nothing
      }
    </div>`;
  }

  /**
   * The number of acts of an entry (or a final's slots): from the
   * prediction, which knows the re-planned blocks; without one, the acts of
   * its category.
   */
  private actCount(data: Data, entry: Entry) {
    if (entry.kind !== "acts") {
      return null;
    }
    const block = blockOf(data.predictions.get(entry.id));
    if (block) {
      return blockStarts(block).length;
    }
    if (entry.final_id) {
      return finalSlotCount(data.finals.get(entry.final_id));
    }
    return entry.category ? (data.actCounts.get(entry.category) ?? 0) : 0;
  }

  /**
   * Planned length of an entry: the start block or the custom duration. The
   * prediction knows shared warm-ups, re-planned acts and breaks; without
   * one, the block's category is used.
   */
  private entryDuration(
    data: Data,
    entry: Pick<
      Entry,
      | "kind"
      | "category"
      | "final_id"
      | "duration_seconds"
      | "einfahrzeit_seconds"
    >,
    prediction?: TimeplanItem,
  ) {
    if (entry.kind === "custom") {
      return { seconds: entry.duration_seconds ?? null, title: "" };
    }
    const block = blockOf(prediction);
    if (prediction && block) {
      const acts = blockStarts(block);
      if (acts.length === 0) {
        // timeplan_forward skips an empty block: no warm-up.
        return { seconds: 0, title: "Keine Küren: wird übersprungen" };
      }
      const actSeconds = acts.reduce(
        (sum, act) =>
          sum + act.act_duration_seconds + act.judge_duration_seconds,
        0,
      );
      const breaks = block.slots.flatMap((slot) =>
        "Break" in slot ? [slot.Break] : [],
      );
      const breakSeconds = breaks.reduce(
        (sum, b) => sum + b.duration_seconds,
        0,
      );
      return {
        seconds: prediction.planned_duration,
        title:
          `${formatDuration(block.warmup_seconds)} Einfahren + ` +
          `${startCountLabel(block)} mit Bewertung ` +
          `(${formatDuration(actSeconds)})` +
          (breaks.length
            ? ` + ${breaks.length} ${breaks.length === 1 ? "Pause" : "Pausen"} (${formatDuration(breakSeconds)})`
            : ""),
      };
    }
    const final = entry.final_id ? data.finals.get(entry.final_id) : undefined;
    const category = entry.category
      ? data.categories.get(entry.category)
      : final;
    if (!category) {
      return { seconds: null, title: "" };
    }
    const acts = final
      ? finalSlotCount(final)
      : (data.actCounts.get(category.name) ?? 0);
    if (acts === 0) {
      return { seconds: 0, title: "Keine Küren: wird übersprungen" };
    }
    const per =
      (category.act_duration_seconds ?? 0) +
      (category.judge_duration_seconds ?? 0);
    const warmup =
      entry.einfahrzeit_seconds ?? category.einfahrzeit_seconds ?? 0;
    return {
      seconds: warmup + acts * per,
      title:
        `${formatDuration(warmup)} Einfahren + ${acts} × ` +
        `(${formatDuration(category.act_duration_seconds)} Kür + ` +
        `${formatDuration(category.judge_duration_seconds)} Bewertung)`,
    };
  }

  private renderTable(data: Data) {
    const last = data.entries.length - 1;
    let totalActs = 0;
    let totalSeconds = 0;
    for (const entry of data.entries) {
      totalActs += this.actCount(data, entry) ?? 0;
      totalSeconds +=
        this.entryDuration(data, entry, data.predictions.get(entry.id))
          .seconds ?? 0;
    }
    const newAfter = (id: number | null) =>
      this.editing && !this.editing.original && this.editing.afterId === id
        ? this.renderEditRow(data, this.editing, -1)
        : nothing;
    const days = this.dayHeadings(data);
    return html`<table class="dense">
      <thead>
        <tr>
          <th class="num">#</th>
          <th>Status</th>
          <th title="Frühestens zu dieser Zeit beginnen">Frühester Start</th>
          <th
            title="Voraussichtlicher Start; tatsächliche Zeit, sobald gestartet"
          >
            Start
          </th>
          <th title="Voraussichtliches Ende; tatsächliche Zeit, sobald beendet">
            Ende
          </th>
          <th>Eintrag</th>
          <th class="num" title="Küren im Startblock">Küren</th>
          <th
            class="num"
            title="Startblöcke: Einfahren + Küren mit Bewertung + Pausen; ohne Küren 0:00"
          >
            Dauer
          </th>
          <th class="actions" aria-label="Aktionen"></th>
        </tr>
      </thead>
      <tbody>
        ${repeat(
          data.entries,
          (entry) => entry.id,
          (entry, index) =>
            html`${
              days.has(entry.id)
                ? html`<tr class="day-row">
                    <td
                      colspan="9"
                      title="Ein Eintrag kommt auf einen anderen Tag, indem er dorthin verschoben wird; der erste Eintrag eines Tages braucht dessen früheste Startzeit."
                    >
                      ${days.get(entry.id)}
                    </td>
                  </tr>`
                : nothing
            }${
              this.editing?.original?.id === entry.id
                ? this.renderEditRow(data, this.editing, index)
                : this.renderRow(data, entry, index, last)
            }${
              entry.kind === "acts" && this.expanded.has(entry.id)
                ? this.renderSlots(data, entry)
                : nothing
            }${newAfter(entry.id)}`,
        )}
        ${newAfter(null)}
        ${
          data.entries.length === 0 && !this.editing
            ? html`<tr>
              <td colspan="9" class="empty">Der Zeitplan ist noch leer.</td>
            </tr>`
            : nothing
        }
      </tbody>
      <tfoot>
        <tr>
          <td colspan="6">Summe</td>
          <td class="num">${totalActs}</td>
          <td class="num">${formatDuration(totalSeconds)}</td>
          <td class="actions"></td>
        </tr>
      </tfoot>
    </table>`;
  }

  /**
   * The heats whose categories' blocks land on different days (HEAT-4), by
   * the planned start (or the earliest start, without a prediction).
   */
  private heatsOnSeveralDays(data: Data) {
    const heats = new Map<string, string[]>();
    for (const category of data.categories.values()) {
      if (category.heat) {
        heats.set(category.heat, [
          ...(heats.get(category.heat) ?? []),
          category.name,
        ]);
      }
    }
    const days = new Map<string, string[]>();
    for (const entry of data.entries) {
      const start =
        data.predictions.get(entry.id)?.planned_start ??
        entry.earliest_start_time;
      if (entry.category && start) {
        days.set(entry.category, [
          ...(days.get(entry.category) ?? []),
          dayKey(start),
        ]);
      }
    }
    return heatsOnSeveralDays(
      [...heats].map(([name, categories]) => ({ name, categories })),
      days,
    );
  }

  /**
   * For events over several days: the day's name by the id of its first
   * entry, from the planned start (or the earliest start, without a
   * prediction). Empty for a one-day event.
   */
  private dayHeadings(data: Data) {
    const headings = new Map<number, string>();
    let lastDay: string | undefined;
    for (const entry of data.entries) {
      const start =
        data.predictions.get(entry.id)?.planned_start ??
        entry.earliest_start_time;
      if (!start) {
        continue;
      }
      const day = dayKey(start);
      if (day !== lastDay) {
        headings.set(entry.id, formatDay(start));
        lastDay = day;
      }
    }
    return headings.size > 1 ? headings : new Map<number, string>();
  }

  private renderStatus(entry: Entry, empty = false) {
    const status = entryStatus(entry);
    // An ended empty block was skipped by "Weiter", not run.
    const chip =
      empty && status === "ended"
        ? { label: "übersprungen", tone: "muted" }
        : statusChips[status];
    const title = [
      entry.started_at && `Gestartet ${formatDateTime(entry.started_at)}`,
      entry.ended_at && `Beendet ${formatDateTime(entry.ended_at)}`,
    ]
      .filter(Boolean)
      .join(" · ");
    return html`<span class="chip ${chip.tone}" title=${title || nothing}
      >${chip.label}</span
    >`;
  }

  /** Names an entry's info board state, unless it is the usual one. */
  private renderStateChip(data: Data, id: string | null | undefined) {
    const name = data.states.find((s) => s.id === id)?.name;
    return name && name !== DEFAULT_ENTRY_STATE
      ? html`<span class="chip" title="Zustand des Info-Boards">${name}</span>`
      : nothing;
  }

  private renderStateSelect(
    data: Data,
    selected: string,
    onChange: (e: Event) => void,
  ) {
    return html`<select
      class="inline"
      aria-label="Zustand des Info-Boards"
      title="Was das Info-Board währenddessen zeigt"
      data-field="state"
      @change=${onChange}
    >
      ${repeat(
        data.states,
        (s) => s.id,
        (s) =>
          html`<option value=${s.id} ?selected=${s.id === selected}>
            ${s.name}
          </option>`,
      )}
    </select>`;
  }

  private stateId(name: string) {
    return this.current?.states.find((s) => s.name === name)?.id ?? "";
  }

  private renderEntry(data: Data, entry: Entry) {
    if (entry.kind === "custom") {
      return html`${entry.label ?? ""}
      ${
        entry.internal
          ? html`<span
              class="chip info"
              title=${INTERNAL_ENTRY_TITLE}
              >intern</span
            >`
          : nothing
      }
      ${this.renderStateChip(data, entry.info_board_state_id)}`;
    }
    const block = blockOf(data.predictions.get(entry.id));
    const open = this.expanded.has(entry.id);
    const description = entry.category
      ? data.categories.get(entry.category)?.description
      : entry.final_id
        ? data.finals.get(entry.final_id)?.description
        : undefined;
    const home = entry.category ?? entry.final_name;
    const combined = data.merged.some(
      (e) => blockOf(data.predictions.get(e.id))?.merged_into === entry.id,
    );
    const subtitle = combined
      ? block?.description
      : entry.label
        ? home
          ? `${home}${description ? ` – ${description}` : ""}`
          : "Startblock ohne Kategorie"
        : description;
    const mixed = block && block.categories.length > 1;
    return html`<button
        class="toggle"
        aria-expanded=${open ? "true" : "false"}
        title=${
          open
            ? "Starts und Pausen verbergen"
            : "Starts und Pausen zeigen und umplanen"
        }
        ?disabled=${this.warmupEdit !== null}
        data-id=${entry.id}
        @click=${this.onToggle}
      >
        <span class="material-icon inline"
          >${open ? "expand_more" : "chevron_right"}</span
        ><b>${this.entryName(entry)}</b>
      </button>
      ${
        entry.final_name
          ? html`<span class="chip info" title="Reservierte Plätze für die Finalisten">Finale</span>`
          : nothing
      }
      ${subtitle ? html`<span class="muted">${subtitle}</span>` : nothing}
      ${
        block?.preliminary_skipped
          ? html`<span
              class="chip warn"
              title="Der Vorlauf dieser Kategorie entfällt: ihre Küren starten direkt im Finale. Der Block bleibt im Zeitplan, braucht aber keine Zeit und erscheint nicht auf Startliste und Info-Board."
              >Vorlauf entfällt</span
            >`
          : nothing
      }
      ${
        block?.manually_ordered
          ? html`<span
              class="chip info"
              title="Die Reihenfolge wurde von Hand geändert; die Startreihenfolge der Kategorie gilt hier nicht mehr."
              >manuell angepasst</span
            >`
          : nothing
      }
      ${
        mixed
          ? html`<span class="chip muted" title=${block.categories.join(", ")}
              >${block.categories.length} Kategorien</span
            >`
          : nothing
      }`;
  }

  private renderRow(data: Data, entry: Entry, index: number, last: number) {
    const status = entryStatus(entry);
    const prediction = data.predictions.get(entry.id);
    const duration = this.entryDuration(data, entry, prediction);
    const acts = this.actCount(data, entry);
    const empty = acts === 0;
    const locked =
      this.busy || this.editing !== null || this.warmupEdit !== null;
    const plannedTitle = prediction
      ? `Geplant: ${formatDateTime(prediction.planned_start)} – ${formatDateTime(prediction.planned_end)}`
      : "";
    const dropInto =
      this.dropTarget?.blockId === entry.id && !this.expanded.has(entry.id);
    return html`<tr
      class=${classMap({
        current: status === "started",
        muted: status === "ended" || empty,
        "drop-into": dropInto,
      })}
      data-id=${entry.id}
      @dragover=${entry.kind === "acts" ? this.onRowDragOver : nothing}
      @drop=${entry.kind === "acts" ? this.onDrop : nothing}
    >
      <td class="num muted">${index + 1}</td>
      <td>${this.renderStatus(entry, empty)}</td>
      <td>
        ${
          entry.earliest_start_time
            ? formatDateTime(entry.earliest_start_time)
            : html`<span class="muted">–</span>`
        }
      </td>
      <td title=${plannedTitle || nothing}>
        ${prediction ? formatDateTime(prediction.predicted_start) : ""}
      </td>
      <td title=${plannedTitle || nothing}>
        ${prediction ? formatDateTime(prediction.predicted_end) : ""}
      </td>
      <td class="wrap">${this.renderEntry(data, entry)}</td>
      <td
        class=${classMap({ num: true, "text-warn": empty })}
        title=${empty ? "Keine Küren: der Block wird übersprungen" : nothing}
      >
        ${acts ?? ""}
      </td>
      <td
        class=${classMap({ num: true, muted: empty })}
        title=${duration.title || nothing}
      >
        ${duration.seconds === null ? "" : formatDuration(duration.seconds)}
      </td>
      <td class="actions">
        <button
          class="icon-btn"
          title="Nach oben"
          aria-label="Nach oben"
          data-id=${entry.id}
          ?disabled=${index === 0 || locked}
          @click=${this.onMoveUp}
        >
          arrow_upward
        </button>
        <button
          class="icon-btn"
          title="Nach unten"
          aria-label="Nach unten"
          data-id=${entry.id}
          ?disabled=${index === last || locked}
          @click=${this.onMoveDown}
        >
          arrow_downward
        </button>
        <button
          class="icon-btn"
          title=${this.editing || this.warmupEdit ? "Erst speichern oder abbrechen" : "Neuen Eintrag danach einfügen"}
          aria-label="Neuen Eintrag danach einfügen"
          data-id=${entry.id}
          ?disabled=${locked}
          @click=${this.onAddAfter}
        >
          add
        </button>
        <button
          class="icon-btn primary"
          title=${this.editing || this.warmupEdit ? "Erst speichern oder abbrechen" : "Bearbeiten"}
          aria-label="Bearbeiten"
          data-id=${entry.id}
          ?disabled=${locked}
          @click=${this.onEdit}
        >
          edit
        </button>
        <button
          class="icon-btn danger"
          title="Löschen"
          aria-label="Löschen"
          data-id=${entry.id}
          ?disabled=${locked}
          @click=${this.onDelete}
        >
          delete
        </button>
      </td>
    </tr>`;
  }

  private renderCombineSelect(
    data: Data,
    label: string,
    options: Entry[],
    value: number | null,
    change: (e: Event) => void,
  ) {
    return html`<label>
      ${label}
      <select
        class="inline"
        .value=${value === null ? "" : String(value)}
        ?disabled=${
          this.busy || this.editing !== null || this.warmupEdit !== null
        }
        @change=${change}
      >
        <option value="">Block auswählen …</option>
        ${repeat(
          options,
          (entry) => entry.id,
          (entry) => html`<option value=${entry.id}>
            ${this.entryName(entry)} (${this.actCount(data, entry)}
            Starts)
          </option>`,
        )}
      </select>
    </label>`;
  }

  private onCombineFirst(e: Event) {
    const id = (e.currentTarget as HTMLSelectElement).value;
    this.combineFirst = id ? Number(id) : null;
    if (this.combineSecond === this.combineFirst) {
      this.combineSecond = null;
    }
  }

  private onCombineSecond(e: Event) {
    const id = (e.currentTarget as HTMLSelectElement).value;
    this.combineSecond = id ? Number(id) : null;
  }

  /**
   * The controls to combine two start blocks in one (`combine_blocks`):
   * the first can't have ended, the second can't have started.
   */
  private renderCombine(data: Data) {
    if (!can(this.user, "plan_competition")) {
      return nothing;
    }
    const combinable = data.entries.filter(
      (entry) => entry.kind === "acts" && (this.actCount(data, entry) ?? 0) > 0,
    );
    const firsts = combinable.filter((entry) => !entry.ended_at);
    const seconds = combinable.filter(
      (entry) => !entry.started_at && entry.id !== this.combineFirst,
    );
    if (firsts.length === 0 || seconds.length === 0) {
      return nothing;
    }
    return html`<div class="combine-controls">
      ${this.renderCombineSelect(
        data,
        "Erster Block",
        firsts,
        this.combineFirst,
        this.onCombineFirst,
      )}
      ${this.renderCombineSelect(
        data,
        "Zweiter Block",
        seconds,
        this.combineSecond,
        this.onCombineSecond,
      )}
      <button
        class="btn small"
        title="Die geplanten Küren und Finalplätze beider Blöcke kommen abwechselnd in den ersten Block, beginnend mit denen des größeren; die Pausen beider Blöcke folgen am Ende. Beide stehen dann als ein Eintrag im Zeitplan."
        ?disabled=${
          this.busy ||
          this.editing !== null ||
          this.warmupEdit !== null ||
          !firsts.some((entry) => entry.id === this.combineFirst) ||
          !seconds.some((entry) => entry.id === this.combineSecond)
        }
        @click=${this.combineSelected}
      >
        <span class="material-icon">playlist_add</span>
        Blöcke kombinieren
      </button>
    </div>`;
  }

  /** The act blocks a slot can move to: not ended and predicted. */
  private moveTargets(data: Data, blockId: number) {
    return data.entries.filter((e) => {
      const item = data.predictions.get(e.id);
      return (
        e.kind === "acts" && e.id !== blockId && item && item.status !== "Ended"
      );
    });
  }

  /** The slots of a start block, its acts and breaks, to re-plan them. */
  private renderSlots(data: Data, entry: Entry) {
    const item = data.predictions.get(entry.id);
    const block = blockOf(item);
    if (!item || !block) {
      return html`<tr class="slots-row">
        <td colspan="9">
          <p class="muted small">
            Die Reihenfolge lässt sich erst bearbeiten, wenn der Zeitplan
            berechnet werden kann.
          </p>
        </td>
      </tr>`;
    }
    const ended = item.status === "Ended";
    const locked = lockedCount(block);
    const editable = !ended && !this.busy && !this.editing && !this.warmupEdit;
    const targets = this.moveTargets(data, entry.id);
    const draft =
      this.breakDraft?.blockId === entry.id ? this.breakDraft : null;
    const drop = this.dropTarget?.blockId === entry.id ? this.dropTarget : null;
    const rows = repeat(block.slots, slotKey, (slot, index) => {
      const editRow =
        draft && draft.id === null && draft.index === index
          ? this.renderBreakDraft(data, draft)
          : nothing;
      const row =
        draft && "Break" in slot && draft.id === slot.Break.id
          ? this.renderBreakDraft(data, draft)
          : this.renderSlot(data, entry, block, slot, index, {
              locked: index < locked || !editable,
              last: index === block.slots.length - 1,
              dropBefore: drop?.index === index,
              targets,
            });
      return html`${editRow}${row}`;
    });
    return html`<tr class="slots-row">
      <td colspan="9">
        <div class="slots-head">
          ${
            ended
              ? html`<span class="muted small"
                  >Der Block ist beendet; seine Reihenfolge bleibt.</span
                >`
              : html`<span class="muted small"
                  >Ziehen oder mit den Pfeilen umsortieren; Küren und Finalplätze
                  auch in andere Blöcke.${
                    block.final_name
                      ? html` Wie viele Finalplätze es gibt, steht unter
                          <a href="/admin-categories">Kategorien → Finals</a>.`
                      : nothing
                  }${locked ? " Gestartete Einträge bleiben, wo sie sind." : ""}</span
                >`
          }
          <span class="spacer"></span>
          ${
            editable
              ? html`<button
                  class="btn small"
                  title="Pause, z. B. eine zusätzliche Einfahrzeit, vor dem ersten offenen Eintrag einfügen"
                  data-block=${entry.id}
                  data-index=${locked}
                  ?disabled=${!!this.breakDraft}
                  @click=${this.onAddBreak}
                >
                  <span class="material-icon">more_time</span>
                  Pause ${locked ? "vor dem nächsten Eintrag" : "am Anfang"}
                </button>`
              : nothing
          }
          ${
            block.manually_ordered && item.status === "Planned"
              ? html`<button
                  class="btn small"
                  title=${
                    block.final_name
                      ? "Zurück zur Reihenfolge der Finalplätze, danach die Küren, deren Vorlauf entfällt: Pausen werden gelöscht, Starts aus anderen Blöcken gehen zurück"
                      : "Zurück zur Startreihenfolge der Kategorie: Pausen werden gelöscht, Küren aus anderen Blöcken gehen zurück"
                  }
                  data-block=${entry.id}
                  ?disabled=${this.busy || this.warmupEdit !== null}
                  @click=${this.onResetOrder}
                >
                  <span class="material-icon">restart_alt</span>
                  Reihenfolge zurücksetzen
                </button>`
              : nothing
          }
        </div>
        <ol class="slots">
          ${this.renderWarmupRow(
            entry,
            block,
            !ended && !this.busy && !this.editing,
          )}
          ${rows}
          ${
            draft && draft.id === null && draft.index >= block.slots.length
              ? this.renderBreakDraft(data, draft)
              : nothing
          }
          ${
            block.slots.length === 0
              ? html`<li class="empty-hint">
                  ${
                    block.preliminary_skipped
                      ? "Vorlauf entfällt: die Küren starten direkt im Finale. Der Block wird übersprungen."
                      : "Keine Küren: der Block wird übersprungen. Küren hierher ziehen oder bei einer Kür „in Block …“ wählen."
                  }
                </li>`
              : nothing
          }
          ${
            this.dragging && editable
              ? html`<li
                  class=${classMap({
                    "end-zone": true,
                    "drop-before": drop?.index === block.slots.length,
                  })}
                  data-block=${entry.id}
                  data-index=${block.slots.length}
                  @dragover=${this.onSlotDragOver}
                  @drop=${this.onDrop}
                >
                  ans Ende von „${this.entryName(entry)}“
                </li>`
              : nothing
          }
        </ol>
      </td>
    </tr>`;
  }

  private renderWarmupRow(entry: Entry, block: ActsEntry, editable: boolean) {
    const draft = this.warmupEdit;
    const editing = draft?.entryId === entry.id;
    const disabled = !editable || (!!draft && !editing);
    return html`<li class=${classMap({ warmup: true, editing })}>
      <span class="material-icon" aria-hidden="true">more_time</span>
      <b class="slot-who">Einfahrzeit</b>
      <div class="warmup-actions">
        ${
          editing
            ? html`<input
                class=${classMap({
                  inline: true,
                  num: true,
                  dur: true,
                  invalid:
                    !!draft.value.trim() && parseDuration(draft.value) === null,
                })}
                type="text"
                aria-label="Einfahrzeit"
                title=${`Einfahrzeit des Blocks als m:ss; leer: ${
                  entry.category_id
                    ? "die der Kategorie"
                    : entry.final_id
                      ? "die des Finales"
                      : "keine"
                }`}
                placeholder="m:ss"
                .value=${draft.value}
                ?disabled=${disabled}
                @input=${this.onWarmupInput}
              />`
            : html`<span class="num">${formatDuration(block.einfahrzeit_seconds)}</span>`
        }
        ${
          editing
            ? html`<button
                class="icon-btn ok"
                title="Einfahrzeit speichern"
                aria-label="Einfahrzeit speichern"
                data-id=${entry.id}
                ?disabled=${disabled}
                @click=${this.onWarmupSave}
              >
                check
              </button>`
            : html`<button
                class="icon-btn primary"
                title="Einfahrzeit bearbeiten"
                aria-label="Einfahrzeit bearbeiten"
                data-id=${entry.id}
                ?disabled=${disabled}
                @click=${this.onWarmupEdit}
              >
                edit
              </button>`
        }
        ${
          editing
            ? html`<button
                class="icon-btn"
                title="Einfahrzeit-Änderung verwerfen"
                aria-label="Einfahrzeit-Änderung verwerfen"
                ?disabled=${disabled}
                @click=${this.onWarmupCancel}
              >
                close
              </button>`
            : nothing
        }
        <button
          class="icon-btn danger"
          title=${
            entry.category_id || entry.final_id
              ? "Einfahrzeit entfernen: der Block teilt sich die der Kategorie davor"
              : "Einfahrzeit entfernen"
          }
          aria-label="Einfahrzeit entfernen"
          data-id=${entry.id}
          ?disabled=${disabled || block.einfahrzeit_seconds === 0}
          @click=${this.onRemoveWarmup}
        >
          delete
        </button>
      </div>
    </li>`;
  }

  private renderSlot(
    data: Data,
    entry: Entry,
    block: ActsEntry,
    slot: TimeplanSlot,
    index: number,
    options: {
      locked: boolean;
      last: boolean;
      dropBefore: boolean;
      targets: Entry[];
    },
  ) {
    const { locked, last, dropBefore, targets } = options;
    const item = slotItem(slot);
    const firstMovable = lockedCount(block);
    const dragging =
      this.dragging?.blockId === entry.id && this.dragging.index === index;
    const status =
      item.status === "Started"
        ? "läuft"
        : item.status === "Ended"
          ? "beendet"
          : "";
    return html`<li
      class=${classMap({
        act: !("Break" in slot),
        break: "Break" in slot,
        locked,
        current: item.status === "Started",
        dragging,
        "drop-before": dropBefore,
      })}
      draggable=${locked ? "false" : "true"}
      data-block=${entry.id}
      data-index=${index}
      @dragstart=${this.onDragStart}
      @dragend=${this.onDragEnd}
      @dragover=${this.onSlotDragOver}
      @drop=${this.onDrop}
    >
      <span
        class="material-icon muted"
        title=${locked ? status || "beendet" : "Ziehen zum Verschieben"}
        aria-hidden="true"
        >${locked ? "lock" : "drag_indicator"}</span
      >
      <span
        class="small"
        title=${`Voraussichtlich ${formatTime(item.predicted_start)}, geplant ${formatTime(item.planned_start)}`}
        >${formatTime(item.predicted_start)}</span
      >
      ${
        "Act" in slot
          ? html`<span
              class=${classMap({
                chip: true,
                foreign:
                  !!block.home_category &&
                  slot.Act.category !== block.home_category,
              })}
              title=${slot.Act.category_description}
              >${slot.Act.category}</span
            >`
          : html`<span class="chip info">${"Break" in slot ? "Pause" : "Finale"}</span>`
      }
      <span class="slot-who">${this.renderSlotWho(data, slot)}${
        status ? html` <span class="muted small">· ${status}</span>` : nothing
      }</span>
      <span class="slot-actions">
        ${locked ? this.renderLockedActions(entry, slot, index) : this.renderSlotActions(entry, slot, index, firstMovable, last, targets)}
      </span>
    </li>`;
  }

  /** The act placed in a final's slot, once published. */
  private renderPlacedAct(data: Data, finalist: TimeplanFinalist) {
    const act = finalist.act && data.acts.get(finalist.act.id);
    if (!act) {
      return finalist.act ? html` · ${finalist.act.name || "Kür"}` : nothing;
    }
    return html` · <b>${actParticipantsLabel(act)}</b>
      <span class="muted"
        >${actClubNames(act).join(", ")} · ${finalist.act?.category}</span
      >${this.renderSongLength(data, act)}`;
  }

  private renderSlotWho(data: Data, slot: TimeplanSlot): unknown {
    const rerun = slotStart(slot)?.rerun
      ? html` <span class="chip warn">${RERUN_LABEL}</span>`
      : nothing;
    if ("Break" in slot) {
      return html`<b>${slot.Break.label}</b>
        <span class="muted">${formatDuration(slot.Break.duration_seconds)}</span>`;
    }
    if ("Finalist" in slot) {
      return html`<b>${slot.Finalist.label}</b>${rerun}${this.renderPlacedAct(data, slot.Finalist)}`;
    }
    const act = data.acts.get(slot.Act.id);
    if (!act) {
      return html`${slot.Act.name || "Kür"}${rerun}`;
    }
    return html`<b>${actParticipantsLabel(act)}</b>${rerun}
      <span class="muted"
        >${actClubNames(act).join(", ")}${act.name ? ` · ${act.name}` : ""}</span
      >${this.renderSongLength(data, act)}`;
  }

  private renderSongLength(data: Data, act: Act) {
    return act.song_file
      ? html` ${songDurationChip(act, [...data.categories.values()])}`
      : nothing;
  }

  /**
   * A start that has begun can be scheduled again; a running break can still
   * get longer or shorter.
   */
  private renderLockedActions(entry: Entry, slot: TimeplanSlot, index: number) {
    const start = slotStart(slot);
    if (start && start.status !== "Planned") {
      return html`<button
        class="icon-btn primary"
        title="Noch einmal starten…"
        aria-label="Noch einmal starten…"
        data-block=${entry.id}
        data-index=${index}
        ?disabled=${this.busy || !can(this.user, "plan_competition")}
        @click=${this.onRerun}
      >
        replay
      </button>`;
    }
    if (!("Break" in slot) || slot.Break.status !== "Started") {
      return nothing;
    }
    return html`<button
      class="icon-btn primary"
      title="Pause bearbeiten, z. B. verlängern"
      aria-label="Pause bearbeiten"
      data-block=${entry.id}
      data-index=${index}
      ?disabled=${this.busy || !!this.breakDraft}
      @click=${this.onEditBreak}
    >
      edit
    </button>`;
  }

  private renderSlotActions(
    entry: Entry,
    slot: TimeplanSlot,
    index: number,
    firstMovable: number,
    last: boolean,
    targets: Entry[],
  ) {
    const busy = this.busy || !!this.breakDraft;
    const rerun = slotStart(slot)?.rerun;
    return html`${
      rerun
        ? html`<button
            class="icon-btn danger"
            title="Wiederholung entfernen"
            aria-label="Wiederholung entfernen"
            data-rerun=${rerun}
            ?disabled=${busy}
            @click=${this.onRemoveRerun}
          >
            delete
          </button>`
        : nothing
    }<button
        class="icon-btn"
        title="Nach oben"
        aria-label="Nach oben"
        data-block=${entry.id}
        data-index=${index}
        data-to=${index - 1}
        ?disabled=${busy || index <= firstMovable}
        @click=${this.onSlotMove}
      >
        arrow_upward
      </button>
      <button
        class="icon-btn"
        title="Nach unten"
        aria-label="Nach unten"
        data-block=${entry.id}
        data-index=${index}
        data-to=${index + 2}
        ?disabled=${busy || last}
        @click=${this.onSlotMove}
      >
        arrow_downward
      </button>
      <button
        class="icon-btn"
        title="An das Ende des Blocks"
        aria-label="An das Ende des Blocks"
        data-block=${entry.id}
        data-index=${index}
        data-to="end"
        ?disabled=${busy || last}
        @click=${this.onSlotMove}
      >
        vertical_align_bottom
      </button>
      ${
        !("Break" in slot)
          ? html`<select
              class="inline"
              aria-label="In einen anderen Block verschieben"
              title="In einen anderen Block verschieben (ans Ende)"
              data-block=${entry.id}
              data-index=${index}
              ?disabled=${busy || targets.length === 0}
              @change=${this.onMoveToBlock}
            >
              <option value="" selected>in Block …</option>
              ${repeat(
                targets,
                (target) => target.id,
                (target) =>
                  html`<option value=${target.id}>
                    ${this.entryName(target)}
                  </option>`,
              )}
            </select>`
          : html`<button
                class="icon-btn primary"
                title="Pause bearbeiten"
                aria-label="Pause bearbeiten"
                data-block=${entry.id}
                data-index=${index}
                ?disabled=${busy}
                @click=${this.onEditBreak}
              >
                edit
              </button>
              <button
                class="icon-btn danger"
                title="Pause löschen"
                aria-label="Pause löschen"
                data-block=${entry.id}
                data-index=${index}
                ?disabled=${busy}
                @click=${this.onDeleteBreak}
              >
                delete
              </button>`
      }
      <button
        class="icon-btn"
        title="Pause danach einfügen"
        aria-label="Pause danach einfügen"
        data-block=${entry.id}
        data-index=${index + 1}
        ?disabled=${busy}
        @click=${this.onAddBreak}
      >
        more_time
      </button>`;
  }

  private renderBreakDraft(data: Data, draft: BreakDraft) {
    const durationInvalid = !parseDuration(draft.duration);
    return html`<li class="break-edit" @keydown=${this.onBreakKeydown}>
      <span class="material-icon" aria-hidden="true">more_time</span>
      <input
        class="inline label"
        type="text"
        placeholder="Bezeichnung, z. B. Einfahrzeit"
        aria-label="Bezeichnung der Pause"
        data-field="label"
        .value=${draft.label}
        @input=${this.onBreakInput}
      />
      <input
        class=${classMap({ inline: true, num: true, dur: true, invalid: durationInvalid })}
        type="text"
        placeholder="m:ss"
        title="Dauer als m:ss oder in Sekunden; die Pause endet trotzdem erst mit „Weiter“"
        aria-label="Dauer der Pause"
        data-field="duration"
        .value=${draft.duration}
        @input=${this.onBreakInput}
      />
      ${this.renderStateSelect(data, draft.state, this.onBreakInput)}
      <button
        class="icon-btn ok"
        title="Speichern (Enter)"
        aria-label="Speichern"
        ?disabled=${this.busy}
        @click=${this.saveBreak}
      >
        check
      </button>
      <button
        class="icon-btn"
        title="Abbrechen (Esc)"
        aria-label="Abbrechen"
        ?disabled=${this.busy}
        @click=${this.cancelBreak}
      >
        close
      </button>
    </li>`;
  }

  private renderEditRow(data: Data, editing: Editing, index: number) {
    const { draft, original } = editing;
    const used = new Set(
      [...data.entries, ...data.merged]
        .filter((e) => e.id !== original?.id && e.category)
        .map((e) => e.category),
    );
    const available = [...data.categories.values()].filter(
      (c) => !used.has(c.name),
    );
    // Each final runs in one block.
    const finals = [...data.finals.values()].filter(
      (f) =>
        f.timeplan_id === null ||
        f.timeplan_id === undefined ||
        f.timeplan_id === original?.id,
    );
    const custom = !draft.category;
    const withoutCategory = draft.category === BLOCK;
    const finalId = draftFinal(draft.category);
    const category =
      custom || withoutCategory || finalId ? undefined : draft.category;
    const duration =
      original && !custom
        ? this.entryDuration(data, original, data.predictions.get(original.id))
        : category || finalId
          ? this.entryDuration(data, {
              kind: "acts",
              category,
              final_id: finalId,
            })
          : null;
    const problems = this.draftProblems(editing, index);
    return html`<tr class="editing" @keydown=${this.onEditKeydown}>
      <td class="num muted">${original ? index + 1 : "neu"}</td>
      <td>${original ? this.renderStatus(original) : nothing}</td>
      <td>
        <input
          class=${classMap({ inline: true, invalid: problems.earliest })}
          type="datetime-local"
          aria-label="Frühester Start"
          title="Frühester Start (Ortszeit); leer lassen, um direkt nach dem vorherigen Eintrag zu beginnen"
          data-field="earliest"
          .value=${draft.earliest}
          @input=${this.onDraftInput}
        />
      </td>
      <td colspan="2" class="muted small">wird berechnet</td>
      <td>
        <div class="entry-edit">
          <select
            class="inline"
            aria-label="Eintrag"
            data-field="category"
            @change=${this.onDraftInput}
          >
            <option value="" ?selected=${custom}>Eigener Eintrag …</option>
            <option value=${BLOCK} ?selected=${withoutCategory}>
              Startblock ohne Kategorie (z. B. Nachstarter) …
            </option>
            ${repeat(
              available,
              (c) => c.name,
              (c) =>
                html`<option
                  value=${c.name}
                  ?selected=${c.name === draft.category}
                >
                  ${c.name}${c.description ? ` – ${c.description}` : ""}
                </option>`,
            )}
            ${
              finals.length
                ? html`<optgroup label="Finals">
                    ${repeat(
                      finals,
                      (f) => f.id,
                      (f) =>
                        html`<option
                          value=${FINAL_PREFIX + f.id}
                          ?selected=${f.id === finalId}
                        >
                          ${f.name}${f.description ? ` – ${f.description}` : ""}
                        </option>`,
                    )}
                  </optgroup>`
                : nothing
            }
          </select>
          <input
            class=${classMap({
              inline: true,
              label: true,
              invalid: problems.label,
            })}
            type="text"
            placeholder=${
              category || finalId
                ? "Eigener Name (optional)"
                : withoutCategory
                  ? "Bezeichnung, z. B. Nachstarter"
                  : "Bezeichnung, z. B. Mittagspause"
            }
            aria-label="Bezeichnung"
            data-field="label"
            .value=${draft.label}
            @input=${this.onDraftInput}
          />
          ${
            custom
              ? html`${this.renderStateSelect(data, draft.state, this.onDraftInput)}
                <label
                  class="flag"
                  title=${INTERNAL_ENTRY_TITLE}
                >
                  <input
                    type="checkbox"
                    data-field="internal"
                    .checked=${draft.internal}
                    @change=${this.onDraftToggle}
                  />
                  intern
                </label>`
              : nothing
          }
        </div>
      </td>
      <td class="num">
        ${original ? (this.actCount(data, original) ?? "") : ""}
      </td>
      <td class="num" title=${duration?.title || nothing}>
        ${
          custom
            ? html`<input
                class=${classMap({
                  inline: true,
                  num: true,
                  dur: true,
                  invalid: problems.duration,
                })}
                type="text"
                placeholder="m:ss"
                title="Dauer als m:ss oder in Sekunden"
                aria-label="Dauer"
                data-field="duration"
                .value=${draft.duration}
                @input=${this.onDraftInput}
              />`
            : duration?.seconds == null
              ? ""
              : formatDuration(duration.seconds)
        }
      </td>
      <td class="actions">
        <button
          class="icon-btn ok"
          title="Speichern (Enter)"
          aria-label="Speichern"
          ?disabled=${this.busy}
          @click=${this.save}
        >
          check
        </button>
        <button
          class="icon-btn"
          title="Abbrechen (Esc)"
          aria-label="Abbrechen"
          ?disabled=${this.busy}
          @click=${this.cancelEdit}
        >
          close
        </button>
      </td>
    </tr>`;
  }

  /**
   * Which fields of the draft are invalid; `index` is the row's position,
   * -1 for a new entry inserted after another one.
   */
  private draftProblems({ draft }: Editing, index: number) {
    const custom = !draft.category;
    const earliestInvalid =
      !!draft.earliest && toServerTime(draft.earliest) === null;
    return {
      // The prediction starts at the first entry's earliest start.
      earliestMissing: index === 0 && !draft.earliest,
      earliest: earliestInvalid || (index === 0 && !draft.earliest),
      earliestInvalid,
      label: (custom || draft.category === BLOCK) && !draft.label.trim(),
      duration: custom && !parseDuration(draft.duration),
    };
  }

  private entryById(id: string | undefined) {
    return this.current?.entries.find((e) => String(e.id) === id);
  }

  private clearError() {
    this.error = "";
  }

  private reload() {
    this.data.run();
  }

  private dismissReloadError() {
    this.dismissedError = this.data.error;
  }

  private async focusEditRow() {
    await this.updateComplete;
    this.editEarliestInput?.focus();
  }

  /** Starts a new entry, inserted after `afterId` or at the end. */
  private startNew(afterId: number | null) {
    this.error = "";
    this.editing = {
      original: null,
      afterId,
      draft: {
        earliest: "",
        category: "",
        label: "",
        duration: "",
        state: this.stateId(DEFAULT_ENTRY_STATE),
        internal: false,
      },
      earliestChanged: true,
    };
    this.focusEditRow();
  }

  private onNewEntry() {
    this.startNew(null);
  }

  private onAddAfter(e: Event) {
    this.startNew(Number((e.currentTarget as HTMLElement).dataset.id));
  }

  private onEdit(e: Event) {
    const entry = this.entryById((e.currentTarget as HTMLElement).dataset.id);
    if (!entry) {
      return;
    }
    this.error = "";
    this.editing = {
      original: entry,
      afterId: null,
      draft: {
        earliest: toLocalInput(entry.earliest_start_time),
        category:
          entry.kind === "custom"
            ? ""
            : entry.final_id
              ? FINAL_PREFIX + entry.final_id
              : (entry.category ?? BLOCK),
        label: entry.label ?? "",
        duration:
          entry.duration_seconds === null ||
          entry.duration_seconds === undefined
            ? ""
            : formatDuration(entry.duration_seconds),
        state: entry.info_board_state_id ?? this.stateId(DEFAULT_ENTRY_STATE),
        internal: entry.internal,
      },
      earliestChanged: false,
    };
    this.focusEditRow();
  }

  private onWarmupEdit(e: Event) {
    const entry = this.entryById((e.currentTarget as HTMLElement).dataset.id);
    if (
      !entry ||
      entry.kind !== "acts" ||
      this.busy ||
      this.editing !== null ||
      this.warmupEdit !== null
    ) {
      return;
    }
    this.error = "";
    this.warmupEdit = {
      entryId: entry.id,
      // Empty: the home category's or final's.
      value:
        entry.einfahrzeit_seconds === null ||
        entry.einfahrzeit_seconds === undefined
          ? ""
          : formatDuration(entry.einfahrzeit_seconds),
    };
  }

  private onWarmupInput(e: Event) {
    if (!this.warmupEdit) {
      return;
    }
    this.warmupEdit = {
      ...this.warmupEdit,
      value: (e.currentTarget as HTMLInputElement).value,
    };
    this.error = "";
  }

  private onWarmupCancel() {
    this.warmupEdit = null;
    this.error = "";
  }

  private async onWarmupSave() {
    const draft = this.warmupEdit;
    const entry = draft ? this.entryById(String(draft.entryId)) : undefined;
    if (!draft || !entry || entry.kind !== "acts" || this.busy) {
      return;
    }
    const seconds = draft.value.trim() ? parseDuration(draft.value) : null;
    if (draft.value.trim() && seconds === null) {
      this.error = "Bitte die Einfahrzeit als m:ss (z. B. 5:00) eingeben.";
      return;
    }
    if (
      await this.saveWarmup(
        entry,
        seconds,
        "Einfahrzeit speichern fehlgeschlagen",
      )
    ) {
      this.warmupEdit = null;
    }
  }

  private async onRemoveWarmup(e: Event) {
    const entry = this.entryById((e.currentTarget as HTMLElement).dataset.id);
    if (
      !entry ||
      entry.kind !== "acts" ||
      this.busy ||
      (this.warmupEdit && this.warmupEdit.entryId !== entry.id)
    ) {
      return;
    }
    if (
      await this.saveWarmup(entry, 0, "Einfahrzeit entfernen fehlgeschlagen")
    ) {
      this.warmupEdit = null;
    }
  }

  /** `null`: the block takes its home category's or final's again. */
  private async saveWarmup(
    entry: Entry,
    seconds: number | null,
    failure: string,
  ) {
    await this.command(failure, async () => {
      await unwrap(
        client.setBlockWarmup({
          body: { timeplan_id: entry.id, einfahrzeit_seconds: seconds },
        }),
      );
    });
    return !this.error;
  }

  private cancelEdit() {
    this.editing = null;
    this.error = "";
  }

  private onDraftInput(e: Event) {
    if (!this.editing) {
      return;
    }
    const target = e.currentTarget as HTMLInputElement | HTMLSelectElement;
    const field = target.dataset.field as keyof EntryDraft;
    this.editing = {
      ...this.editing,
      draft: { ...this.editing.draft, [field]: target.value },
      earliestChanged: this.editing.earliestChanged || field === "earliest",
    };
  }

  /** The checkbox of a custom entry: internal. */
  private onDraftToggle(e: Event) {
    if (!this.editing) {
      return;
    }
    const target = e.currentTarget as HTMLInputElement;
    const field = target.dataset.field as "internal";
    this.editing = {
      ...this.editing,
      draft: { ...this.editing.draft, [field]: target.checked },
    };
  }

  private onEditKeydown(e: KeyboardEvent) {
    if (e.key === "Escape") {
      e.preventDefault();
      this.cancelEdit();
    } else if (e.key === "Enter" && !(e.target instanceof HTMLButtonElement)) {
      e.preventDefault();
      this.save();
    }
  }

  private async save() {
    const editing = this.editing;
    const data = this.current;
    if (!editing || !data || this.busy) {
      return;
    }
    const { draft, original } = editing;
    // By id: a poll may have reloaded the entries since editing started.
    const index = original
      ? data.entries.findIndex((e) => e.id === original.id)
      : editing.afterId === null
        ? data.entries.length
        : -1;
    const problems = this.draftProblems(editing, index);
    const messages = [
      problems.earliestInvalid && "Die früheste Startzeit ist ungültig.",
      problems.earliestMissing &&
        "Der erste Eintrag braucht eine früheste Startzeit.",
      problems.label && "Bitte eine Bezeichnung eingeben.",
      problems.duration &&
        "Bitte eine Dauer als m:ss (z. B. 15:00) oder in Sekunden eingeben.",
    ].filter(Boolean);
    if (messages.length) {
      this.error = messages.join("\n");
      return;
    }

    const custom = !draft.category;
    const finalId = draftFinal(draft.category);
    const category =
      custom || draft.category === BLOCK || finalId ? null : draft.category;
    // The select holds names; the server takes the category's ID.
    const categoryId = category
      ? (data.categories.get(category)?.id ?? null)
      : null;
    // edit_timeplan_entry overwrites every field, so the earliest start is
    // sent back exactly as the server returned it unless it was touched.
    const body = {
      earliest_start_time: editing.earliestChanged
        ? toServerTime(draft.earliest)
        : (original?.earliest_start_time ?? null),
      kind: custom ? ("custom" as const) : ("acts" as const),
      category_id: categoryId,
      final_id: finalId,
      label: draft.label.trim() || null,
      duration_seconds: custom ? parseDuration(draft.duration) : null,
      // Edited in the block's warm-up row only.
      einfahrzeit_seconds: original?.einfahrzeit_seconds ?? null,
      info_board_state_id: custom ? draft.state : null,
      internal: custom && draft.internal,
    };
    this.busy = true;
    this.error = "";
    try {
      if (original) {
        await unwrap(
          client.editTimeplanEntry({
            body: { ...body, id: original.id },
          }),
        );
      } else {
        await unwrap(
          client.addTimeplanEntry({
            body: { ...body, after_id: editing.afterId },
          }),
        );
      }
      this.editing = null;
      await this.data.run();
    } catch (error) {
      // Keep the row in edit mode, so nothing typed is lost.
      this.error = `Speichern fehlgeschlagen: ${errorMessage(error)}`;
    } finally {
      this.busy = false;
    }
  }

  private renderPublication() {
    const published = this.systemStatus?.startlist_published ?? false;
    return html`<span class="chip ${published ? "ok" : ""}"
        >${
          published
            ? "Startliste und Zeitplan öffentlich"
            : "Startliste und Zeitplan nur für das Team"
        }</span
      >
      <button
        class="btn small ${published ? "" : "primary"}"
        title=${
          published
            ? "Nimmt die Freigabe zurück: nur das Team sieht Startliste und Zeitplan"
            : "Gibt Startliste und kompletten Zeitplan für alle frei"
        }
        ?disabled=${!this.systemStatus || this.busy}
        @click=${this.onPublishClick}
      >
        ${published ? "Freigabe zurückziehen" : "Startliste freigeben"}
      </button>`;
  }

  private async onPublishClick() {
    const published = !this.systemStatus?.startlist_published;
    if (
      !confirm(
        published
          ? "Startliste und kompletten Zeitplan jetzt für alle sichtbar machen?"
          : "Freigabe zurückziehen? Besucher sehen dann weder Startliste noch Zeitplan, bis du sie wieder freigibst.",
      )
    ) {
      return;
    }
    this.busy = true;
    this.error = "";
    try {
      await unwrap(client.setStartlistPublished({ body: { published } }));
      window.dispatchEvent(new Event(SYSTEM_STATUS_CHANGED));
    } catch (error) {
      this.error = `Freigabe fehlgeschlagen: ${errorMessage(error)}`;
    } finally {
      this.busy = false;
    }
  }

  private renderStartNumbers() {
    const sealed = this.systemStatus?.start_numbers_sealed ?? false;
    const started = [...(this.current?.predictions.values() ?? [])].some(
      (item) => blockStarts(item).some((start) => start.status !== "Planned"),
    );
    return html`<span class="chip ${sealed ? "ok" : started ? "warn" : ""}"
        >${
          sealed
            ? "Startnummern festgeschrieben"
            : started
              ? "Es läuft schon: Startnummern nicht festgeschrieben!"
              : "Startnummern vorläufig"
        }</span
      >
      <button
        class="btn small"
        title=${
          sealed
            ? "Verwirft die gespeicherten Nummern: sie folgen wieder dem Zeitplan"
            : "Speichert die Nummern: Änderungen am Zeitplan ändern sie nicht mehr"
        }
        ?disabled=${!this.systemStatus || this.busy}
        @click=${this.onSealClick}
      >
        ${sealed ? "Festschreiben aufheben" : "Startnummern festschreiben"}
      </button>`;
  }

  private async onSealClick() {
    const sealed = !this.systemStatus?.start_numbers_sealed;
    if (
      !confirm(
        sealed
          ? "Startnummern festschreiben? Umplanen, Zurückziehen oder Löschen ändert danach keine Nummer mehr und hinterlässt Lücken; neue Starts bekommen die nächste Nummer."
          : "Festschreiben aufheben? Die gespeicherten Nummern werden gelöscht und alle Starts nach dem Zeitplan neu ab 1 nummeriert. Schon ausgegebene Nummern stimmen dann nicht mehr.",
      )
    ) {
      return;
    }
    await this.command("Startnummern ändern fehlgeschlagen", async () => {
      await unwrap(client.setStartNumbersSealed({ body: { sealed } }));
      window.dispatchEvent(new Event(SYSTEM_STATUS_CHANGED));
    });
  }

  private async onDelete(e: Event) {
    const entry = this.entryById((e.currentTarget as HTMLElement).dataset.id);
    const entries = this.current?.entries ?? [];
    if (!entry || this.busy) {
      return;
    }
    const block = blockOf(this.current?.predictions.get(entry.id));
    // Deleting the first entry makes the second one the first.
    const carry = entry === entries[0] ? carryOver(entries, entries[1]) : null;
    if (
      !confirm(
        `Zeitplan-Eintrag „${this.entryName(entry)}“ löschen?` +
          (block?.manually_ordered
            ? "\n\nSeine Pausen werden gelöscht; Küren aus anderen Kategorien gehen zurück in deren Blöcke."
            : "") +
          (carry
            ? `\n\n„${this.entryName(carry.entry)}“ wird der erste Eintrag und ` +
              `übernimmt die früheste Startzeit ${formatDateTime(carry.start)}.`
            : ""),
      )
    ) {
      return;
    }
    await this.command("Löschen fehlgeschlagen", async () => {
      await applyCarryOver(carry);
      await unwrap(
        client.deleteTimeplanEntry({
          body: { id: entry.id },
        }),
      );
    });
  }

  private async onMoveUp(e: Event) {
    const id = Number((e.currentTarget as HTMLElement).dataset.id);
    const entries = this.current?.entries ?? [];
    // Moving the second entry up makes it the first one.
    const carry = entries[1]?.id === id ? carryOver(entries, entries[1]) : null;
    await this.command("Verschieben fehlgeschlagen", async () => {
      await applyCarryOver(carry);
      await unwrap(client.moveTimeplanUp({ body: { id } }));
    });
  }

  private async onMoveDown(e: Event) {
    const id = Number((e.currentTarget as HTMLElement).dataset.id);
    const entries = this.current?.entries ?? [];
    // Moving the first entry down makes the second one the first.
    const carry = entries[0]?.id === id ? carryOver(entries, entries[1]) : null;
    await this.command("Verschieben fehlgeschlagen", async () => {
      await applyCarryOver(carry);
      await unwrap(
        client.moveTimeplanDown({
          body: { id },
        }),
      );
    });
  }

  // ---------- Slots: acts and breaks of a start block ----------

  private onToggle(e: Event) {
    const id = Number((e.currentTarget as HTMLElement).dataset.id);
    const expanded = new Set(this.expanded);
    if (!expanded.delete(id)) {
      expanded.add(id);
    }
    this.expanded = expanded;
  }

  private expandAll() {
    this.expanded = new Set(
      this.current?.entries.filter((e) => e.kind === "acts").map((e) => e.id),
    );
  }

  private collapseAll() {
    this.expanded = new Set();
  }

  /** The predicted start block with this entry id. */
  private block(blockId: number) {
    return blockOf(this.current?.predictions.get(blockId));
  }

  /** `data-block` and `data-index` of the clicked or dragged-over element. */
  private slotTarget(e: Event) {
    const { block, index } = (e.currentTarget as HTMLElement).dataset;
    return { blockId: Number(block), index: Number(index) };
  }

  /** Combines the two selected blocks; see `combine_blocks`. */
  private async combineSelected() {
    const { combineFirst: first_id, combineSecond: second_id } = this;
    if (first_id === null || second_id === null) {
      return;
    }
    await this.command("Kombinieren fehlgeschlagen", async () => {
      await unwrap(client.combineBlocks({ body: { first_id, second_id } }));
    });
    this.combineFirst = null;
    this.combineSecond = null;
  }

  /** Sets a block's complete order; see `set_block_order`. */
  private async setOrder(blockId: number, slots: SlotInput[]) {
    await this.command("Umplanen fehlgeschlagen", async () => {
      await unwrap(
        client.setBlockOrder({
          body: { timeplan_id: blockId, slots },
        }),
      );
    });
  }

  /**
   * Moves slot `index` of block `from` to just before `to` of block `target`
   * (the same or another block; `to` may be the block's length for its end).
   */
  private async moveSlot(
    from: number,
    index: number,
    target: number,
    to: number,
  ) {
    const source = this.block(from);
    const slot = source?.slots[index];
    if (!source || !slot) {
      return;
    }
    if (from === target) {
      const slots = source.slots.map(slotInput);
      const [moved] = slots.splice(index, 1);
      const at = to > index ? to - 1 : to;
      if (at === index) {
        return;
      }
      slots.splice(at, 0, moved);
      await this.setOrder(target, slots);
      return;
    }
    // Breaks stay in their block; starts leave the old one by themselves.
    const destination = this.block(target);
    if ("Break" in slot || !destination) {
      return;
    }
    const slots = destination.slots.map(slotInput);
    slots.splice(to, 0, slotInput(slot));
    await this.setOrder(target, slots);
  }

  private onSlotMove(e: Event) {
    const { blockId, index } = this.slotTarget(e);
    const to = (e.currentTarget as HTMLElement).dataset.to;
    const length = this.block(blockId)?.slots.length ?? 0;
    this.moveSlot(blockId, index, blockId, to === "end" ? length : Number(to));
  }

  private onMoveToBlock(e: Event) {
    const select = e.currentTarget as HTMLSelectElement;
    const { blockId, index } = this.slotTarget(e);
    const target = Number(select.value);
    select.value = "";
    if (!target) {
      return;
    }
    const length = this.block(target)?.slots.length ?? 0;
    this.moveSlot(blockId, index, target, length);
  }

  /** The start blocks a rerun can still run in. */
  private rerunTargets(data: Data) {
    return data.entries.filter((e) => {
      const item = data.predictions.get(e.id);
      return e.kind === "acts" && item && item.status !== "Ended";
    });
  }

  private async onRerun(e: Event) {
    const { blockId, index } = this.slotTarget(e);
    const data = this.current;
    const slot = this.block(blockId)?.slots[index];
    const start = slot && slotStart(slot);
    if (!data || !slot || !start) {
      return;
    }
    // The block it ran in, while open, else the next open one.
    const targets = this.rerunTargets(data);
    const ran = data.entries.findIndex((x) => x.id === blockId);
    const target =
      targets.find((x) => data.entries.indexOf(x) >= ran) ?? targets[0];
    if (!target) {
      this.error = "Es gibt keinen offenen Startblock für eine Wiederholung.";
      return;
    }
    const act = "Act" in slot && data.acts.get(slot.Act.id);
    this.error = "";
    this.rerunDraft = {
      start:
        "Finalist" in slot
          ? {
              Finalist: {
                heat_id: slot.Finalist.heat_id,
                number: slot.Finalist.number,
              },
            }
          : { Act: { act_id: start.id } },
      who: act ? actParticipantsLabel(act) : startName(start),
      targetId: target.id,
    };
    await this.updateComplete;
    this.rerunDialog?.showModal();
  }

  private onRerunTarget(e: Event) {
    if (this.rerunDraft) {
      const targetId = Number((e.currentTarget as HTMLSelectElement).value);
      this.rerunDraft = { ...this.rerunDraft, targetId };
    }
  }

  private closeRerun() {
    this.rerunDraft = null;
  }

  private async scheduleRerun() {
    const draft = this.rerunDraft;
    if (!draft) {
      return;
    }
    this.closeRerun();
    await this.command("Wiederholung nicht eingeplant", async () => {
      await unwrap(
        client.scheduleRerun({
          body: { timeplan_id: draft.targetId, start: draft.start },
        }),
      );
      this.expanded = new Set(this.expanded).add(draft.targetId);
    });
  }

  private async onRemoveRerun(e: Event) {
    const id = Number((e.currentTarget as HTMLElement).dataset.rerun);
    if (!confirm("Wiederholung entfernen?")) {
      return;
    }
    await this.command("Entfernen fehlgeschlagen", async () => {
      await unwrap(client.removeRerun({ body: { id } }));
    });
  }

  private renderRerunDialog(data: Data) {
    const draft = this.rerunDraft;
    if (!draft) {
      return nothing;
    }
    return html`<dialog
      class="rerun"
      aria-labelledby="rerun-title"
      @close=${this.closeRerun}
    >
      <h2 id="rerun-title">Noch einmal starten</h2>
      <p>${draft.who} bekommt einen weiteren Start mit derselben Startnummer, am Ende des Blocks.</p>
      <label>
        Startblock
        <select class="inline" @change=${this.onRerunTarget}>
          ${repeat(
            this.rerunTargets(data),
            (entry) => entry.id,
            (entry) => html`<option
              value=${entry.id}
              ?selected=${entry.id === draft.targetId}
            >
              ${this.entryName(entry)}
            </option>`,
          )}
        </select>
      </label>
      <div class="buttons">
        <button class="btn" @click=${this.closeRerun}>Abbrechen</button>
        <button class="btn primary" @click=${this.scheduleRerun}>
          Einplanen
        </button>
      </div>
    </dialog>`;
  }

  private async onResetOrder(e: Event) {
    const { blockId } = this.slotTarget(e);
    const entry = this.current?.entries.find((x) => x.id === blockId);
    if (
      !entry ||
      !confirm(
        `Reihenfolge von „${this.entryName(entry)}“ zurücksetzen?\n\n` +
          "Der Block läuft wieder in der Startreihenfolge seiner Kategorie " +
          "oder seines Finales. Seine Pausen werden gelöscht, Starts aus " +
          "anderen Blöcken gehen dorthin zurück.",
      )
    ) {
      return;
    }
    await this.command("Zurücksetzen fehlgeschlagen", async () => {
      await unwrap(
        client.resetBlockOrder({
          body: { timeplan_id: blockId },
        }),
      );
    });
  }

  private async focusBreakDraft() {
    await this.updateComplete;
    this.breakLabelInput?.focus();
    this.breakLabelInput?.select();
  }

  private onAddBreak(e: Event) {
    const { blockId, index } = this.slotTarget(e);
    this.error = "";
    this.breakDraft = {
      blockId,
      id: null,
      index,
      label: "Einfahrzeit",
      duration: "5:00",
      state: this.stateId(DEFAULT_BREAK_STATE),
    };
    this.focusBreakDraft();
  }

  private onEditBreak(e: Event) {
    const { blockId, index } = this.slotTarget(e);
    const slot = this.block(blockId)?.slots[index];
    if (!slot || !("Break" in slot)) {
      return;
    }
    this.error = "";
    this.breakDraft = {
      blockId,
      id: slot.Break.id,
      index,
      label: slot.Break.label,
      duration: formatDuration(slot.Break.duration_seconds),
      state: slot.Break.info_board.id,
    };
    this.focusBreakDraft();
  }

  private async onDeleteBreak(e: Event) {
    const { blockId, index } = this.slotTarget(e);
    const block = this.block(blockId);
    const slot = block?.slots[index];
    if (!block || !slot || !("Break" in slot)) {
      return;
    }
    if (!confirm(`Pause „${slot.Break.label}“ löschen?`)) {
      return;
    }
    await this.setOrder(
      blockId,
      block.slots.filter((s) => s !== slot).map(slotInput),
    );
  }

  private onBreakInput(e: Event) {
    if (!this.breakDraft) {
      return;
    }
    const target = e.currentTarget as HTMLInputElement;
    const field = target.dataset.field as "label" | "duration";
    this.breakDraft = { ...this.breakDraft, [field]: target.value };
  }

  private onBreakKeydown(e: KeyboardEvent) {
    if (e.key === "Escape") {
      e.preventDefault();
      this.cancelBreak();
    } else if (e.key === "Enter" && !(e.target instanceof HTMLButtonElement)) {
      e.preventDefault();
      this.saveBreak();
    }
  }

  private cancelBreak() {
    this.breakDraft = null;
    this.error = "";
  }

  private async saveBreak() {
    const draft = this.breakDraft;
    const block = draft && this.block(draft.blockId);
    if (!draft || !block || this.busy) {
      return;
    }
    const label = draft.label.trim();
    const duration = parseDuration(draft.duration);
    if (!label || !duration) {
      this.error = !label
        ? "Bitte eine Bezeichnung für die Pause eingeben."
        : "Bitte eine Dauer als m:ss (z. B. 5:00) oder in Sekunden eingeben.";
      return;
    }
    const pause = {
      Break: {
        id: draft.id,
        label,
        duration_seconds: duration,
        info_board_state_id: draft.state,
      },
    };
    const slots = block.slots.map((slot) =>
      "Break" in slot && slot.Break.id === draft.id ? pause : slotInput(slot),
    );
    if (draft.id === null) {
      slots.splice(draft.index, 0, pause);
    }
    await this.setOrder(draft.blockId, slots);
    if (!this.error) {
      this.breakDraft = null;
    }
  }

  // ---------- Drag and drop ----------

  private onDragStart(e: DragEvent) {
    const target = this.slotTarget(e);
    this.dragging = target;
    e.dataTransfer?.setData("text/plain", `${target.blockId}:${target.index}`);
    if (e.dataTransfer) {
      e.dataTransfer.effectAllowed = "move";
    }
  }

  private onDragEnd() {
    this.dragging = null;
    this.dropTarget = null;
  }

  /**
   * Where the dragged slot may go in block `blockId` when dropped before
   * `index`: not before started slots, breaks only within their block, and
   * not into ended blocks. `null` if nowhere.
   */
  private dropIndex(blockId: number, index: number) {
    const dragging = this.dragging;
    const item = this.current?.predictions.get(blockId);
    const block = blockOf(item);
    const source = dragging && this.block(dragging.blockId);
    const slot = source?.slots[dragging?.index ?? -1];
    if (!dragging || !item || !block || !slot || item.status === "Ended") {
      return null;
    }
    if (blockId !== dragging.blockId && "Break" in slot) {
      return null;
    }
    return Math.max(index, lockedCount(block));
  }

  private dragOver(e: DragEvent, blockId: number, index: number) {
    const target = this.dropIndex(blockId, index);
    if (target === null) {
      return;
    }
    e.preventDefault();
    if (e.dataTransfer) {
      e.dataTransfer.dropEffect = "move";
    }
    if (
      this.dropTarget?.blockId !== blockId ||
      this.dropTarget.index !== target
    ) {
      this.dropTarget = { blockId, index: target };
    }
  }

  private onSlotDragOver(e: DragEvent) {
    const { blockId, index } = this.slotTarget(e);
    const element = e.currentTarget as HTMLElement;
    const rect = element.getBoundingClientRect();
    // The lower half of a slot means "after it".
    const after =
      element.classList.contains("end-zone") ||
      e.clientY < rect.top + rect.height / 2
        ? 0
        : 1;
    this.dragOver(e, blockId, index + after);
  }

  /** Dropping on a block's row puts the slot at the block's end. */
  private onRowDragOver(e: DragEvent) {
    const blockId = Number((e.currentTarget as HTMLElement).dataset.id);
    this.dragOver(e, blockId, this.block(blockId)?.slots.length ?? 0);
  }

  private async onDrop(e: DragEvent) {
    e.preventDefault();
    const dragging = this.dragging;
    const target = this.dropTarget;
    this.dragging = null;
    this.dropTarget = null;
    if (!dragging || !target) {
      return;
    }
    await this.moveSlot(
      dragging.blockId,
      dragging.index,
      target.blockId,
      target.index,
    );
  }

  /** Runs a command, then reloads; failures end up in the error banner. */
  private async command(failure: string, run: () => Promise<unknown>) {
    if (this.busy) {
      return;
    }
    this.busy = true;
    this.error = "";
    try {
      await run();
      await this.data.run();
    } catch (error) {
      this.error = `${failure}: ${errorMessage(error)}`;
    } finally {
      this.busy = false;
    }
  }
}
