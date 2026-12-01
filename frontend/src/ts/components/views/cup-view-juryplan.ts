import { css, html, LitElement, nothing } from "lit";
import { customElement } from "lit/decorators.js";
import { consume } from "@lit/context";
import { repeat } from "lit/directives/repeat.js";
import { Task } from "@lit/task";
import { ApiError, errorMessage, unwrap } from "../../api";
import { client, type schemas } from "../../apiClient";
import { systemStatusContext } from "../../contexts/systemStatus";
import { iconStyles, resetStyles } from "../../styles/base";
import {
  competitionLogo,
  competitionName,
  formatDate,
  formatDateRange,
  formatDateTime,
  formatTime,
} from "../../utils";
import {
  juryPlanUnavailableText,
  publicJuryPlanMatrix,
  publicJuryPlanSections,
  type PublicJuryPlanSeat,
} from "../../public-juryplan";

type PublicJuryPlan = schemas.PublicJuryPlan;

/**
 * @page rules only work in the document's own styles (not inside a shadow
 * root) and the global print style sets A4 portrait, so the view adds these
 * while it is on the page.
 */
const printPage = new CSSStyleSheet();
printPage.replaceSync(`@media print {
  @page {
    size: A4 landscape;
    margin: 15mm;
    @bottom-right {
      content: "Seite " counter(page) " von " counter(pages);
      font-size: 8pt;
    }
  }
}`);

@customElement("cup-view-juryplan")
export default class CupViewJuryplan extends LitElement {
  @consume({ context: systemStatusContext, subscribe: true })
  systemStatus: schemas.SystemStatus | null = null;

  static override styles = [
    resetStyles,
    iconStyles,
    css`
      header {
        display: grid;
        background: var(--color-primary);
        padding: 2rem 0;
        color: var(--color-on-primary);
        grid-template-columns: 1fr 2fr;
        grid-template-rows: auto auto auto;
        grid-template-areas: "img h1" "img date" "img location";
        place-items: center start;
      }
      header img {
        grid-area: img;
        width: 100%;
        min-height: 0;
        height: 7rem;
        max-height: 7rem;
        object-fit: contain;
      }
      header h1 {
        grid-area: h1;
        margin: 0;
        font-size: 2rem;
        text-align: center;
      }
      header .date {
        grid-area: date;
        text-align: right;
      }
      header .location {
        grid-area: location;
        text-align: right;
      }
      main {
        max-width: 1800px;
        margin: 0 auto;
        padding: 2rem;
        display: flex;
        flex-direction: column;
        gap: 1rem;
      }
      main nav a {
        display: inline-block;
        padding: 0.5rem;
      }
      h2.day {
        border-bottom: 2px solid currentColor;
      }
      .category {
        min-width: 0;
      }
      .category h3 {
        margin-bottom: 0.5rem;
      }
      .plan-table {
        width: 100%;
        table-layout: fixed;
        border-collapse: collapse;
      }
      .plan-table th,
      .plan-table td {
        padding: 0.5rem;
        border-bottom: 1px solid var(--color-border);
        vertical-align: middle;
      }
      .plan-table tbody tr:nth-child(odd) td,
      .plan-table tbody tr:nth-child(odd) th {
        background: var(--color-surface-2);
      }
      .task-name {
        width: 11rem;
        text-align: left;
      }
      .seat-list {
        display: grid;
        grid-template-columns: repeat(auto-fit, minmax(6.5rem, 1fr));
        gap: 0.375rem;
      }
      .seat {
        display: flex;
        align-items: center;
        min-width: 0;
        border: 1px solid var(--color-border);
        border-radius: 0.375rem;
        background: var(--color-surface-2);
        overflow: hidden;
      }
      .seat-label {
        align-self: stretch;
        display: inline-grid;
        place-items: center;
        min-width: 2rem;
        padding: 0.25rem;
        background: var(--color-primary-strong);
        color: var(--color-on-primary-strong);
        font-size: 0.75rem;
        font-weight: 700;
      }
      .judge-name {
        min-width: 0;
        padding: 0.25rem 0.5rem;
        overflow-wrap: anywhere;
      }
      .muted {
        color: var(--color-text-muted);
      }
      .print {
        display: none;
      }
      .error {
        color: var(--color-error-strong);
      }
      @media print {
        :host {
          background: var(--color-surface);
          color: var(--color-text);
          print-color-adjust: exact;
          -webkit-print-color-adjust: exact;
        }
        .no-print,
        header img {
          display: none !important;
        }
        header {
          display: grid;
          grid-template-columns: 1fr auto;
          grid-template-areas: "h1 date" "h1 location";
          background: none;
          color: var(--color-text);
          padding: 0 0 3mm;
          place-items: start;
        }
        header h1 {
          text-align: left;
          font-size: 16pt;
        }
        header .date,
        header .location {
          font-size: 10pt;
        }
        main {
          max-width: none;
          padding: 0;
          display: block;
        }
        .screen {
          display: none;
        }
        .print {
          display: block;
          font-size: 9pt;
          line-height: 1.2;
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
          width: 26mm;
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
      @media (max-width: 720px) {
        header {
          padding: 1.25rem 0.75rem;
        }
        main {
          padding: 1rem 0.75rem;
        }
        .plan-table,
        .plan-table tbody,
        .plan-table tr,
        .plan-table th,
        .plan-table td {
          display: block;
          width: 100%;
        }
        .plan-table tr {
          border-bottom: 1px solid var(--color-border);
        }
        .plan-table th,
        .plan-table td {
          border-bottom: 0;
        }
        .task-name {
          width: auto;
        }
      }
    `,
  ];

  override connectedCallback() {
    super.connectedCallback?.();
    document.adoptedStyleSheets = [...document.adoptedStyleSheets, printPage];
  }

  override disconnectedCallback() {
    super.disconnectedCallback?.();
    document.adoptedStyleSheets = document.adoptedStyleSheets.filter(
      (sheet) => sheet !== printPage,
    );
  }

  plan = new Task(this, {
    args: () => [],
    task: async (): Promise<PublicJuryPlan> => unwrap(client.juryplan()),
  });

  override render() {
    const competition = this.systemStatus?.competition;
    return html`<header>
        <img src=${competitionLogo()} />
        <h1>Juryplan ${competitionName(competition)}</h1>
        <span class="date"
          >${
            competition
              ? formatDateRange(competition.start_date, competition.end_date)
              : nothing
          }</span
        >
        <span class="location">${competition?.location}</span>
      </header>
      <main>
        <nav class="no-print">
          <a href="/">Zurück zum Anmeldetool</a>
          <a href="https://freestyle-cup.nrw/"
            >Zurück zur Veranstaltungsseite</a
          >
        </nav>
        ${this.plan.render({
          pending: () => html`<p>Lädt…</p>`,
          error: (error) =>
            error instanceof ApiError && error.status === 403
              ? html`<p>${juryPlanUnavailableText}</p>`
              : html`<p class="error">
                  Juryplan konnte nicht geladen werden: ${errorMessage(error)}
                </p>`,
          complete: (plan) => this.renderPlan(plan),
        })}
      </main>
    `;
  }

  private renderPlan(plan: PublicJuryPlan) {
    const sections = publicJuryPlanSections(plan.assignments, plan.sessions);
    return html`<div class="screen">${this.renderScreen(sections)}</div>
      <div class="print">${this.renderPrint(plan, sections)}</div>`;
  }

  private renderCell(seat: PublicJuryPlanSeat) {
    if (!seat.judgeName) {
      return html`<span class="free">frei</span>`;
    }
    return html`<span class="judge">${seat.judgeName}</span>${
      seat.clubName ? html`<span class="club">${seat.clubName}</span>` : nothing
    }`;
  }

  /** The A4 landscape matrix: one table per day, three rows per block. */
  private renderPrint(
    plan: PublicJuryPlan,
    sections: ReturnType<typeof publicJuryPlanSections>,
  ) {
    const days = publicJuryPlanMatrix(sections);
    if (!sections.length) {
      return nothing;
    }
    return html`${repeat(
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
                          ? html`<td>${this.renderCell(cell.seat)}</td>`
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
        plan.published_at
          ? html`<p class="stamp">Stand ${formatDateTime(plan.published_at)}</p>`
          : nothing
      }`;
  }

  private renderScreen(sections: ReturnType<typeof publicJuryPlanSections>) {
    const days = new Map<string, typeof sections>();
    for (const section of sections) {
      const day = section.day ?? "";
      const items = days.get(day) ?? [];
      items.push(section);
      days.set(day, items);
    }
    return html`${
      sections.length
        ? repeat(
            [...days.entries()],
            ([day]) => day,
            ([day, items]) => html`
              ${day ? html`<h2 class="day">${formatDate(day)}</h2>` : nothing}
              ${repeat(
                items,
                (section) => section.key,
                (section) => html`<section class="category">
                  <h3>
                    ${section.name}${
                      section.sessionLabel
                        ? html` · ${section.sessionLabel}`
                        : nothing
                    }
                  </h3>
                  ${
                    section.blockTitle
                      ? html`<p class="muted">
                        ${section.blockTitle}${
                          section.startsAt
                            ? html` · ${formatTime(section.startsAt)} Uhr`
                            : nothing
                        }
                      </p>`
                      : nothing
                  }
                  <table class="plan-table">
                    <tbody>
                      ${repeat(
                        section.tasks,
                        (task) => task.key,
                        (task) => html`<tr>
                          <th class="task-name">${task.name}</th>
                          <td>
                            ${
                              task.seats.length
                                ? html`<div class="seat-list">
                                    ${repeat(
                                      task.seats,
                                      (seat) => seat.label,
                                      (seat) => html`<div class="seat">
                                        <span class="seat-label">${seat.label}</span>
                                        <span class="judge-name"
                                          >${seat.judgeName ?? (seat.reserve ? "–" : "frei")}</span
                                        >
                                      </div>`,
                                    )}
                                  </div>`
                                : html`<span class="muted">—</span>`
                            }
                          </td>
                        </tr>`,
                      )}
                    </tbody>
                  </table>
                </section>`,
              )}
            `,
          )
        : html`<p>Keine Einteilungen veröffentlicht.</p>`
    }`;
  }
}
