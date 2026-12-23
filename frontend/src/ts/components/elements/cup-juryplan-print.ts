import { css, html, LitElement, nothing } from "lit";
import { customElement, property } from "lit/decorators.js";
import { repeat } from "lit/directives/repeat.js";
import { resetStyles } from "../../styles/base";
import type { schemas } from "../../apiClient";
import {
  competitionName,
  formatDate,
  formatDateRange,
  formatDateTime,
  formatTime,
} from "../../utils";
import {
  publicJuryPlanMatrix,
  type PublicJuryPlanSection,
  type PublicJuryPlanSeat,
} from "../../public-juryplan";

/**
 * The printed Juryplan (#499): one A4 landscape table per day with three rows
 * (Technik, Performance, Abstieg) per block. Invisible on screen. Shared by
 * the public Juryplan and the admin view's print buttons.
 */
const printPage = new CSSStyleSheet();
// @page rules only work in the document's own styles, not in a shadow root.
// The named page leaves the rest of a printout (the global A4 portrait) alone.
printPage.replaceSync(`@media print {
  @page juryplan {
    size: A4 landscape;
    margin: 15mm;
    @bottom-right {
      content: "Seite " counter(page) " von " counter(pages);
      font-size: 8pt;
    }
  }
}`);

@customElement("cup-juryplan-print")
export default class CupJuryplanPrint extends LitElement {
  @property({ attribute: false }) sections: PublicJuryPlanSection[] = [];
  /** Its name, dates and location head the printout. */
  @property({ attribute: false })
  competition: schemas.SystemStatus["competition"] | null = null;
  /** Printed as "Stand ..." in the footer when given. */
  @property({ attribute: false }) publishedAt: string | null = null;

  static override styles = [
    resetStyles,
    css`
      :host {
        display: none;
      }
      @media print {
        :host {
          display: block;
          page: juryplan;
          color: var(--color-text);
          font-size: 9pt;
          line-height: 1.2;
          print-color-adjust: exact;
          -webkit-print-color-adjust: exact;
        }
        .print-header {
          display: flex;
          justify-content: space-between;
          align-items: flex-start;
          padding-bottom: 3mm;
        }
        .print-header h1 {
          margin: 0;
          font-size: 16pt;
        }
        .print-header div {
          text-align: right;
          font-size: 10pt;
        }
        .print-day + .print-day {
          break-before: page;
        }
        h2.day {
          margin: 0 0 2mm;
          font-size: 12pt;
          border-bottom: 0;
        }
        .matrix {
          width: 100%;
          table-layout: fixed;
          border-collapse: collapse;
        }
        .matrix th,
        .matrix td {
          padding: 1mm 1.5mm;
          border: 0.5pt solid var(--color-text);
          background: var(--color-surface);
          vertical-align: top;
          text-align: left;
          overflow-wrap: anywhere;
        }
        .matrix thead th {
          border-bottom: 2pt solid var(--color-text);
          font-size: 8pt;
        }
        .matrix .col-block {
          width: 30mm;
        }
        .matrix .col-task {
          width: 31mm;
        }
        .matrix .col-reserve {
          width: 30mm;
        }
        .matrix tbody.block {
          break-inside: avoid;
        }
        /* The thick line between blocks, through the Aufgabe column too. */
        .matrix tbody.block > tr:first-child > th,
        .matrix tbody.block > tr:first-child > td {
          border-top: 2pt solid var(--color-text);
        }
        .matrix .block-name span,
        .matrix .block-name strong {
          display: block;
        }
        .matrix .block-time {
          font-size: 11pt;
        }
        .matrix .task {
          font-weight: 700;
        }
        .matrix .judge,
        .matrix .club,
        .matrix .free {
          display: block;
        }
        .matrix b + .judge,
        .matrix b + .free {
          display: inline;
        }
        .matrix .club {
          font-size: 7pt;
          font-weight: 400;
        }
        .matrix .free {
          color: var(--color-text-muted);
          font-style: italic;
        }
        .matrix td.none {
          background: repeating-linear-gradient(
            45deg,
            var(--color-surface) 0,
            var(--color-surface) 1.2mm,
            var(--color-text) 1.2mm,
            var(--color-text) 1.4mm
          );
        }
        .stamp {
          position: fixed;
          bottom: 0;
          left: 0;
          margin: 0;
          font-size: 8pt;
        }
      }
    `,
  ];

  override connectedCallback() {
    super.connectedCallback?.();
    if (!document.adoptedStyleSheets.includes(printPage)) {
      document.adoptedStyleSheets = [...document.adoptedStyleSheets, printPage];
    }
  }

  /** `numbered`: a double jury's seat numbers aren't the column numbers. */
  private renderCell(seat: PublicJuryPlanSeat, numbered = false) {
    const label = numbered ? html`<b>${seat.label} </b>` : nothing;
    if (!seat.judgeName) {
      return html`${label}<span class="free">frei</span>`;
    }
    return html`${label}<span class="judge">${seat.judgeName}</span>${
      seat.clubName ? html`<span class="club">${seat.clubName}</span>` : nothing
    }`;
  }

  override render() {
    const days = publicJuryPlanMatrix(this.sections);
    const competition = this.competition;
    return html`<header class="print-header">
        <h1>Juryplan ${competitionName(competition)}</h1>
        <div>
          ${
            competition
              ? html`<div>
                  ${formatDateRange(competition.start_date, competition.end_date)}
                </div>`
              : nothing
          }
          <div>${competition?.location}</div>
        </div>
      </header>
      ${repeat(
        days,
        (day) => day.day ?? "",
        (day) => {
          const columns = Math.max(1, ...Object.values(day.seatCounts));
          return html`<section class="print-day">
            ${day.day ? html`<h2 class="day">${formatDate(day.day)}</h2>` : nothing}
            <table class="matrix">
              <thead>
                <tr>
                  <th class="col-block">Block</th>
                  <th class="col-task">Aufgabe</th>
                  ${Array.from(
                    { length: columns },
                    (_, i) => html`<th>${i + 1}</th>`,
                  )}
                  <th class="col-reserve">Ersatz</th>
                </tr>
              </thead>
              ${repeat(
                day.blocks,
                (block) => block.key,
                (block) => html`<tbody class="block">
                  ${repeat(
                    block.tasks,
                    (task) => task.key,
                    (task, index) => html`<tr>
                      ${
                        index === 0
                          ? html`<th class="block-name" rowspan="3" scope="rowgroup">
                              ${
                                block.startsAt
                                  ? html`<strong class="block-time"
                                      >${formatTime(block.startsAt)}</strong
                                    >`
                                  : nothing
                              }
                              <span>${block.name}</span>
                              ${
                                block.sessionLabel
                                  ? html`<span>${block.sessionLabel}</span>`
                                  : nothing
                              }
                              ${
                                block.doubleJury
                                  ? html`<span
                                      >Doppeljury mit
                                      ${block.doubleJury.join(", ")}</span
                                    >`
                                  : nothing
                              }
                              ${
                                block.blockTitle
                                  ? html`<span class="club">${block.blockTitle}</span>`
                                  : nothing
                              }
                            </th>`
                          : nothing
                      }
                      <th class="task" scope="row">${task.name}</th>
                      ${Array.from({ length: columns }, (_, i) => {
                        const cell = task.cells[i];
                        return cell?.kind === "seat"
                          ? html`<td>
                              ${this.renderCell(cell.seat, !!block.doubleJury)}
                            </td>`
                          : html`<td class="none"></td>`;
                      })}
                      <td class="reserve">
                        ${repeat(
                          task.reserves.filter((seat) => seat.judgeName),
                          (seat) => seat.label,
                          (seat) => html`<div>${this.renderCell(seat)}</div>`,
                        )}
                      </td>
                    </tr>`,
                  )}
                </tbody>`,
              )}
            </table>
          </section>`;
        },
      )}
      ${
        this.publishedAt
          ? html`<p class="stamp">Stand ${formatDateTime(this.publishedAt)}</p>`
          : nothing
      }`;
  }
}
