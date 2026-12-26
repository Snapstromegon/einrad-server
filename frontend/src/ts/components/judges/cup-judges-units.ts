import { css, html, LitElement, nothing } from "lit";
import {
  customElement,
  property,
  query,
  queryAll,
  state,
} from "lit/decorators.js";
import { keyed } from "lit/directives/keyed.js";
import { repeat } from "lit/directives/repeat.js";
import { unwrap } from "../../api";
import { client, type schemas } from "../../apiClient";
import {
  canSplit,
  closedReason,
  needBody,
  reserveBody,
  reserveFor,
  type SessionSplitBody,
  neededFor,
  sessionLabel,
  sessionsOf,
  sessionNumber,
  showsNeeded,
  MAX_SESSION_NUMBER,
  splitBlocker,
  splitBody,
  stillEdited,
  TASKS,
  taskLabels,
  taskNames,
  unitName,
} from "../../jury";
import {
  deletions,
  initialMerge,
  keeps,
  mergeAsks,
  type MergeRow,
  mergeRows,
  type MergeState,
  mergeSummary,
  toggleMerge,
} from "../../jury-merge";
import { type Seat, seatRow } from "../../jury-seats";
import { adminStyles } from "../../styles/admin";
import { iconStyles, resetStyles } from "../../styles/base";
import { cardTableStyles } from "../../styles/card-table";
import { formatDate } from "../../utils";
import type CupDialog from "../ui/cup-dialog.js";
import "../ui/cup-dialog.js";
import type { JuryChange } from "./jury-change";

type JuryUnit = schemas.JuryUnit;
type JuryUnitFields = schemas.JuryUnitFields;
type ClubJudge = schemas.ClubJudge;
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

/** The open question of a merge. */
interface Merging {
  body: SessionSplitBody;
  rows: MergeRow[];
  state: MergeState;
  /** The unit and plan the question is about. */
  unit: JuryUnit;
  assignments: JuryPlan["assignments"];
}

/**
 * The jury units (heats' Vorläufe and finals) judges register for: their
 * settings, the split into Durchgänge and the seats needed per Durchgang.
 * Commands run through the page's `change`, which reloads; `jury-status`
 * reports what a split did.
 */
@customElement("cup-judges-units")
export default class CupJudgesUnits extends LitElement {
  static override styles = [
    resetStyles,
    iconStyles,
    adminStyles,
    css`
      td input {
        width: 100%;
        min-width: 4em;
      }

      td input[type="number"] {
        width: 4.5em;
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

      .merge-seats {
        width: 100%;
        margin: 0.75rem 0;
        border-collapse: collapse;
      }

      .merge-seats :is(th, td) {
        padding: 0.25rem 0.5rem 0.25rem 0;
        border-bottom: 1px solid var(--color-border);
        text-align: left;
        vertical-align: top;
      }

      .merge-seats caption {
        padding-bottom: 0.25rem;
        text-align: left;
        font-weight: 600;
      }

      .merge-seats input {
        flex: none;
        width: auto;
        margin: 0.2em 0 0;
      }

      .merge-seats tr.moves td {
        background: var(--color-primary-soft);
      }

      cup-dialog {
        --dialog-width: 44rem;
      }

      .merge-seats label {
        display: flex;
        gap: 0.5rem;
        align-items: flex-start;
      }
    `,
    cardTableStyles,
  ];

  @property({ attribute: false }) units: JuryUnit[] = [];
  /**
   * For the keep list of a merge; unset until loaded, and no split can be
   * saved until then.
   */
  @property({ attribute: false }) judges?: ClubJudge[];
  @property({ attribute: false }) assignments?: JuryPlan["assignments"];
  @property({ attribute: false }) judgesFailed = false;
  @property({ type: Boolean }) saving = false;
  @property({ attribute: false }) change!: JuryChange;

  /** Id of the jury unit being edited, or null. */
  @state() private editing: string | null = null;
  @state() private draft: JuryUnitFields | null = null;
  /** Id of the unit whose Durchgänge panel is open, or null. */
  @state() private splitting: string | null = null;
  /** The panel's choice: group number (1-based) per category id. */
  @state() private choice = new Map<string, number>();
  /** Categories whose typed Durchgang number is not 1 to 9. */
  @state() private invalidChoice = new Set<string>();
  /** A split that merges Durchgänge with Einteilungen, awaiting the keep list. */
  @state() private merging: Merging | null = null;

  @queryAll(".merge-seats input")
  private mergeTicks!: NodeListOf<HTMLInputElement>;
  @query("cup-dialog") private dialog?: CupDialog;

  override willUpdate() {
    this.editing = stillEdited(this.editing, this.units);
  }

  override render() {
    return html`${this.renderMergeDialog()} ${this.renderUnits()}`;
  }

  private renderUnits() {
    return html`<section>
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
            this.units,
            (unit) => unit.id,
            (unit) =>
              this.editing === unit.id
                ? this.renderForm(unit)
                : this.renderRow(unit),
          )}
          ${
            this.units.length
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
    const blocker = splitBlocker(this.assignments, this.judgesFailed);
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

  /** A merge, seat by seat: who sits where afterwards, and who gets no seat. */
  private renderMergeDialog() {
    const merging = this.merging;
    if (!merging) {
      return nothing;
    }
    const { rows, state } = merging;
    const targets = [...new Set(rows.map((row) => row.target_index))];
    const merged = targets.map((i) => this.renderMergedSession(merging, i));
    const leftOut = rows
      .filter((row) => state.get(row.assignment_id)!.seat === null)
      .map(
        (row) => html`<tr>
          <td>${this.renderMergeTick(row, state)}</td>
          <td>${row.from}</td>
        </tr>`,
      );
    return html`<cup-dialog
      heading="Durchgänge zusammenführen"
      warning
      @closed=${this.onMergeClosed}
    >
      <p>
        So sitzt die Jury nach dem Zusammenführen. Wer abgewählt wird, verliert
        die Einteilung; frei werdende Plätze werden neu vergeben.
      </p>
      ${merged}
      ${
        leftOut.length
          ? html`<table class="merge-seats">
            <tbody>
              <tr>
                <th colspan="2">Ohne Platz, die Einteilung wird gelöscht</th>
              </tr>
              ${leftOut}
            </tbody>
          </table>`
          : nothing
      }
      <p role="status"><b>${mergeSummary(rows, state)}</b></p>
      <button slot="actions" class="btn" @click=${this.closeMerge}>
        Abbrechen
      </button>
      <button
        slot="actions"
        class="btn danger"
        ?disabled=${this.saving}
        @click=${this.onMergeConfirm}
      >
        Zusammenführen
      </button>
    </cup-dialog>`;
  }

  /** All seats of a merged Durchgang, as they are filled afterwards. */
  private renderMergedSession(
    { unit, body, rows, state, assignments }: Merging,
    index: number,
  ) {
    const { id, category_ids } = body.sessions[index];
    const target = sessionsOf(unit).find((s) => s.id === id);
    const session = { ...unit, ...target, id: "merged" };
    const rowById = new Map(
      rows
        .filter((row) => row.target_index === index)
        .map((row) => [row.assignment_id, row]),
    );
    const seated = assignments.flatMap((a) => {
      const seat = rowById.has(a.id) ? state.get(a.id)!.seat : null;
      return seat === null ? [] : [{ ...a, session_id: session.id, seat }];
    });
    const renderSeat = ({ label, assignment }: Seat) => {
      const row = assignment && rowById.get(assignment.id);
      return row
        ? html`<tr class=${row.stays ? "" : "moves"}>
            <td><b>${label}</b></td>
            <td>${this.renderMergeTick(row, state)}</td>
            <td>${row.from}</td>
          </tr>`
        : html`<tr class="muted">
            <td>${label}</td>
            <td colspan="2">frei</td>
          </tr>`;
    };
    const seats = TASKS.flatMap((task) =>
      seatRow(session, task, seated, 0),
    ).map(renderSeat);
    const names = sessionsOf(unit)
      .flatMap((s) => s.categories)
      .filter((c) => category_ids.includes(c.id))
      .map((c) => c.name);
    return html`<table class="merge-seats">
      <caption>
        Durchgang ${names.join(", ")}
      </caption>
      <thead>
        <tr>
          <th>Platz</th>
          <th>JurorIn</th>
          <th>Bisher</th>
        </tr>
      </thead>
      <tbody>
        ${seats}
      </tbody>
    </table>`;
  }

  private renderMergeTick(row: MergeRow, state: MergeState) {
    const { seat, blocked } = state.get(row.assignment_id)!;
    const reason =
      blocked === "absent"
        ? "Als fehlend vermerkt; der Vermerk wird gelöscht"
        : blocked === "duplicate"
          ? "Schon in diesem Durchgang eingeteilt"
          : blocked === "full"
            ? `Kein freier ${row.reserve ? "Ersatzplatz" : "Platz"} für ${taskNames[row.task]}; dafür jemand anderen abwählen`
            : null;
    // Seats change hands: a reused checkbox would keep the other one's tick.
    return keyed(
      row.assignment_id,
      html`<label
      ><input
        type="checkbox"
        .checked=${seat !== null}
        ?disabled=${blocked !== null}
        data-id=${row.assignment_id}
        @change=${this.onMergeToggle}
      />
      <span
        >${row.judge_name} (${row.club_name})${
          reason ? html`<br /><small class="muted">${reason}</small>` : nothing
        }</span
      ></label
    >`,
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
    const unit = this.units.find((u) => u.id === id);
    if (unit) {
      this.draft = fieldsOf(unit);
      this.editing = unit.id;
    }
  }

  private cancel() {
    this.editing = null;
  }

  private onSplitToggle(e: Event) {
    const id = (e.currentTarget as HTMLElement).dataset.unit!;
    if (this.splitting === id) {
      this.splitting = null;
      return;
    }
    const unit = this.units.find((u) => u.id === id);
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

  private async onSplitSave() {
    const unit = this.units.find((u) => u.id === this.splitting);
    const { judges, assignments } = this;
    if (!unit || !judges || !assignments) {
      return;
    }
    const body = splitBody(unit, this.choice);
    const rows = mergeRows(unit, body, assignments, judges);
    const state = initialMerge(rows);
    if (mergeAsks(rows)) {
      this.merging = { body, rows, state, unit, assignments };
      return;
    }
    await this.postSplit(body, state);
  }

  private async postSplit(body: SessionSplitBody, state: MergeState) {
    const result = await this.change(
      () =>
        unwrap(
          client.setJurySessions({
            body: {
              ...body,
              keep_assignments: keeps(state),
              delete_assignments: deletions(state),
            },
          }),
        ),
      "Durchgänge speichern",
    );
    if (result) {
      this.splitting = null;
      this.dispatchEvent(
        new CustomEvent("jury-status", {
          detail:
            result.moved || result.deleted
              ? `Durchgänge gespeichert: ${result.moved} Einteilung${result.moved === 1 ? "" : "en"} übernommen, ${result.deleted} gelöscht.`
              : "Durchgänge gespeichert.",
        }),
      );
    }
  }

  private async onMergeToggle(e: Event) {
    const merging = this.merging;
    if (!merging) {
      return;
    }
    const id = (e.target as HTMLElement).dataset.id!;
    this.merging = {
      ...merging,
      state: toggleMerge(merging.state, merging.rows, id),
    };
    // The row moved to another table: keep the focus on it.
    await this.updateComplete;
    [...this.mergeTicks].find((input) => input.dataset.id === id)?.focus();
  }

  private async onMergeConfirm() {
    const merging = this.merging;
    if (!merging) {
      return;
    }
    this.closeMerge();
    await this.postSplit(merging.body, merging.state);
  }

  private onMergeClosed() {
    this.merging = null;
  }

  private closeMerge() {
    this.dialog?.close();
    this.merging = null;
  }

  private async onNeededChange(e: Event) {
    const input = e.target as HTMLInputElement;
    const session = this.units
      .flatMap(sessionsOf)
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
    const session = this.units
      .flatMap(sessionsOf)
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

  private async save() {
    const draft = this.draft;
    if (!this.editing || !draft) {
      return;
    }
    await this.change(async () => {
      await unwrap(client.editJuryUnit({ body: draft }));
      this.editing = null;
    }, "Speichern");
  }
}

declare global {
  interface HTMLElementTagNameMap {
    "cup-judges-units": CupJudgesUnits;
  }
}
