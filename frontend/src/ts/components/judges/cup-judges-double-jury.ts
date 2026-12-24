import { html, css, LitElement, nothing, type PropertyValues } from "lit";
import { customElement, property, query, state } from "lit/decorators.js";
import type { schemas } from "../../apiClient";
import {
  neededFor,
  sessionLabel,
  TASKS,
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
import { formatWeekday } from "../../jury-seats";
import { adminStyles } from "../../styles/admin";
import { iconStyles, resetStyles } from "../../styles/base";
import type CupBanner from "../ui/cup-banner.js";
import "../ui/cup-banner.js";
import type CupDialog from "../ui/cup-dialog.js";
import "../ui/cup-dialog.js";

type JuryUnit = schemas.JuryUnit;
type JudgeTask = schemas.JudgeTask;

/**
 * Creates or edits a double jury: the sessions of one day in seat order, and
 * per task what their seat numbers start after. Render it to open it; it
 * reports `save` with the command's body and `closed`. The page closes it with
 * `close()` once saved, so it stays open on a refusal, showing why.
 */
@customElement("cup-judges-double-jury")
export default class CupJudgesDoubleJury extends LitElement {
  static override styles = [
    resetStyles,
    iconStyles,
    adminStyles,
    css`
      cup-dialog {
        --dialog-width: 36rem;
      }

      cup-dialog h3 {
        margin-top: 0;
      }

      cup-dialog select {
        max-width: 100%;
      }

      cup-dialog .actions {
        display: flex;
        flex-wrap: wrap;
        gap: 0.5rem;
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
    `,
  ];

  @property({ attribute: false }) units: JuryUnit[] = [];
  /** The double jury to edit; without one, a new one. */
  @property({ attribute: false }) editId?: string;
  @property({ type: Boolean }) saving = false;
  @property({ attribute: false }) error: string | null = null;

  /** Starts from the units as they were when the dialog opened. */
  @state() private draft?: DoubleJuryDraft;

  @query("cup-dialog") private dialog?: CupDialog;
  @query("cup-banner") private banner?: CupBanner;

  override willUpdate() {
    this.draft ??= draftFor(this.units, this.editId);
  }

  /** A failed save shows why, also the same reason a second time. */
  override async updated(changed: PropertyValues) {
    if (changed.get("saving") && !this.saving && this.error) {
      await this.banner?.updateComplete;
      this.banner?.scrollIntoView({ block: "nearest" });
    }
  }

  close = () => {
    this.dialog?.close();
  };

  override render() {
    const { draft, units } = this;
    if (!draft) {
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
    return html`<cup-dialog label="Doppeljury" @closed=${this.onClosed}>
      <h3>Doppeljury ${draft.id ? "bearbeiten" : "anlegen"}</h3>
      <p class="muted small">
        Durchgänge eines Tages an einem Tisch: ihre Platznummern laufen in
        dieser Reihenfolge weiter. Leere Felder zählen automatisch nach den
        benötigten Plätzen davor.
      </p>
      ${
        this.error
          ? html`<cup-banner tone="error">${this.error}</cup-banner>`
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
        <button class="btn" @click=${this.close}>Abbrechen</button>
      </div>
    </cup-dialog>`;
  }

  private onDoubleAdd(e: Event) {
    const select = e.target as HTMLSelectElement;
    if (this.draft && select.value) {
      this.draft = addMember(this.draft, select.value);
      select.value = "";
    }
  }

  private onDoubleMove(e: Event) {
    const { index, by } = (e.currentTarget as HTMLElement).dataset;
    this.draft = moveMember(this.draft!, Number(index), Number(by));
  }

  private onDoubleRemove(e: Event) {
    const { index } = (e.currentTarget as HTMLElement).dataset;
    this.draft = removeMember(this.draft!, Number(index));
  }

  private onDoubleOffset(e: Event) {
    const input = e.target as HTMLInputElement;
    this.draft = setOffset(
      this.draft!,
      Number(input.dataset.index),
      input.dataset.task as JudgeTask,
      input.value,
    );
  }

  private onClosed() {
    this.dispatchEvent(new CustomEvent("closed"));
  }

  private onDoubleSave() {
    this.dispatchEvent(
      new CustomEvent("save", { detail: doubleJuryBody(this.draft!) }),
    );
  }
}

declare global {
  interface HTMLElementTagNameMap {
    "cup-judges-double-jury": CupJudgesDoubleJury;
  }
}
