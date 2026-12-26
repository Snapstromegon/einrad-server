import { css, html, LitElement, nothing } from "lit";
import { customElement, property, query, state } from "lit/decorators.js";
import { live } from "lit/directives/live.js";
import { TASKS, taskLabels, taskNames } from "../../jury";
import {
  canTake,
  chooseSeat,
  fillSeats,
  type MergeJudge,
  type MergeTarget,
  mergeBody,
  type Seating,
  seatKey,
  unseated,
} from "../../jury-merge";
import type { Seat } from "../../jury-seats";
import { adminStyles } from "../../styles/admin";
import { iconStyles, resetStyles } from "../../styles/base";
import { jurySeatStyles } from "../../styles/jury-seat";
import type CupDialog from "../ui/cup-dialog.js";
import "../ui/cup-dialog.js";

/** `detail` of `merge`: who keeps which seat, and who is dropped. */
export type MergeChoice = ReturnType<typeof mergeBody>;

/**
 * Chooses the jury of merged Durchgänge: every seat is a dropdown of everyone
 * assigned so far, filled one Durchgang after the other. Render it to open
 * it; it reports `merge` with the choice, and `closed`.
 */
@customElement("cup-judges-merge")
export default class CupJudgesMerge extends LitElement {
  static override styles = [
    resetStyles,
    iconStyles,
    adminStyles,
    jurySeatStyles,
    css`
      cup-dialog {
        --dialog-width: 72rem;
      }

      h4 {
        margin: 1rem 0 0.5rem;
      }

      .grid {
        display: grid;
        grid-template-columns: 2rem repeat(var(--cols), minmax(7rem, 1fr));
        gap: 0.4rem;
        margin-bottom: 0.75rem;
        overflow-x: auto;
      }

      .task-row {
        display: contents;
      }

      .seat .pick {
        display: flex;
        align-items: center;
        justify-content: space-between;
        min-height: 2.75rem;
      }

      .seat:hover .pick {
        background: var(--color-hover);
      }

      .seat:has(select:focus-visible) {
        outline: 2px solid var(--color-primary-strong);
        outline-offset: -1px;
      }

      /* The dropdown covers the whole seat, which shows its choice. */
      .seat select {
        position: absolute;
        inset: 0;
        width: 100%;
        height: 100%;
        /* Safari gives a native one its own height. */
        appearance: none;
        opacity: 0;
        cursor: pointer;
      }

      .dropped {
        padding: 0.5rem 0.75rem;
        border: 1px solid var(--color-warning-border);
        border-radius: 0.4rem;
      }

      .dropped ul {
        margin: 0.25rem 0 0;
        padding-left: 1.25rem;
      }

      /* The seat table's breakpoint. */
      @media (max-width: 720px) {
        .grid,
        .task-row {
          display: block;
        }
      }
    `,
  ];

  /** The merged Durchgänge as they were when the dialog opened. */
  @property({ attribute: false }) targets: MergeTarget[] = [];

  /** Per target; starts filled. */
  @state() private seatings?: Seating[];

  @query("cup-dialog") private dialog?: CupDialog;

  override willUpdate() {
    this.seatings ??= this.targets.map(fillSeats);
  }

  override render() {
    const grids = this.targets.map((t, index) => this.renderTarget(t, index));
    return html`<cup-dialog
      heading="Durchgänge zusammenführen"
      warning
      @closed=${this.onClosed}
    >
      <p>
        Wähle für jeden Platz, wer dort sitzen soll. Vorausgefüllt ist ein
        Durchgang nach dem anderen. Wer keinen Platz bekommt, verliert die
        Einteilung.
      </p>
      ${grids}
      <button slot="actions" class="btn" @click=${this.close}>Abbrechen</button>
      <button slot="actions" class="btn danger" @click=${this.onConfirm}>
        Zusammenführen
      </button>
    </cup-dialog>`;
  }

  private renderTarget(target: MergeTarget, index: number) {
    const seating = this.seatings![index];
    const left = unseated(target, seating);
    const rows = TASKS.map((task) => ({
      task,
      seats: target.seats.filter((seat) => seat.task === task),
    })).filter(({ seats }) => seats.length > 0);
    const widest = (reserve: boolean) =>
      Math.max(
        0,
        ...rows.map(
          ({ seats }) => seats.filter((s) => s.reserve === reserve).length,
        ),
      );
    const columns = widest(false);
    const reserves = widest(true);
    // Like the Juryplan: the reserves of every task start in one column.
    const cellsOf = (seats: Seat[], reserve: boolean, length: number) => {
      const mine = seats.filter((s) => s.reserve === reserve);
      return Array.from({ length }, (_, i) =>
        mine[i]
          ? this.renderSeat(target, index, mine[i], left)
          : html`<div class="seat" data-state="off" aria-hidden="true"></div>`,
      );
    };
    const grid = rows.map(
      ({ task, seats }) => html`<div class="task-row">
        <span class="letter"
          ><span class="l">${taskLabels[task]}</span
          ><span class="full">${taskNames[task]}</span></span
        >
        ${cellsOf(seats, false, columns)} ${cellsOf(seats, true, reserves)}
      </div>`,
    );
    const dropped = left.map(
      (j) => html`<li>${j.name} (${j.club}), ${j.from}</li>`,
    );
    const absent = target.absent.map(
      ({ name, club }) => html`<li>${name} (${club}), nur der Fehlvermerk</li>`,
    );
    return html`<h4>Durchgang ${target.name}</h4>
      <div class="grid" style="--cols: ${columns + reserves}">${grid}</div>
      <div class="dropped" role="status">
        ${
          dropped.length || absent.length
            ? html`<b>Ohne Platz, wird gelöscht:</b>
              <ul>
                ${dropped}${absent}
              </ul>`
            : "Alle haben einen Platz."
        }
      </div>`;
  }

  private renderSeat(
    target: MergeTarget,
    index: number,
    seat: Seat,
    left: MergeJudge[],
  ) {
    const key = seatKey(seat);
    const chosen = this.seatings![index].get(key);
    const judge = target.judges.find((j) => j.id === chosen);
    const option = (j: MergeJudge) => html`<option
      value=${j.id}
      .selected=${live(j.id === chosen)}
      ?disabled=${!canTake(j, seat.task)}
    >
      ${j.name} (${j.club}), ${j.from}
    </option>`;
    const waiting = left.map(option);
    const seated = target.judges.filter((j) => !left.includes(j)).map(option);
    return html`<label
      class="seat ${seat.reserve ? "reserve" : ""}"
      data-state=${judge ? "filled" : "free"}
    >
      <span class="tab">${seat.label}</span>
      <span class="pick">
        ${
          judge
            ? html`<span
                ><span class="name">${judge.name}</span>
                <span class="club">${judge.club}</span>
                <span class="club">bisher ${judge.from}</span></span
              >`
            : "frei"
        }
        <span aria-hidden="true">▾</span>
      </span>
      <select
        aria-label=${seat.label}
        data-target=${index}
        data-seat=${key}
        @change=${this.onChoose}
      >
        <option value="" .selected=${live(!judge)}>– frei –</option>
        ${
          waiting.length
            ? html`<optgroup label="Noch ohne Platz">
              ${waiting}
            </optgroup>`
            : nothing
        }
        <optgroup label="Schon auf einem Platz">${seated}</optgroup>
      </select>
    </label>`;
  }

  private onChoose(e: Event) {
    const select = e.target as HTMLSelectElement;
    const index = Number(select.dataset.target);
    this.seatings = this.seatings!.with(
      index,
      chooseSeat(
        this.targets[index],
        this.seatings![index],
        select.dataset.seat!,
        select.value || null,
      ),
    );
  }

  private onConfirm() {
    const detail = mergeBody(
      this.targets.map((target, i) => ({
        target,
        seating: this.seatings![i],
      })),
    );
    this.close();
    this.dispatchEvent(new CustomEvent<MergeChoice>("merge", { detail }));
  }

  private onClosed() {
    this.dispatchEvent(new CustomEvent("closed"));
  }

  private close() {
    this.dialog?.close();
  }
}

declare global {
  interface HTMLElementTagNameMap {
    "cup-judges-merge": CupJudgesMerge;
  }
}
