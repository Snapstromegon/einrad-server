import { consume } from "@lit/context";
import { Task, TaskStatus } from "@lit/task";
import { css, html, LitElement, nothing } from "lit";
import { customElement, query, state } from "lit/decorators.js";
import { repeat } from "lit/directives/repeat.js";
import { isLinked } from "../../linked-judge";
import { errorMessage, unwrap } from "../../api";
import { client, type schemas } from "../../apiClient";
import {
  type SystemStatus,
  systemStatusContext,
} from "../../contexts/systemStatus";
import {
  ageOnStart,
  assignedDeployments,
  assignedLoad,
  canSplit,
  showsNeeded,
  coverage,
  closedReason,
  deleteIds,
  registrationNote,
  deploymentNote,
  initialKeep,
  judgeRegistrationEnd,
  keepIds,
  loadLabel,
  mergeRows,
  mergeSummary,
  type MergeRow,
  needBody,
  reserveBody,
  reserveFor,
  type KeepState,
  type SessionSplitBody,
  neededFor,
  sessionLabel,
  sessionsOf,
  sessionNumber,
  shownUnits,
  MAX_SESSION_NUMBER,
  splitBlocker,
  splitBody,
  TASKS,
  toggleKeep,
  taskLabels,
  taskNames,
  unitName,
} from "../../jury";
import {
  addMember,
  candidates,
  defaultOffsets,
  doubleJuryBody,
  type DoubleJuryDraft,
  draftFor,
  draftMembers,
  memberName,
  moveMember,
  removeMember,
  setOffset,
} from "../../double-jury";
import { finalInfos, planBlocks, rideIndex } from "../../jury-blocks";
import { formatWeekday, seatOutcomeMessage } from "../../jury-seats";
import { adminStyles } from "../../styles/admin";
import type {
  DoubleJuryDetail,
  SeatAbsentDetail,
  SeatAssignDetail,
  SeatClearDetail,
  SeatSubstituteDetail,
} from "../elements/cup-jury-seat-table";
import "../elements/cup-jury-seat-table";
import "../elements/cup-juryplan-print";
import { adminJuryPlanSections } from "../../public-juryplan";
import { iconStyles, resetStyles } from "../../styles/base";
import { formatDate, formatMoney } from "../../utils";

type JuryUnit = schemas.JuryUnit;
type JuryUnitFields = schemas.JuryUnitFields;
type ClubJudge = schemas.ClubJudge;
type ClubOverview = schemas.ClubOverview;
type JuryPlan = schemas.JuryPlan;
type JudgeTask = schemas.JudgeTask;
type JurySession = schemas.JurySession;
type NumberField =
  | "deployments"
  | "needed_technical"
  | "needed_performance"
  | "needed_dismounts"
  | "reserve_technical"
  | "reserve_performance"
  | "reserve_dismounts";

const fieldsOf = (unit: JuryUnit): JuryUnitFields => ({
  kind: unit.kind,
  id: unit.id,
  registrable: unit.registrable_setting,
  deployments: unit.deployments,
  needed_technical: unit.needed_technical,
  needed_performance: unit.needed_performance,
  needed_dismounts: unit.needed_dismounts,
  reserve_technical: unit.reserve_technical,
  reserve_performance: unit.reserve_performance,
  reserve_dismounts: unit.reserve_dismounts,
});

/**
 * Jury (/admin-judges): who can judge what, each club's jury obligation, the
 * judges and the jury units (heats' Vorlaufs and finals) they register for. Only reachable while the
 * jury registration is on.
 */
@customElement("cup-view-admin-judges")
export default class CupViewAdminJudges extends LitElement {
  static override styles = [
    resetStyles,
    iconStyles,
    adminStyles,
    css`
      .toolbar h1 {
        margin: 0 0.5rem 0 0;
      }

      td input {
        width: 100%;
        min-width: 4em;
      }

      td input[type="number"] {
        width: 4.5em;
      }

      td.name input {
        min-width: 14em;
      }

      td input.override {
        width: 4.5em;
      }

      .fifteen {
        color: var(--color-warning-strong);
      }

      section {
        margin-top: 1.5rem;
      }

      .split-panel {
        margin-top: 0.5rem;
        display: grid;
        gap: 0.4rem;
      }

      .split-panel .cat {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 0.25rem 0.5rem;
      }

      .split-panel input {
        width: 4rem;
        min-width: 0;
      }

      .need {
        display: flex;
        flex-wrap: wrap;
        gap: 0.25rem;
        margin-top: 0.25rem;
      }

      .need label {
        display: inline-flex;
        align-items: center;
        gap: 0.15rem;
      }

      td .need input[type="number"] {
        width: 3.5em;
        min-width: 0;
      }

      .members-list {
        list-style: none;
        padding: 0;
        display: grid;
        gap: 0.75rem;
      }

      .members-list .row {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 0.25rem 0.5rem;
      }

      .members-list .row b {
        flex: 1;
        min-width: 10rem;
        overflow-wrap: anywhere;
      }

      .members-list input {
        width: 4.5rem;
        min-width: 0;
      }

      .dialog select {
        max-width: 100%;
      }

      /* The merge question is a popover in the top layer, like the rider
         delete question: it must escape the table's overflow. */
      .dialog {
        position: fixed;
        inset: 0;
        margin: auto;
        width: 36rem;
        max-width: min(36rem, calc(100vw - 2rem));
        height: fit-content;
        max-height: calc(100vh - 2rem);
        overflow-y: auto;
        box-sizing: border-box;
        padding: 1.5rem;
        border: 1px solid var(--color-border);
        border-radius: 0.75rem;
        background: var(--color-surface);
        color: var(--color-text);
        box-shadow: 0 12px 48px var(--color-shadow);
      }

      /* ::backdrop cannot read custom properties everywhere: literal. */
      .dialog::backdrop {
        background: rgb(0 0 0 / 0.6); /* color-literal-ok */
      }

      .dialog h3 {
        margin-top: 0;
      }

      .dialog ul {
        list-style: none;
        padding: 0;
        margin: 0 0 1rem;
        display: grid;
        gap: 0.5rem;
      }

      .dialog li label {
        display: flex;
        gap: 0.5rem;
        align-items: flex-start;
      }

      .dialog .actions {
        display: flex;
        flex-wrap: wrap;
        gap: 0.5rem;
      }

      /* Phone (the seat table's breakpoint): the dense tables become cards,
         one per row, each cell labelled by its column's name. */
      @media (max-width: 720px) {
        table.cards,
        table.cards tbody,
        table.cards tr,
        table.cards td {
          display: block;
        }

        table.cards.fit {
          width: 100%;
        }

        /* The header row stays for screen readers only. */
        table.cards thead {
          position: absolute;
          width: 1px;
          height: 1px;
          overflow: hidden;
          clip-path: inset(50%);
        }

        table.cards tbody tr {
          margin-bottom: 0.5rem;
          padding: 0.25rem 0.5rem;
          border: 1px solid var(--color-border);
          border-radius: 0.5rem;
          background: var(--color-surface);
        }

        table.dense.cards tbody tr > td {
          display: flex;
          flex-wrap: wrap;
          align-items: center;
          justify-content: space-between;
          gap: 0.25rem 0.75rem;
          min-width: 0;
          border-bottom: 1px solid var(--color-border);
          background: transparent;
          white-space: normal;
          overflow-wrap: anywhere;
        }

        table.dense.cards tbody tr > td:last-child {
          border-bottom: 0;
        }

        table.cards td[data-label]::before {
          content: attr(data-label);
          flex: none;
          color: var(--color-text-muted);
          font-weight: 600;
        }

        table.dense.cards tbody tr > td.head {
          display: block;
          font-size: 1.1em;
        }

        table.dense.cards tbody tr > td.actions {
          width: auto;
          justify-content: flex-end;
        }

        table.cards .chips {
          display: flex;
          max-width: 100%;
          min-width: 0;
        }

        table.cards .chip {
          max-width: 100%;
          white-space: normal;
          border-radius: 0.75em;
        }

        table.cards select {
          max-width: 100%;
        }

        table.dense.cards tbody tr > td.empty {
          display: block;
        }

        table.cards td input[type="number"] {
          width: 4.5em;
          min-width: 0;
        }
      }

      /* "Juryplan drucken": only the plan; the seat table breaks pages per day. */
      @media print {
        .print-plan section:not(.plan-section),
        .print-plan > .toolbar,
        .print-plan .plan-section .toolbar {
          display: none;
        }
        /* The interactive grid gives way to the shared print matrix. */
        cup-jury-seat-table {
          display: none;
        }
      }
    `,
  ];

  /** Id of the jury unit being edited, or null. */
  @state() private editing: string | null = null;
  @state() private draft: JuryUnitFields | null = null;
  @state() private saving = false;
  @state() private error: string | null = null;
  @state() private search = "";
  /** Whether the Juryplan also shows the skipped Vorläufe. */
  @state() private showSkipped = false;
  /** While printing only the Juryplan. */
  @state() private printingPlan = false;
  /** Id of the unit whose Durchgänge panel is open, or null. */
  @state() private splitting: string | null = null;
  /** The panel's choice: group number (1-based) per category id. */
  @state() private choice = new Map<string, number>();
  /** Categories whose typed Durchgang number is not 1 to 9. */
  @state() private invalidChoice = new Set<string>();
  /** A split that merges Durchgänge with Einteilungen, awaiting the keep list. */
  @state() private merging: {
    body: SessionSplitBody;
    rows: MergeRow[];
    keep: KeepState;
  } | null = null;
  /** The double jury being created or edited in its dialog. */
  @state() private doubleDraft: DoubleJuryDraft | null = null;
  /** What the last split did (kept and deleted Einteilungen). */
  @state() private status: string | null = null;

  @query(".dialog") private dialog?: HTMLElement;
  @query(".error-banner") private errorBanner?: HTMLElement;

  override updated() {
    // The dialogs are popovers: open the one that is rendered.
    const dialog = this.dialog;
    if (dialog && !dialog.matches(":popover-open")) {
      dialog.showPopover();
    }
  }

  @consume({ context: systemStatusContext, subscribe: true })
  systemStatus: SystemStatus | null = null;

  private units = new Task(this, {
    args: () => [],
    task: () => unwrap(client.listJuryUnits()),
  });

  private judges = new Task(this, {
    args: () => [],
    task: () =>
      Promise.all([
        unwrap(client.listJudges()),
        unwrap(client.listClubs()),
        unwrap(client.listJuryPlan()),
      ]),
  });

  /**
   * Where riders ride, for the ride warnings (#385). Never rejects: without
   * the timeplan, acts or finals the feature is simply off.
   */
  private rides = new Task(this, {
    // Reruns whenever the page reloads its units or plan, so the warnings
    // are never staler than the rest of the page.
    args: () => [this.units.value, this.judges.value] as const,
    task: async ([units]) => {
      if (!units) {
        return null;
      }
      const [timeplan, acts, finals] = await Promise.all([
        unwrap(client.predictTimeplan()).catch(() => null),
        unwrap(client.listActs()).catch(() => null),
        unwrap(client.listFinals()).catch(() => null),
      ]);
      if (!timeplan || !acts) {
        return null;
      }
      const blocks = planBlocks(timeplan.items);
      const index = rideIndex(
        blocks,
        acts,
        finals ? finalInfos(finals, units) : [],
      );
      return { blocks, index };
    },
  });

  override render() {
    return html`<div class="page-pad ${this.printingPlan ? "print-plan" : ""}">
      <div class="toolbar">
        <h1>Jury</h1>
        ${this.renderKpis()}
      </div>
      ${
        this.systemStatus?.competition && !this.systemStatus.competition.jury
          ? html`<div class="warn-banner" role="status">
              Für diesen Wettkampf sind keine Jury-Regeln eingetragen
              (unter <a href="/admin-competition">Wettkampf</a>). Ohne sie gibt es
              keine Pflicht-Juryeinsätze und keine Jurygebühr; JurorInnen können
              trotzdem gemeldet und eingeteilt werden.
            </div>`
          : nothing
      }
      ${
        this.status
          ? html`<div class="ok-banner no-print" role="status">
              ${this.status}
            </div>`
          : nothing
      }
      ${this.renderMergeDialog()} ${this.renderDoubleJuryDialog()}
      ${
        this.error
          ? html`<div class="error-banner" role="alert">
              <span>${this.error}</span>
              <button
                class="icon-btn"
                title="Schließen"
                aria-label="Schließen"
                @click=${this.closeError}
              >
                close
              </button>
            </div>`
          : nothing
      }
      ${this.renderLoaded(
        this.units,
        "Vorläufe und Finals",
        (units) =>
          html`${this.renderJudgeSections(units)}
          ${this.renderUnits(units)}`,
      )}
    </div>`;
  }

  private renderKpis() {
    const [judges, clubs] = this.judges.value ?? [[], [], null];
    const trained = judges.filter((j) => j.is_trained).length;
    const withObligation = clubs.filter((c) => c.jury && c.jury.required > 0);
    const met = withObligation.filter((c) => c.jury!.missing === 0).length;
    return html`<div class="kpis">
      <span class="kpi"><b>${judges.length}</b> JurorInnen</span>
      <span class="kpi"><b>${trained}</b> geschult</span>
      <span class="kpi ${met < withObligation.length ? "bad" : "ok"}"
        ><b>${met}/${withObligation.length}</b> Vereine erfüllen die
        Pflicht</span
      >
    </div>`;
  }

  private renderJudgeSections(units: JuryUnit[]) {
    return this.renderLoaded(
      this.judges,
      "JurorInnen",
      ([judges, clubs, plan]) =>
        html`${this.renderPlan(units, judges, plan)}
        ${this.renderCoverage(units, judges)} ${this.renderClubs(clubs)}
        ${this.renderJudges(units, judges, plan)}`,
    );
  }

  /**
   * A task's content. While it reloads after a change, the last data stays,
   * so the page doesn't shrink and lose its scroll position; only the first
   * load shows a placeholder.
   */
  private renderLoaded<T>(
    task: Task<readonly unknown[], T>,
    what: string,
    complete: (value: T) => unknown,
  ) {
    if (task.value !== undefined) {
      return complete(task.value);
    }
    if (task.status === TaskStatus.ERROR) {
      return html`<div class="error-banner" role="alert">
        ${what} konnten nicht geladen werden: ${errorMessage(task.error)}
      </div>`;
    }
    return html`<p class="empty">Lade ${what} …</p>`;
  }

  /**
   * The Juryplan: the seat table (per Durchgang the seats T, P, A and their
   * judges), with the publish and print controls.
   */
  private renderPlan(units: JuryUnit[], judges: ClubJudge[], plan: JuryPlan) {
    const published = plan.published_at;
    // Clubs can change their judges until the judge deadline.
    const end = judgeRegistrationEnd(this.systemStatus?.competition);
    const tooEarly = !published && !!end && Date.now() <= Date.parse(end);
    const skipped = units.filter((unit) => unit.skipped).length;
    return html`<section class="plan-section">
      <div class="toolbar">
        <h2>Juryplan</h2>
        <span class="chip ${published ? "ok" : ""}"
          >${
            published
              ? `veröffentlicht ${formatDate(published)}`
              : "nur für Admins"
          }</span
        >
        <span class="spacer"></span>
        ${
          skipped
            ? html`<button
                class="btn small no-print"
                aria-pressed=${this.showSkipped}
                @click=${this.toggleSkipped}
              >
                Entfallene Vorläufe zeigen (${skipped})
              </button>`
            : nothing
        }
        <button
          class="btn small no-print"
          ?disabled=${this.saving}
          @click=${this.onDoubleNew}
        >
          Doppeljury anlegen
        </button>
        <button class="btn small no-print" @click=${this.printPlan}>
          <span class="material-icon">print</span> Juryplan drucken
        </button>
        <button
          class="btn small no-print ${published ? "" : "primary"}"
          title=${
            tooEarly && end
              ? `Erst nach dem Ende der Jury-Anmeldung (${formatDate(end)})`
              : ""
          }
          ?disabled=${this.saving || tooEarly}
          @click=${this.onPublishClick}
        >
          ${published ? "Zurückziehen" : "Juryplan veröffentlichen"}
        </button>
      </div>
      <p class="muted small no-print">
        Ein Klick auf einen Platz öffnet die Auswahl: zuerst die JurorInnen, die
        sich für Vorlauf oder Finale und Aufgabe gemeldet haben. Veröffentlicht
        sieht jeder Verein die Einteilung seiner JurorInnen; das geht erst nach
        dem Ende der Jury-Anmeldung${end ? ` (${formatDate(end)})` : ""}.
      </p>
      <cup-jury-seat-table
        .units=${units}
        .judges=${judges}
        .plan=${plan}
        .rides=${this.rides.value ?? null}
        .competition=${this.systemStatus?.competition ?? null}
        .showSkipped=${this.showSkipped}
        ?saving=${this.saving}
        @seat-assign=${this.onSeatAssign}
        @seat-clear=${this.onSeatClear}
        @seat-absent=${this.onSeatAbsent}
        @seat-substitute=${this.onSeatSubstitute}
        @double-jury-edit=${this.onDoubleEdit}
        @double-jury-dissolve=${this.onDoubleDissolve}
      ></cup-jury-seat-table>
      <cup-juryplan-print
        .sections=${adminJuryPlanSections(units, judges, plan, shownUnits(units, this.showSkipped))}
        .competition=${this.systemStatus?.competition ?? null}
        .publishedAt=${plan.published_at ?? null}
      ></cup-juryplan-print>
    </section>`;
  }

  /**
   * The needed judges per task of a Durchgang of a split unit: the unit's
   * count shows as placeholder, a value overrides it.
   */
  private renderNeeded(unit: JuryUnit, session: JurySession) {
    if (!showsNeeded(unit)) {
      return nothing;
    }
    const label = sessionLabel(unit, session);
    const overrides = {
      technical: session.override_technical,
      performance: session.override_performance,
      dismounts: session.override_dismounts,
    };
    const inputs = TASKS.map(
      (
        task,
      ) => html`<label title="${taskNames[task]}: benötigt, leer = ${neededFor(unit, task)} wie im Vorlauf/Finale"
          >${taskLabels[task]}
          <input
            type="number"
            min="0"
            inputmode="numeric"
            aria-label="${label}: ${taskNames[task]} benötigt"
            placeholder=${neededFor(unit, task)}
            .value=${overrides[task] == null ? "" : String(overrides[task])}
            data-session=${session.id}
            data-task=${task}
            ?disabled=${this.saving}
            @change=${this.onNeededChange}
          />
        </label>`,
    );
    const reserveOverrides = {
      technical: session.override_reserve_technical,
      performance: session.override_reserve_performance,
      dismounts: session.override_reserve_dismounts,
    };
    const reserveInputs = TASKS.map(
      (
        task,
      ) => html`<label title="${taskNames[task]}: Ersatz, leer = ${reserveFor(unit, task)} wie im Vorlauf/Finale"
          >${taskLabels[task]}
          <input
            type="number"
            min="0"
            inputmode="numeric"
            aria-label="${label}: ${taskNames[task]} Ersatz"
            placeholder=${reserveFor(unit, task)}
            .value=${reserveOverrides[task] == null ? "" : String(reserveOverrides[task])}
            data-session=${session.id}
            data-task=${task}
            ?disabled=${this.saving}
            @change=${this.onReserveChange}
          />
        </label>`,
    );
    return html`<div class="need no-print">
      <small class="muted">${label || "Durchgang"}</small> ${inputs}
      <small class="muted">Ersatz</small> ${reserveInputs}
    </div>`;
  }

  /** "Durchgänge": one select per category to group them. */
  private renderSplitPanel(unit: JuryUnit) {
    if (!canSplit(unit)) {
      return nothing;
    }
    const open = this.splitting === unit.id;
    const toggle = html`<button
      class="btn small no-print"
      aria-expanded=${open}
      data-unit=${unit.id}
      @click=${this.onSplitToggle}
    >
      Durchgänge
    </button>`;
    if (!open) {
      return html`<div class="no-print">${toggle}</div>`;
    }
    const inputs = sessionsOf(unit)
      .flatMap((session) => session.categories)
      .map(
        (category) => html`<label class="cat"
          ><span>${category.name}</span>
          <input
            type="number"
            inputmode="numeric"
            min="1"
            max=${MAX_SESSION_NUMBER}
            step="1"
            aria-label="Durchgang für ${category.name}"
            data-category=${category.id}
            .value=${String(this.choice.get(category.id) ?? "")}
            ?disabled=${this.saving}
            @input=${this.onChoiceChange}
          /></label
        >`,
      );
    const invalid = this.invalidChoice.size > 0;
    const blocker = this.splitBlocker();
    return html`<div class="no-print">${toggle}</div>
      <div class="split-panel no-print">
        <small class="muted"
          >Durchgang je Altersklasse (1–${MAX_SESSION_NUMBER}); gleiche Nummer
          = gleicher Durchgang.</small
        >
        ${inputs}
        ${
          invalid
            ? html`<small class="text-warn" role="alert"
              >Bitte für jede Altersklasse eine Zahl von 1 bis
              ${MAX_SESSION_NUMBER} eingeben.</small
            >`
            : nothing
        }
        ${
          blocker
            ? html`<small class="text-warn" role="alert">${blocker}</small>`
            : nothing
        }
        <div>
          <button
            class="btn small primary"
            data-unit=${unit.id}
            ?disabled=${this.saving || invalid || blocker !== null}
            @click=${this.onSplitSave}
          >
            Speichern
          </button>
        </div>
      </div>`;
  }

  /** The keep list of a merge: which Einteilungen move on, which are deleted. */
  private renderMergeDialog() {
    const merging = this.merging;
    if (!merging) {
      return nothing;
    }
    const { rows, keep } = merging;
    const items = rows.map((row) => {
      const state = keep.get(row.assignment_id);
      return html`<li>
        <label
          ><input
            type="checkbox"
            .checked=${state?.ticked ?? false}
            ?disabled=${state?.disabled ?? false}
            data-id=${row.assignment_id}
            @change=${this.onKeepToggle}
          />
          <span
            >${row.judge_name} (${row.club_name}) – ${taskNames[row.task]}, aus
            ${row.from}${
              state?.disabled
                ? html`<br /><small class="muted"
                      >${
                        row.absent
                          ? "Als fehlend vermerkt; der Vermerk wird gelöscht"
                          : "Schon im verbleibenden Durchgang eingeteilt"
                      }</small
                    >`
                : nothing
            }</span
          ></label
        >
      </li>`;
    });
    return html`<div
      class="dialog"
      popover="auto"
      @toggle=${this.onMergeToggle}
    >
      <h3>Durchgänge zusammenführen</h3>
      <p>
        Welche Einteilungen sollen im verbleibenden Durchgang bleiben? Die
        anderen werden gelöscht.
      </p>
      <ul>
        ${items}
      </ul>
      <p><b>${mergeSummary(rows, keep)}</b></p>
      <div class="actions">
        <button
          class="btn danger"
          ?disabled=${this.saving}
          @click=${this.onMergeConfirm}
        >
          Zusammenführen
        </button>
        <button class="btn" @click=${this.closeMerge}>Abbrechen</button>
      </div>
    </div>`;
  }

  /**
   * Create or edit a double jury: the sessions of one day in seat order, and
   * per task what their seat numbers start after.
   */
  private renderDoubleJuryDialog() {
    const draft = this.doubleDraft;
    const units = this.units.value;
    if (!draft || !units) {
      return nothing;
    }
    const members = draftMembers(units, draft);
    const defaults = defaultOffsets(units, draft);
    const rows = members.map(({ unit, session, offsets }, index) => {
      const name = memberName({ unit, session });
      // A task the Durchgang has no seats for has nothing to shift.
      const inputs = TASKS.filter((task) => neededFor(session, task) > 0).map(
        (task) => html`<label
          >${taskLabels[task]} nach
          <input
            type="number"
            min="0"
            inputmode="numeric"
            aria-label="${name}: ${taskNames[task]} zählt weiter nach Platz"
            placeholder=${defaults[index][task]}
            .value=${offsets[task]}
            data-index=${index}
            data-task=${task}
            @input=${this.onDoubleOffset}
          />
        </label>`,
      );
      return html`<li>
        <div class="row">
          <b>${index + 1}. ${unitName(unit)} ${sessionLabel(unit, session)}</b>
          <button
            class="btn small"
            aria-label="${name} nach vorne"
            data-index=${index}
            data-by="-1"
            ?disabled=${index === 0}
            @click=${this.onDoubleMove}
          >
            ↑
          </button>
          <button
            class="btn small"
            aria-label="${name} nach hinten"
            data-index=${index}
            data-by="1"
            ?disabled=${index === members.length - 1}
            @click=${this.onDoubleMove}
          >
            ↓
          </button>
          <button
            class="btn small"
            aria-label="${name} entfernen"
            data-index=${index}
            @click=${this.onDoubleRemove}
          >
            Entfernen
          </button>
        </div>
        <div class="row">${inputs}</div>
      </li>`;
    });
    const options = candidates(units, draft).map(
      ({ unit, session }) =>
        html`<option value=${session.id}>
          ${formatWeekday(session.day)} · ${unitName(unit)}
          ${sessionLabel(unit, session)}
        </option>`,
    );
    return html`<div
      class="dialog no-print"
      popover="auto"
      role="dialog"
      aria-label="Doppeljury"
      @toggle=${this.onDoubleToggle}
    >
      <h3>Doppeljury ${draft.id ? "bearbeiten" : "anlegen"}</h3>
      <p class="muted small">
        Durchgänge eines Tages an einem Tisch: ihre Platznummern laufen in
        dieser Reihenfolge weiter. Leere Felder zählen automatisch nach den
        benötigten Plätzen davor.
      </p>
      ${
        this.error
          ? html`<div class="error-banner" role="alert">${this.error}</div>`
          : nothing
      }
      <ol class="members-list">
        ${rows}
      </ol>
      <p>
        <select aria-label="Durchgang hinzufügen" @change=${this.onDoubleAdd}>
          <option value="">Durchgang hinzufügen …</option>
          ${options}
        </select>
      </p>
      <div class="actions">
        <button
          class="btn primary"
          ?disabled=${this.saving || draft.members.length < 2}
          @click=${this.onDoubleSave}
        >
          Speichern
        </button>
        <button class="btn" @click=${this.closeDouble}>Abbrechen</button>
      </div>
    </div>`;
  }

  /** Jury unit × task: trained (and untrained) judges against needed. */
  private renderCoverage(units: JuryUnit[], judges: ClubJudge[]) {
    const counts = coverage(units, judges, this.systemStatus?.competition);
    const needed = neededFor;
    const headers = TASKS.map(
      (task) =>
        html`<th class="num" title=${taskNames[task]}>${taskLabels[task]}</th>`,
    );
    const rows = units.map((unit) => {
      const count = counts.get(unit.id)!;
      const cells = TASKS.map((task) => {
        const { trained, untrained } = count[task];
        // Untrained people only count dismounts, so they fill "A" too.
        const available = task === "dismounts" ? trained + untrained : trained;
        const tone = available < needed(unit, task) ? "text-bad" : "text-ok";
        return html`<td
          class="num ${tone}"
          data-label=${taskNames[task]}
          title="${trained} geschult${untrained ? `, ${untrained} nicht geschult` : ""} · benötigt ${needed(unit, task)}"
        >
          ${available}/${needed(unit, task)}
        </td>`;
      });
      return html`<tr>
        <td class="head wrap">${unitName(unit)}</td>
        ${cells}
        <td
          class="num ${count.fifteen > 3 ? "fifteen" : ""}"
          data-label="15-jährig"
        >
          ${count.fifteen || ""}
        </td>
      </tr>`;
    });
    return html`<section>
      <h2>Wer kann was werten?</h2>
      <p class="muted small">
        Gemeldete JurorInnen je Vorlauf oder Finale und Aufgabe gegen die benötigten;
        für Abstiege zählen auch nicht geschulte. „15“: davon 15-jährig (höchstens
        drei je Wertungsklasse).
      </p>
      <table class="dense fit cards">
        <thead>
          <tr>
            <th>Vorlauf / Finale</th>
            ${headers}
            <th class="num" title="15-jährige JurorInnen">15</th>
          </tr>
        </thead>
        <tbody>
          ${rows}
        </tbody>
      </table>
    </section>`;
  }

  /** Per club: Küren, Pflicht, credited Einsätze (correctable) and the fee. */
  private renderClubs(clubs: ClubOverview[]) {
    const rows = clubs
      .filter((club) => club.jury)
      .map((club) => {
        const jury = club.jury!;
        return html`<tr>
          <td class="head wrap">${club.name}</td>
          <td class="num" data-label="Küren">${jury.acts}</td>
          <td class="num" data-label="Pflicht">${jury.required}</td>
          <td class="num" data-label="Gemeldet">${jury.registered}</td>
          <td class="num" data-label="Korrektur">
            <input
              class="override"
              type="number"
              min="0"
              step="1"
              placeholder="–"
              aria-label="Angerechnete Einsätze für ${club.name}"
              title="Leer: die gemeldeten Einsätze"
              data-club=${club.id}
              .value=${jury.credited_override?.toString() ?? ""}
              ?disabled=${this.saving}
              @change=${this.onOverrideChange}
            />
          </td>
          <td
            class="num ${jury.missing ? "text-bad" : "text-ok"}"
            data-label="Fehlend"
          >
            ${jury.missing}
          </td>
          <td class="num" data-label="Jurygebühr">${jury.fee ? formatMoney(jury.fee) : ""}</td>
        </tr>`;
      });
    return html`<section>
      <h2>Pflicht je Verein</h2>
      <table class="dense fit cards">
        <thead>
          <tr>
            <th>Verein</th>
            <th class="num">Küren</th>
            <th class="num">Pflicht</th>
            <th class="num" title="Von geschulten JurorInnen gemeldet">
              Gemeldet
            </th>
            <th
              class="num"
              title="Angerechnete Einsätze, ersetzt die gemeldeten (z. B. nach kurzfristiger Absage)"
            >
              Korrektur
            </th>
            <th class="num">Fehlend</th>
            <th class="num">Jurygebühr</th>
          </tr>
        </thead>
        <tbody>
          ${rows}
        </tbody>
      </table>
    </section>`;
  }

  /** All judges, filterable by club, name and unit. */
  private renderJudges(units: JuryUnit[], judges: ClubJudge[], plan: JuryPlan) {
    const load = assignedDeployments(units, plan.assignments);
    const byId = new Map(units.map((c) => [c.id, c]));
    const needle = this.search.trim().toLocaleLowerCase("de");
    const describe = (judge: ClubJudge) => {
      const tasks = new Map<string, string[]>();
      for (const r of judge.registrations) {
        tasks.set(r.unit_id, [
          ...(tasks.get(r.unit_id) ?? []),
          taskLabels[r.task],
        ]);
      }
      return [...tasks].map(([id, labels]) => ({
        id,
        // Closed, or the rider rides in the heat (#405): both stay and count.
        note:
          [
            ...new Set(
              judge.registrations
                .filter((r) => r.unit_id === id)
                .map((r) => registrationNote(r, byId.get(id))),
            ),
          ]
            .filter(Boolean)
            .join("; ") || null,
        text: `${byId.get(id) ? unitName(byId.get(id)!) : "?"}: ${labels.join("/")}`,
      }));
    };
    const shown = judges.filter((judge) =>
      `${judge.club_name} ${judge.firstname} ${judge.lastname} ${describe(judge)
        .map((d) => d.text)
        .join(
          " ",
        )} ${judge.unmapped_registrations.map((r) => r.old_unit).join(" ")} ${judge.note ?? ""}`
        .toLocaleLowerCase("de")
        .includes(needle),
    );
    const rows = shown.map((judge) => {
      const age = ageOnStart(judge.birthdate, this.systemStatus?.competition);
      const chips = [
        ...describe(judge).map(
          ({ id, note, text }) =>
            html`<span
              class="chip ${note ? "warn" : ""}"
              title=${note ? `${note}: der Einsatz zählt weiter, bitte neu zuteilen` : ""}
              >${text}${note ? html` ${this.renderMovePicker(units, judge, id)}` : nothing}</span
            >`,
        ),
        ...judge.unmapped_registrations.map(
          (r) =>
            html`<span
              class="chip warn"
              title="Aus einer alten Jury-Kategorie oder einem Vorlauf oder Finale, das es nicht mehr gibt; zählt erst, wenn sie zugeordnet ist"
              >${r.old_unit}: ${taskLabels[r.task]}
              ${this.renderResolvePicker(units, r.id)}</span
            >`,
        ),
      ];
      const l = assignedLoad(judge, load);
      return html`<tr>
        <td class="wrap" data-label="Verein">${judge.club_name}</td>
        <td class="head wrap">
          ${judge.lastname}, ${judge.firstname}${
            isLinked(judge)
              ? html` <span
                  class="chip"
                  title="Name und Geburtsdatum kommen von der FahrerIn"
                  >verknüpft</span
                >`
              : nothing
          }
        </td>
        <td class="num ${age === 15 ? "fifteen" : ""}" data-label="Alter">
          ${age ?? ""}
        </td>
        <td>
          ${
            judge.is_trained
              ? html`<span class="chip ok">geschult</span>`
              : html`<span class="chip warn">AbstiegszählerIn</span>`
          }
        </td>
        <td class="wrap" data-label="Wertet"><div class="chips">${chips}</div></td>
        <td
          class="num"
          data-label="Einsätze"
          title=${deploymentNote(judge)}
        >
          ${judge.counted_deployments}${
            deploymentNote(judge)
              ? html`<br /><small class="muted">${deploymentNote(judge)}</small>`
              : nothing
          }${
            l
              ? html`<br /><small
                    class=${l.over ? "text-warn" : "muted"}
                    title="Eingeteilte Einsätze im Juryplan"
                    >${loadLabel(l)}</small
                  >`
              : nothing
          }
        </td>
        <td data-label="Notiz">${judge.note ?? ""}</td>
      </tr>`;
    });
    return html`<section>
      <div class="toolbar">
        <h2>JurorInnen</h2>
        <span class="spacer"></span>
        <input
          class="inline no-print"
          type="search"
          placeholder="Suchen…"
          aria-label="JurorInnen suchen"
          .value=${this.search}
          @input=${this.onSearchInput}
        />
      </div>
      <table class="dense cards">
        <thead>
          <tr>
            <th>Verein</th>
            <th>Name</th>
            <th class="num" title="Am ersten Wettkampftag">Alter</th>
            <th></th>
            <th>Wertet</th>
            <th class="num" title="Juryeinsätze, die für den Verein zählen">
              Einsätze
            </th>
            <th>Notiz</th>
          </tr>
        </thead>
        <tbody>
          ${rows}
          ${
            shown.length
              ? nothing
              : html`<tr>
                  <td colspan="7" class="empty">
                    ${judges.length ? "Keine Treffer." : "Noch keine JurorInnen gemeldet."}
                  </td>
                </tr>`
          }
        </tbody>
      </table>
    </section>`;
  }

  /** The units a registration can move to: everything that takes registrations. */
  private moveOptions(units: JuryUnit[], exceptId?: string) {
    return units
      .filter((unit) => unit.registrable && unit.id !== exceptId)
      .map((unit) => html`<option value=${unit.id}>${unitName(unit)}</option>`);
  }

  /** Moves a judge's registrations of a skipped Vorlauf to another unit. */
  private renderMovePicker(
    units: JuryUnit[],
    judge: ClubJudge,
    fromId: string,
  ) {
    return html`<select
      class="no-print"
      aria-label="Anmeldungen von ${judge.firstname} ${judge.lastname} verschieben"
      data-judge=${judge.id}
      data-from=${fromId}
      ?disabled=${this.saving}
      @change=${this.onMoveChange}
    >
      <option value="" selected>verschieben nach …</option>
      ${this.moveOptions(units, fromId)}
    </select>`;
  }

  /** Assigns an unmapped registration (JURY-5) to a unit, or drops it. */
  private renderResolvePicker(units: JuryUnit[], id: number) {
    return html`<select
      class="no-print"
      aria-label="Alte Anmeldung zuordnen"
      data-id=${id}
      ?disabled=${this.saving}
      @change=${this.onResolveChange}
    >
      <option value="" selected>zuordnen …</option>
      ${this.moveOptions(units)}
      <option value="drop">verwerfen</option>
    </select>`;
  }

  private async onMoveChange(e: Event) {
    const select = e.target as HTMLSelectElement;
    const to = this.units.value?.find((unit) => unit.id === select.value);
    const from = this.units.value?.find(
      (unit) => unit.id === select.dataset.from,
    );
    if (!to || !from) {
      return;
    }
    const body = {
      judge_id: select.dataset.judge!,
      from_kind: from.kind,
      from_id: from.id,
      to_kind: to.kind,
      to_id: to.id,
    };
    await this.change(
      () => unwrap(client.moveJudgeRegistrations({ body })),
      "Verschieben",
    );
  }

  private async onResolveChange(e: Event) {
    const select = e.target as HTMLSelectElement;
    const id = Number(select.dataset.id);
    const unit = this.units.value?.find((u) => u.id === select.value);
    if (!select.value || (select.value !== "drop" && !unit)) {
      return;
    }
    const body = {
      id,
      unit: unit ? { kind: unit.kind, id: unit.id } : null,
    };
    await this.change(
      () => unwrap(client.resolveUnmappedRegistration({ body })),
      "Zuordnen",
    );
  }

  private renderUnits(units: JuryUnit[]) {
    return html`<section class="no-print">
      <div class="toolbar">
        <h2>Vorläufe und Finals</h2>
      </div>
      <p class="muted small">
        JurorInnen melden sich für den Vorlauf jeder Vorlaufklasse und für jedes
        Finale an und werden ihnen zugeteilt; Reihenfolge und Tag folgen dem
        Zeitplan. Ein Vorlauf zählt üblicherweise 2 Juryeinsätze, ein Finale 1.
        T, P und A sind die benötigten JurorInnen für Technik, Performance und
        Abstiege. „Ersatz“ sind die geplanten Ersatz-JurorInnen je Aufgabe (0:
        keine); sie sitzen auf Ersatzplätzen und springen ein, wenn jemand
        fehlt. Entfällt ein Vorlauf, nimmt er keine Anmeldungen mehr an; die
        schon gemeldeten zählen weiter.
      </p>
      <table class="dense fit cards">
        <thead>
          <tr>
            <th>Vorlauf / Finale</th>
            <th>Tag</th>
            <th title="Können JurorInnen sich anmelden?">Anmeldung</th>
            <th class="num" title="Juryeinsätze, für die es zählt">
              Einsätze
            </th>
            <th class="num" title="Benötigte JurorInnen Technik">T</th>
            <th class="num" title="Benötigte JurorInnen Performance">P</th>
            <th class="num" title="Benötigte AbstiegszählerInnen">A</th>
            <th class="num" title="Ersatz-JurorInnen Technik">Ersatz T</th>
            <th class="num" title="Ersatz-JurorInnen Performance">Ersatz P</th>
            <th class="num" title="Ersatz-AbstiegszählerInnen">Ersatz A</th>
            <th></th>
          </tr>
        </thead>
        <tbody>
          ${repeat(
            units,
            (unit) => unit.id,
            (unit) =>
              this.editing === unit.id
                ? this.renderForm(unit)
                : this.renderRow(unit),
          )}
          ${
            units.length
              ? nothing
              : html`<tr>
                  <td colspan="11" class="empty">
                    Noch keine Vorlaufklassen oder Finals.
                  </td>
                </tr>`
          }
        </tbody>
      </table>
    </section>`;
  }

  private renderRow(unit: JuryUnit) {
    const idle = this.editing === null && !this.saving;
    // Per Durchgang the needed counts that differ from the unit's.
    const needed = sessionsOf(unit).map((session) =>
      this.renderNeeded(unit, session),
    );
    return html`<tr>
      <td class="head wrap">
        <b>${unitName(unit)}</b>
        ${
          closedReason(unit)
            ? html`<br /><small class="text-warn">${closedReason(unit)}</small>`
            : nothing
        }
        ${this.renderSplitPanel(unit)} ${needed}
      </td>
      <td data-label="Tag">
        ${unit.day ? formatDate(unit.day) : html`<span class="muted">–</span>`}
      </td>
      <td data-label="Anmeldung">
        ${
          unit.registrable
            ? "offen"
            : html`<span class="muted"
                >${closedReason(unit)}</span
              >`
        }
      </td>
      <td class="num" data-label="Einsätze">${unit.deployments}</td>
      <td class="num" data-label="Technik">${unit.needed_technical}</td>
      <td class="num" data-label="Performance">${unit.needed_performance}</td>
      <td class="num" data-label="Abstiege">${unit.needed_dismounts}</td>
      <td class="num" data-label="Ersatz Technik">${unit.reserve_technical}</td>
      <td class="num" data-label="Ersatz Performance">${unit.reserve_performance}</td>
      <td class="num" data-label="Ersatz Abstiege">${unit.reserve_dismounts}</td>
      <td class="nowrap actions">
        <button
          class="icon-btn"
          title="Bearbeiten"
          aria-label="${unitName(unit)} bearbeiten"
          data-id=${unit.id}
          ?disabled=${!idle}
          @click=${this.onEditClick}
        >
          edit
        </button>
      </td>
    </tr>`;
  }

  private renderForm(unit: JuryUnit) {
    const draft = this.draft!;
    const number = (key: NumberField, label: string, short: string) =>
      html`<td class="num" data-label=${short}>
        <input
          type="number"
          min="0"
          step="1"
          required
          aria-label=${label}
          data-key=${key}
          .value=${String(draft[key])}
          @input=${this.onNumberInput}
        />
      </td>`;
    return html`<tr class="editing">
      <td class="head wrap"><b>${unitName(unit)}</b></td>
      <td data-label="Tag">
        ${unit.day ? formatDate(unit.day) : html`<span class="muted">–</span>`}
      </td>
      <td data-label="Anmeldung">
        <label>
          <input
            type="checkbox"
            aria-label="Anmeldung möglich"
            .checked=${draft.registrable}
            @change=${this.onRegistrableChange}
          />
          möglich
        </label>
      </td>
      ${number("deployments", "Einsätze", "Einsätze")}
      ${number("needed_technical", "Benötigte JurorInnen Technik", "Technik")}
      ${number("needed_performance", "Benötigte JurorInnen Performance", "Performance")}
      ${number("needed_dismounts", "Benötigte AbstiegszählerInnen", "Abstiege")}
      ${number("reserve_technical", "Ersatz-JurorInnen Technik", "Ersatz Technik")}
      ${number("reserve_performance", "Ersatz-JurorInnen Performance", "Ersatz Performance")}
      ${number("reserve_dismounts", "Ersatz-AbstiegszählerInnen", "Ersatz Abstiege")}
      <td class="nowrap actions">
        <button
          class="icon-btn primary"
          title="Speichern"
          aria-label="Speichern"
          ?disabled=${this.saving}
          @click=${this.save}
        >
          check
        </button>
        <button
          class="icon-btn"
          title="Abbrechen"
          aria-label="Abbrechen"
          ?disabled=${this.saving}
          @click=${this.cancel}
        >
          close
        </button>
      </td>
    </tr>`;
  }

  private async onPublishClick() {
    const published = !this.judges.value?.[2].published_at;
    await this.change(
      () => unwrap(client.setJuryPlanPublished({ body: { published } })),
      published ? "Veröffentlichen" : "Zurückziehen",
    );
  }

  private async onSeatAssign(e: CustomEvent<SeatAssignDetail>) {
    const { judgeId, sessionId, task, seat, reserve } = e.detail;
    const body = {
      judge_id: judgeId,
      session_id: sessionId,
      task,
      seat,
      reserve,
    };
    // Who sat there as far as this view knew; the server decides the outcome.
    const nameOf = (id: string | undefined) => {
      const judge = this.judges.value?.[0].find((j) => j.id === id);
      return judge ? `${judge.firstname} ${judge.lastname}` : null;
    };
    const occupant = this.judges.value?.[2].assignments.find(
      (a) =>
        a.session_id === sessionId &&
        a.task === task &&
        a.seat === seat &&
        a.reserve === reserve &&
        !a.absent,
    );
    const result = await this.change(
      () => unwrap(client.seatJudge({ body })),
      "Einteilen",
    );
    // Only when somebody else is affected; the picker said the rest before.
    const message =
      result &&
      seatOutcomeMessage(
        result.outcome,
        nameOf(judgeId) ?? "JurorIn",
        nameOf(occupant?.judge_id),
      );
    if (message) {
      this.status = message;
    }
  }

  private async onSeatClear(e: CustomEvent<SeatClearDetail>) {
    const body = {
      judge_id: e.detail.judgeId,
      session_id: e.detail.sessionId,
    };
    await this.change(
      () => unwrap(client.unassignJudge({ body })),
      "Entfernen",
    );
  }

  private async onSeatAbsent(e: CustomEvent<SeatAbsentDetail>) {
    const body = {
      assignment_id: e.detail.assignmentId,
      absent: e.detail.absent,
    };
    await this.change(
      () => unwrap(client.setAssignmentAbsent({ body })),
      e.detail.absent ? "Als fehlend markieren" : "Fehlt nicht mehr",
    );
  }

  private async onSeatSubstitute(e: CustomEvent<SeatSubstituteDetail>) {
    const body = {
      session_id: e.detail.sessionId,
      task: e.detail.task,
      seat: e.detail.seat,
    };
    await this.change(
      () => unwrap(client.substituteReserve({ body })),
      "Ersatz einsetzen",
    );
  }

  private onDoubleNew() {
    this.error = null;
    this.doubleDraft = draftFor(this.units.value ?? []);
  }

  private onDoubleEdit(e: CustomEvent<DoubleJuryDetail>) {
    this.error = null;
    this.doubleDraft = draftFor(this.units.value ?? [], e.detail.id);
  }

  private async onDoubleDissolve(e: CustomEvent<DoubleJuryDetail>) {
    const body = { id: e.detail.id };
    await this.change(
      () => unwrap(client.dissolveDoubleJury({ body })),
      "Auflösen",
    );
  }

  private onDoubleAdd(e: Event) {
    const select = e.target as HTMLSelectElement;
    if (this.doubleDraft && select.value) {
      this.doubleDraft = addMember(this.doubleDraft, select.value);
      select.value = "";
    }
  }

  private onDoubleMove(e: Event) {
    const { index, by } = (e.currentTarget as HTMLElement).dataset;
    this.doubleDraft = moveMember(this.doubleDraft!, Number(index), Number(by));
  }

  private onDoubleRemove(e: Event) {
    const { index } = (e.currentTarget as HTMLElement).dataset;
    this.doubleDraft = removeMember(this.doubleDraft!, Number(index));
  }

  private onDoubleOffset(e: Event) {
    const input = e.target as HTMLInputElement;
    this.doubleDraft = setOffset(
      this.doubleDraft!,
      Number(input.dataset.index),
      input.dataset.task as JudgeTask,
      input.value,
    );
  }

  /** The dialog stays open on a refusal, showing why. */
  private async onDoubleSave() {
    const body = doubleJuryBody(this.doubleDraft!);
    const saved = await this.change(
      () => unwrap(client.saveDoubleJury({ body })),
      "Doppeljury speichern",
    );
    if (saved) {
      this.closeDouble();
    }
  }

  private onDoubleToggle(e: Event) {
    if ((e as ToggleEvent).newState === "closed") {
      this.doubleDraft = null;
    }
  }

  private closeDouble() {
    if (this.dialog?.matches(":popover-open")) {
      this.dialog.hidePopover();
    }
    this.doubleDraft = null;
  }

  private onSplitToggle(e: Event) {
    const id = (e.currentTarget as HTMLElement).dataset.unit!;
    if (this.splitting === id) {
      this.splitting = null;
      return;
    }
    const unit = this.units.value?.find((u) => u.id === id);
    if (!unit) {
      return;
    }
    // Each category starts in the Durchgang it is in now.
    this.invalidChoice = new Set();
    this.choice = new Map(
      sessionsOf(unit).flatMap((session, i) =>
        session.categories.map((c): [string, number] => [c.id, i + 1]),
      ),
    );
    this.splitting = id;
  }

  private onChoiceChange(e: Event) {
    const input = e.target as HTMLInputElement;
    const id = input.dataset.category!;
    const number = sessionNumber(input.value);
    const invalid = new Set(this.invalidChoice);
    if (number === null) {
      invalid.add(id);
    } else {
      invalid.delete(id);
      this.choice = new Map(this.choice).set(id, number);
    }
    this.invalidChoice = invalid;
  }

  private splitBlocker() {
    return splitBlocker(
      this.judges.value,
      this.judges.status === TaskStatus.ERROR,
    );
  }

  private async onSplitSave() {
    const unit = this.units.value?.find((u) => u.id === this.splitting);
    const data = this.judges.value;
    if (!unit || !data) {
      return;
    }
    const [judges, , plan] = data;
    const body = splitBody(unit, this.choice);
    const rows = mergeRows(unit, body, plan.assignments, judges);
    if (rows.length) {
      this.merging = { body, rows, keep: initialKeep(rows) };
      return;
    }
    await this.postSplit(body, [], []);
  }

  private async postSplit(
    body: SessionSplitBody,
    keep_assignment_ids: string[],
    delete_assignment_ids: string[],
  ) {
    const result = await this.change(
      () =>
        unwrap(
          client.setJurySessions({
            body: { ...body, keep_assignment_ids, delete_assignment_ids },
          }),
        ),
      "Durchgänge speichern",
    );
    if (result) {
      this.splitting = null;
      this.status =
        result.moved || result.deleted
          ? `Durchgänge gespeichert: ${result.moved} Einteilung${result.moved === 1 ? "" : "en"} übernommen, ${result.deleted} gelöscht.`
          : "Durchgänge gespeichert.";
    }
  }

  private onKeepToggle(e: Event) {
    const merging = this.merging;
    if (!merging) {
      return;
    }
    const id = (e.target as HTMLElement).dataset.id!;
    this.merging = {
      ...merging,
      keep: toggleKeep(merging.keep, merging.rows, id),
    };
  }

  private async onMergeConfirm() {
    const merging = this.merging;
    if (!merging) {
      return;
    }
    this.closeMerge();
    await this.postSplit(
      merging.body,
      keepIds(merging.keep),
      deleteIds(merging.keep),
    );
  }

  /** `popover="auto"`: Escape and the backdrop cancel, the safe answer. */
  private onMergeToggle(e: Event) {
    if ((e as ToggleEvent).newState === "closed") {
      this.merging = null;
    }
  }

  private closeMerge() {
    const dialog = this.dialog;
    if (dialog?.matches(":popover-open")) {
      dialog.hidePopover();
    }
    this.merging = null;
  }

  private async onNeededChange(e: Event) {
    const input = e.target as HTMLInputElement;
    const session = this.units.value
      ?.flatMap(sessionsOf)
      .find((s) => s.id === input.dataset.session);
    if (!session) {
      return;
    }
    const body = needBody(
      session,
      input.dataset.task as JudgeTask,
      input.value,
    );
    await this.change(
      () => unwrap(client.editJurySession({ body })),
      "Benötigte JurorInnen speichern",
    );
  }

  private async onReserveChange(e: Event) {
    const input = e.target as HTMLInputElement;
    const session = this.units.value
      ?.flatMap(sessionsOf)
      .find((s) => s.id === input.dataset.session);
    if (!session) {
      return;
    }
    const body = reserveBody(
      session,
      input.dataset.task as JudgeTask,
      input.value,
    );
    await this.change(
      () => unwrap(client.editJurySession({ body })),
      "Ersatz speichern",
    );
  }

  private toggleSkipped() {
    this.showSkipped = !this.showSkipped;
  }

  private onSearchInput(e: InputEvent) {
    this.search = (e.target as HTMLInputElement).value;
  }

  /** Prints only the Juryplan, one page per day. */
  private async printPlan() {
    this.printingPlan = true;
    await this.updateComplete;
    window.print();
    this.printingPlan = false;
  }

  private async onOverrideChange(e: Event) {
    const input = e.target as HTMLInputElement;
    const deployments = input.value === "" ? null : Number(input.value);
    await this.change(
      () =>
        unwrap(
          client.setJuryDeploymentsOverride({
            body: { club_id: input.dataset.club!, deployments },
          }),
        ),
      "Korrektur",
    );
  }

  private onRegistrableChange(e: Event) {
    this.draft = {
      ...this.draft!,
      registrable: (e.target as HTMLInputElement).checked,
    };
  }

  private onNumberInput(e: InputEvent) {
    const input = e.target as HTMLInputElement;
    const key = input.dataset.key as NumberField;
    this.draft = { ...this.draft!, [key]: Number(input.value) };
  }

  private onEditClick(e: Event) {
    const id = (e.currentTarget as HTMLElement).dataset.id;
    const unit = this.units.value?.find((u) => u.id === id);
    if (unit) {
      this.draft = fieldsOf(unit);
      this.editing = unit.id;
    }
  }

  private cancel() {
    this.editing = null;
  }

  private closeError() {
    this.error = null;
  }

  private async save() {
    const draft = this.draft;
    if (!this.editing || !draft) {
      return;
    }
    await this.change(
      () => unwrap(client.editJuryUnit({ body: draft })),
      "Speichern",
    );
  }

  /** Runs a change, then reloads; a failure is shown above the table. */
  private async change<T>(
    run: () => Promise<T>,
    action: string,
  ): Promise<T | undefined> {
    this.saving = true;
    this.status = null;
    try {
      const result = await run();
      this.error = null;
      this.editing = null;
      this.draft = null;
      await Promise.all([this.units.run(), this.judges.run()]);
      return result;
    } catch (error) {
      this.error = `${action} fehlgeschlagen: ${errorMessage(error)}`;
      // The banner is at the top; the refusal may come from further down.
      void this.updateComplete.then(() =>
        this.errorBanner?.scrollIntoView?.({ block: "center" }),
      );
      // A refusal usually means the view was stale: show the current plan
      // before the next save is possible.
      await Promise.all([this.units.run(), this.judges.run()]);
      return undefined;
    } finally {
      this.saving = false;
    }
  }
}
