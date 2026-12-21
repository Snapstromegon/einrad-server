import { consume } from "@lit/context";
import { initialState, Task } from "@lit/task";
import { renderLoadingTask } from "../../task";
import { css, html, LitElement, nothing } from "lit";
import { customElement } from "lit/decorators.js";
import { repeat } from "lit/directives/repeat.js";
import { errorMessage, unwrap } from "../../api";
import { client } from "../../apiClient";
import {
  type SystemStatus,
  systemStatusContext,
} from "../../contexts/systemStatus";
import {
  type AwardSettings,
  type FinalAwards,
  finalAwards,
  type MedalCategory,
  PODIUM,
  type SheetRange,
  STICKERS_PER_SHEET,
  sheetsOf,
  sum,
  summarizeMedals,
  trophyList,
  withSheets,
} from "../../medals";
import { adminStyles } from "../../styles/admin";
import { iconStyles, resetStyles } from "../../styles/base";
import { lightColors } from "../../styles/theme";

const COLORS = ["Gold", "Silber", "Bronze"];

const sheetText = (row: SheetRange & { medals: number[] }) =>
  sum(row.medals) === 0
    ? ""
    : row.firstSheet === row.lastSheet
      ? row.firstSheet
      : `${row.firstSheet}–${row.lastSheet}`;

const trophyPlacesText = (settings: AwardSettings) =>
  settings.trophy_places === 1 ? "Platz 1" : `den Plätzen 1–${PODIUM}`;

@customElement("cup-view-admin-medals")
export default class CupViewAdminMedals extends LitElement {
  static override styles = [
    resetStyles,
    iconStyles,
    adminStyles,
    // The sheets are paper, light in dark mode too.
    lightColors(".sheet"),
    css`
      .toolbar h1 {
        margin: 0 0.5rem 0 0;
      }

      .sheets {
        display: grid;
        justify-content: center;
        gap: 0.75rem;
        padding: 0.75rem;
        background: var(--color-surface-2);
      }

      .sheet-label {
        color: var(--color-text-muted);
        font-size: 11px;
      }

      /* One A4 sticker sheet; the layout matches the sticker paper. */
      .sheet {
        display: grid;
        padding: 10.9mm 4.7mm 8mm;
        grid-template-columns: repeat(5, 1fr);
        grid-template-rows: repeat(13, 1fr);
        gap: 0 2.5mm;
        width: 210mm;
        height: 297mm;
        background: var(--color-surface);
        color: var(--color-text);
        box-shadow: 0 1px 4px var(--color-shadow);
        break-inside: avoid;
      }

      .sticker {
        padding: 2mm;
        border-radius: 2.5mm;
        display: grid;
        place-items: center;
        font-weight: bold;
        font-size: 1rem;
        line-height: 1.2;
        text-align: center;
        text-wrap: balance;
        outline: 1px dashed var(--color-border);
        outline-offset: -1px;
      }

      @media print {
        .sheets {
          display: block;
          padding: 0;
          background: none;
        }

        .sheet {
          width: auto;
          height: 100vh;
          box-shadow: none;
          break-after: page;
        }

        .sheet:last-child {
          break-after: auto;
        }

        .sticker {
          outline: none;
        }
      }
    `,
  ];

  @consume({ context: systemStatusContext, subscribe: true })
  systemStatus: SystemStatus | null = null;

  private data = new Task(this, {
    // Primitives, so a status refresh with the same settings doesn't reload.
    args: () =>
      [
        this.systemStatus?.competition?.trophy_places,
        this.systemStatus?.competition?.trophy_winners_get_medal,
        this.systemStatus?.competition?.replacements_get_medal,
        this.systemStatus?.competition?.finals_get_certificates,
      ] as const,
    task: async ([
      trophy_places,
      trophy_winners_get_medal,
      replacements_get_medal,
      finals_get_certificates,
    ]) => {
      if (
        trophy_places === undefined ||
        trophy_winners_get_medal === undefined ||
        replacements_get_medal === undefined ||
        finals_get_certificates === undefined
      ) {
        return initialState;
      }
      const settings = {
        trophy_places,
        trophy_winners_get_medal,
        replacements_get_medal,
        finals_get_certificates,
      };
      const [categories, startlist, finals] = await Promise.all([
        unwrap(client.listCategories()),
        unwrap(client.startlist()),
        unwrap(client.listFinals()),
      ]);
      const summary = withSheets(
        summarizeMedals(categories, startlist, settings),
      );
      const finalRows = withSheets(
        finalAwards(finals, settings),
        sum(summary.map((c) => sum(c.medals))),
      );
      return {
        settings,
        summary,
        finals: finalRows,
        sheets: sheetsOf([...summary, ...finalRows]),
      };
    },
  });

  override render() {
    const pending = () => html`<p class="page-pad empty">Lade Startliste …</p>`;
    return renderLoadingTask(this.data, {
      initial: pending,
      pending,
      error: (error) =>
        html`<div class="page-pad">
          <div class="error-banner" role="alert">
            <span
              >Startliste konnte nicht geladen werden:
              ${errorMessage(error)}</span
            >
            <button class="btn small" @click=${this.reload}>
              Erneut laden
            </button>
          </div>
        </div>`,
      complete: (data) =>
        html`${this.renderSummary(data)}
          <div class="sheets">
            ${repeat(
              data.sheets,
              (sheet, index) =>
                html`<div class="sheet-label no-print">
                    Bogen ${index + 1} von ${data.sheets.length} ·
                    ${sheet.length} Aufkleber
                  </div>
                  <div class="sheet">
                    ${repeat(
                      sheet,
                      (label) => html`<div class="sticker">${label}</div>`,
                    )}
                  </div>`,
            )}
          </div>`,
    });
  }

  private renderSummary({
    settings,
    summary,
    finals,
    sheets,
  }: {
    settings: AwardSettings;
    summary: (MedalCategory & SheetRange)[];
    finals: (FinalAwards & SheetRange)[];
    sheets: string[][];
  }) {
    const rows = [...summary, ...finals];
    // Per place (gold, silver, bronze) over all categories and finals.
    const byPlace = (key: "medals" | "trophies") =>
      Array.from({ length: PODIUM }, (_, place) =>
        sum(rows.map((row) => row[key][place] ?? 0)),
      );
    const medals = byPlace("medals");
    const trophies = byPlace("trophies");
    const total = (key: "starts") => sum(summary.map((c) => c[key]));
    const sheetCount = sheets.length;
    return html`<div class="page-pad no-print">
      <div class="toolbar">
        <h1>Medaillen</h1>
        <div class="kpis">
          ${repeat(
            COLORS,
            (color, place) =>
              html`<span class="kpi"><b>${medals[place]}</b> ${color}</span>`,
          )}
          ${repeat(trophies, (count, place) =>
            count
              ? html`<span class="kpi"
                  ><b>${count}</b> Pokale ${place + 1}. Platz</span
                >`
              : nothing,
          )}
          <span class="kpi"
            ><b>${sheetCount}</b> ${sheetCount === 1 ? "Bogen" : "Bögen"} à
            ${STICKERS_PER_SHEET}</span
          >
          <span class="kpi"><b>${total("starts")}</b> Starts</span>
        </div>
        <span class="spacer"></span>
        <button
          class="btn primary small"
          ?disabled=${sheetCount === 0}
          @click=${this.print}
        >
          <span class="material-icon">print</span> Drucken
        </button>
      </div>
      <p class="muted small">
        Je Kategorie bekommen die ${PODIUM} Podestplätze Medaillen für jede
        Fahrerin und jeden Fahrer,
        ${settings.replacements_get_medal ? "auch für" : "ohne"} Ersatzfahrer. Jeder Start kann
        gewinnen, daher zählt jede Farbe die FahrerInnen des größten Starts.
        Gruppen starten direkt im Finale, daher zählt die Gruppenkategorie ihr
        Finale mit: Jeder Gruppenstart auf ${trophyPlacesText(settings)}
        bekommt zusätzlich einen Pokal. Jede
        Medaille bekommt einen Aufkleber; gedruckt wird auf A4-Bögen mit 5 × 13
        Aufklebern, ohne Seitenränder. Pokalplätze und Medaillen der Finals
        stellt ihr in den Wettkampfeinstellungen ein.
      </p>
      <table class="dense fit">
        <thead>
          <tr>
            <th>Kategorie</th>
            <th>Aufschrift</th>
            <th class="num">Starts</th>
            <th
              class="num"
              title="FahrerInnen mit Medaille je Start; bei Gruppen kleinster bis größter Start"
            >
              FahrerInnen/Start
            </th>
            ${repeat(COLORS, (color) => html`<th class="num">${color}</th>`)}
            <th class="num" title="Ein Pokal je Gruppenstart auf einem Pokalplatz">
              Pokale
            </th>
            <th class="num">Bogen</th>
          </tr>
        </thead>
        <tbody>
          ${repeat(
            summary.filter((c) => c.starts > 0),
            (c) => c.name,
            (c) =>
              html`<tr>
                <td><b>${c.name}</b></td>
                <td>${c.label === c.name ? "" : c.label}</td>
                <td class="num">${c.starts}</td>
                <td class="num">
                  ${
                    c.minPerStart === c.maxPerStart
                      ? c.maxPerStart
                      : `${c.minPerStart}–${c.maxPerStart}`
                  }
                </td>
                ${repeat(c.medals, (n) => html`<td class="num">${n || ""}</td>`)}
                <td class="num">${sum(c.trophies) || ""}</td>
                <td class="num">${sheetText(c)}</td>
              </tr>`,
          )}
        </tbody>
        <tfoot>
          <tr>
            <td colspan="2">Summe</td>
            <td class="num">${total("starts")}</td>
            <td></td>
            ${Array.from(
              { length: PODIUM },
              (_, place) =>
                html`<td class="num">
                  ${sum(summary.map((c) => c.medals[place] ?? 0))}
                </td>`,
            )}
            <td class="num">${sum(summary.map((c) => sum(c.trophies)))}</td>
            <td></td>
          </tr>
        </tfoot>
      </table>
      ${
        summary.some((c) => c.starts === 0)
          ? html`<p class="small muted">
              Kategorien ohne Starts:
              ${summary
                .filter((c) => c.starts === 0)
                .map((c) => c.name)
                .join(", ")}
            </p>`
          : nothing
      }
      ${
        summary.every((c) => c.starts === 0)
          ? html`<p class="empty">Noch keine Starts mit Kategorie.</p>`
          : nothing
      }
      ${finals.length ? this.renderFinals(settings, finals) : nothing}
      ${this.renderCertificates(settings, rows)}
      ${this.renderTrophyList(rows)}
    </div>`;
  }

  private renderFinals(
    settings: AwardSettings,
    finals: (FinalAwards & SheetRange)[],
  ) {
    return html`<h2>Finals</h2>
      <p class="muted small">
        Die Einzel- und Paarfinals bekommen Pokale für jede Fahrerin und jeden
        Fahrer auf ${trophyPlacesText(settings)}, im Paarfinale also zwei je
        Platz. Gruppenfinals stehen oben bei ihrer Kategorie.
        ${
          settings.trophy_winners_get_medal
            ? "Pokalgewinner bekommen zusätzlich eine Medaille."
            : ""
        }
        ${
          settings.trophy_places < PODIUM
            ? `Die Plätze ${settings.trophy_places + 1}–${PODIUM} bekommen Medaillen.`
            : ""
        }
      </p>
      <table class="dense fit">
        <thead>
          <tr>
            <th>Finale</th>
            <th>Aufschrift</th>
            ${repeat(COLORS, (color) => html`<th class="num">${color}</th>`)}
            <th class="num">Pokale</th>
            <th class="num">Bogen</th>
          </tr>
        </thead>
        <tbody>
          ${repeat(
            finals,
            (f) => f.name,
            (f) =>
              html`<tr>
                <td><b>${f.name}</b></td>
                <td>${f.label === f.name ? "" : f.label}</td>
                ${repeat(f.medals, (n) => html`<td class="num">${n || ""}</td>`)}
                <td class="num">${sum(f.trophies) || ""}</td>
                <td class="num">${sheetText(f)}</td>
              </tr>`,
          )}
        </tbody>
      </table>`;
  }

  /** A certificate for every rider of every start, replacements included. */
  private renderCertificates(
    settings: AwardSettings,
    rows: { name: string; certificates: number }[],
  ) {
    const total = sum(rows.map((row) => row.certificates));
    if (total === 0) {
      return nothing;
    }
    return html`<h2>Urkunden</h2>
      <p class="muted small">
        Eine Urkunde für jede Fahrerin und jeden Fahrer jeder Kür, auch für
        Ersatzfahrer${
          settings.finals_get_certificates
            ? html`, und für jeden Platz der Einzel- und Paarfinals`
            : nothing
        }.
      </p>
      <table class="dense fit">
        <thead>
          <tr>
            <th>Kategorie / Finale</th>
            <th class="num">Urkunden</th>
          </tr>
        </thead>
        <tbody>
          ${repeat(
            rows.filter((row) => row.certificates > 0),
            (row) => row.name,
            (row) =>
              html`<tr>
                <td><b>${row.name}</b></td>
                <td class="num">${row.certificates}</td>
              </tr>`,
          )}
        </tbody>
        <tfoot>
          <tr>
            <td>Summe</td>
            <td class="num">${total}</td>
          </tr>
        </tfoot>
      </table>`;
  }

  /** Every trophy to order, in the order of the tables above. */
  private renderTrophyList(rows: { label: string; trophies: number[] }[]) {
    const list = trophyList(rows);
    if (list.length === 0) {
      return nothing;
    }
    return html`<h2>Pokalliste</h2>
      <table class="dense fit">
        <thead>
          <tr>
            <th>Pokal</th>
            <th class="num">Anzahl</th>
          </tr>
        </thead>
        <tbody>
          ${repeat(
            list,
            (trophy) =>
              html`<tr>
                <td>${trophy.title}</td>
                <td class="num">${trophy.count}</td>
              </tr>`,
          )}
        </tbody>
        <tfoot>
          <tr>
            <td>Summe</td>
            <td class="num">${sum(list.map((trophy) => trophy.count))}</td>
          </tr>
        </tfoot>
      </table>`;
  }

  private print() {
    window.print();
  }

  private reload() {
    this.data.run();
  }
}
