import { consume } from "@lit/context";
import { Task, TaskStatus } from "@lit/task";
import { css, html, LitElement, nothing } from "lit";
import { customElement } from "lit/decorators.js";
import { repeat } from "lit/directives/repeat.js";
import { ApiError, errorMessage, unwrap } from "../../api";
import { LivePoll } from "../../live-socket";
import { client, type schemas } from "../../apiClient";
import {
  type SystemStatus,
  systemStatusContext,
} from "../../contexts/systemStatus";
import { resetStyles } from "../../styles/base";
import {
  actClubNames,
  actParticipantsLabel,
  blockActs,
  blockOf,
  blockStarts,
  competitionLogo,
  competitionName,
  formatDateRange,
  formatTime,
  groupByDay,
  isFinalist,
  isGroupActType,
  participantName,
  RERUN_LABEL,
  runKey,
} from "../../utils";

type Category = schemas.Category;
type StartlistAct = schemas.StartlistAct;
type Timeplan = schemas.Timeplan;

/** A warm-up (Einfahrzeit) that one or more consecutive blocks share. */
interface Warmup {
  /** Predicted start of the warm-up. */
  start: string;
  /** The categories warming up together; only those with acts. */
  categories: Category[];
}

interface StartlistRow {
  id: string;
  number?: number | null;
  name: string;
  who: string;
  /** Predicted, if the timeplan has it. */
  start?: string;
  /** A rerun (Wiederholung) of the start of another row, same number. */
  rerun?: boolean;
}

/** A category's Vorlauf or a final. */
interface StartlistSection {
  id: string;
  title: string;
  /** In timeplan order, as starts can be moved to other blocks. */
  rows: StartlistRow[];
  warmup?: Warmup;
  /** The category, to name the others it warms up with. */
  category?: string;
}

interface Startlist {
  /** Only categories and finals with starts. */
  sections: StartlistSection[];
  warmups: Warmup[];
}

const categoryLabel = (category: Category) =>
  category.description || category.name;

/**
 * Who performs an act: "Vorname Nachname (Verein)" joined with " & ", or for
 * groups the group name and its clubs (not every member).
 */
const performers = (act: StartlistAct) =>
  isGroupActType(act.act_type)
    ? `${actParticipantsLabel(act)} (${actClubNames(act).join(" & ")})`
    : act.participants
        .map((p) => `${participantName(p)} (${p.club_name})`)
        .join(" & ");

/**
 * The finals with their reserved places, placed acts named once published.
 */
const finalSections = (
  acts: StartlistAct[],
  timeplan: Timeplan | undefined,
): StartlistSection[] => {
  const actsById = new Map(acts.map((act) => [act.id, act]));
  const sections = new Map<string, StartlistSection>();
  for (const item of timeplan?.items ?? []) {
    for (const start of blockStarts(item)) {
      if (!isFinalist(start)) {
        continue;
      }
      const section = sections.get(start.final_id) ?? {
        id: start.final_id,
        title: start.final_description,
        rows: [],
      };
      sections.set(start.final_id, section);
      const act = start.act && actsById.get(start.act.id);
      section.rows.push({
        id: runKey(start),
        rerun: !!start.rerun,
        number: start.start_number,
        name: act ? act.name : "",
        who: act ? performers(act) : start.label,
        start: start.predicted_start,
      });
    }
  }
  return [...sections.values()];
};

/**
 * Groups the acts by category and takes the predicted times from the
 * timeplan, wherever the acts run. A block with warm-up time starts a
 * warm-up; the blocks right after it without warm-up time share that one.
 * A category warms up with the first block it has acts in.
 */
export const buildStartlist = (
  categories: Category[],
  acts: StartlistAct[],
  timeplan: Timeplan | undefined,
): Startlist => {
  const categoriesByName = new Map(categories.map((c) => [c.name, c]));
  const actsByCategory = new Map<string, StartlistAct[]>();
  for (const act of acts) {
    if (!act.category) {
      continue;
    }
    const categoryActs = actsByCategory.get(act.category) ?? [];
    categoryActs.push(act);
    actsByCategory.set(act.category, categoryActs);
  }

  const actStarts = new Map<string, string>();
  // Where each run is in the timeplan, to sort by: times can disagree
  // with the order (e.g. a block running late).
  const positions = new Map<string, number>();
  const reruns = new Map<string, schemas.TimeplanAct[]>();
  const warmups: Warmup[] = [];
  const warmupByCategory = new Map<string, Warmup>();
  // The categories of the blocks so far: a category warms up with its first
  // block, not with a later one like "Nachstarter".
  const seen = new Set<string>();
  let warmup: Warmup | undefined;
  for (const item of timeplan?.items ?? []) {
    const block = blockOf(item);
    if (!block) {
      // Nobody warms up across a break or the award ceremony.
      warmup = undefined;
      continue;
    }
    for (const act of blockActs(block)) {
      positions.set(runKey(act), positions.size);
      if (act.rerun) {
        reruns.set(act.id, [...(reruns.get(act.id) ?? []), act]);
        continue;
      }
      actStarts.set(act.id, act.predicted_start);
    }
    // The effective warm-up: empty blocks have none, and their warm-up moves
    // to the next block sharing it.
    if (block.warmup_seconds > 0) {
      warmup = { start: item.predicted_start, categories: [] };
      warmups.push(warmup);
    }
    for (const name of block.categories) {
      const category = categoriesByName.get(name);
      if (warmup && category && actsByCategory.has(name) && !seen.has(name)) {
        warmup.categories.push(category);
        warmupByCategory.set(name, warmup);
      }
      seen.add(name);
    }
  }

  const position = (row: StartlistRow) =>
    positions.get(row.id) ?? Number.MAX_SAFE_INTEGER;
  const sections = categories.flatMap((category): StartlistSection[] => {
    const categoryActs = actsByCategory.get(category.name);
    if (!categoryActs) {
      return [];
    }
    // In timeplan order; acts not in it keep their order, at the end.
    const rows = categoryActs
      .flatMap((act): StartlistRow[] => {
        const row = {
          id: act.id,
          number: act.start_number,
          name: act.name,
          who: performers(act),
          start: actStarts.get(act.id),
        };
        return [
          row,
          ...(reruns.get(act.id) ?? []).map((rerun) => ({
            ...row,
            id: runKey(rerun),
            start: rerun.predicted_start,
            rerun: true,
          })),
        ];
      })
      .sort((a, b) => position(a) - position(b));
    return [
      {
        id: category.name,
        title: categoryLabel(category),
        category: category.name,
        rows,
        warmup: warmupByCategory.get(category.name),
      },
    ];
  });
  return {
    sections: [...sections, ...finalSections(acts, timeplan)],
    warmups: warmups.filter((w) => w.categories.length > 0),
  };
};

const unpublished = (error: unknown) =>
  error instanceof ApiError && error.status === 403;

@customElement("cup-view-startlist")
export default class CupViewStartlist extends LitElement {
  @consume({ context: systemStatusContext, subscribe: true })
  systemStatus: SystemStatus | null = null;

  static override styles = [
    resetStyles,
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
        max-height: 100%;
        /* The competition's logo can have any shape. */
        object-fit: contain;
      }

      header h1 {
        grid-area: h1;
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

      h3 {
        margin-bottom: 1rem;
      }

      h2.day {
        border-bottom: 2px solid currentColor;
      }

      h3:has(+ .warmup) {
        margin-bottom: 0.25rem;
      }

      .warmup {
        margin-bottom: 1rem;
        font-style: italic;
      }

      table {
        border-collapse: collapse;
        width: 100%;
        margin-bottom: 3rem;
      }

      td:nth-child(1) {
        width: 10%;
      }

      td:nth-child(2) {
        width: 40%;
      }

      td:nth-child(3) {
        width: 50%;
      }

      th {
        text-align: left;
      }

      td.number {
        font-weight: bold;
        font-variant-numeric: tabular-nums;
      }

      th.time,
      td.time {
        white-space: nowrap;
        text-align: right;
        font-variant-numeric: tabular-nums;
      }

      td,
      th {
        padding: 0.5rem;
      }

      tr:nth-child(odd) td {
        background-color: var(--color-surface-2);
      }

      tr:hover td,
      tr:hover th {
        background-color: var(--color-hover);
      }

      .error {
        color: var(--color-error-strong);
      }

      .stand {
        padding: 0.5rem;
        border-left: 4px solid var(--color-warning);
        background: var(--color-warning-soft);
        color: var(--color-warning-strong);
        font-weight: bold;
      }

      nav a {
        padding: 0.5rem;
        display: inline-block;
      }
    `,
  ];

  /** Stays on screen while a reload runs or fails. */
  private last?: Startlist;
  /** The plan of the rack in the hall, if the server shows one. */
  private rackPlan?: schemas.ShownPlanStatus | null;
  /** The latest reload failed, so what is shown may be old. */
  private unreachable = false;

  poll = new LivePoll(
    this,
    () => ["startlist", "timeplan"],
    async () => {
      await this.startlist.run();
      return (
        this.startlist.status !== TaskStatus.ERROR ||
        unpublished(this.startlist.error)
      );
    },
    60_000,
    // Every visitor hears of a change at once; spread their refetches.
    { jitterMs: 1500 },
  );

  startlist = new Task(this, {
    args: () => [],
    task: async (): Promise<Startlist> => {
      const [rack, categories, acts, timeplan] = await Promise.all([
        unwrap(client.getRackStatus()),
        unwrap(client.listCategories({ query: { public: true } })),
        unwrap(client.startlist()),
        // Public: never the internal entries, whoever is logged in.
        client.predictTimeplan({
          query: { public: true },
          throwOnError: false,
        }),
      ]);
      // Without the timeplan the list still works, just without times.
      this.last = buildStartlist(categories, acts, timeplan.data);
      this.rackPlan = rack.plan;
      this.unreachable = false;
      return this.last;
    },
    // Unpublished again: the old list must not come back.
    onError: (error) => {
      if (unpublished(error)) {
        this.last = undefined;
      }
      this.unreachable = !unpublished(error);
    },
  });

  renderSection({ title, category, rows, warmup }: StartlistSection) {
    const others = (warmup?.categories ?? []).filter(
      (c) => c.name !== category,
    );
    return html`
      <section class="category">
        <h3>${title}</h3>
        ${
          warmup
            ? html`<p class="warmup">
                Einfahrzeit ab ${formatTime(warmup.start)}${
                  others.length > 0
                    ? `, gemeinsam mit ${others.map(categoryLabel).join(" & ")}`
                    : ""
                }
              </p>`
            : nothing
        }
        <table>
          <thead>
            <tr>
              <th title="Startnummer">Nr.</th>
              <th>Kür</th>
              <th>Wer</th>
              <th class="time">Start</th>
            </tr>
          </thead>
          <tbody>
          ${repeat(
            rows,
            (row) => row.id,
            (row) => html`
              <tr>
                <td class="number">${row.number ?? "⌛"}</td>
                <td>${row.name}${row.rerun ? html` <em>${RERUN_LABEL}</em>` : nothing}</td>
                <td>${row.who}</td>
                <td class="time">${formatTime(row.start)}</td>
              </tr>
            `,
          )}
          </tbody>
        </table>
      </section>
    `;
  }

  /** How old the rack's plan is, if it may be out of date (ADR 0044). */
  renderStand() {
    const plan = this.rackPlan;
    return plan && (plan.outdated || this.unreachable)
      ? html`<p class="stand" role="status">
          Stand: ${formatTime(plan.made_at)} Uhr
        </p>`
      : nothing;
  }

  renderStartlist({ sections }: Startlist) {
    if (sections.length === 0) {
      return html`<p>Die Startliste ist noch leer.</p>`;
    }
    // Events over several days get a heading per day, if the times are known.
    const first = (section: StartlistSection) => section.rows[0]?.start;
    const day = (section: StartlistSection) =>
      new Date(first(section) as string).setHours(0, 0, 0, 0);
    // Finals come after the categories, so sort them into their days.
    const days = sections.every(first)
      ? groupByDay(
          sections.toSorted((a, b) => day(a) - day(b)),
          (section) => first(section) as string,
        )
      : [{ day: "", label: "", items: sections }];
    return html`
      ${repeat(
        days,
        (day) => day.day,
        (day) =>
          html`${
            day.day ? html`<h2 class="day">${day.label}</h2>` : nothing
          }${repeat(
            day.items,
            (section) => section.id,
            (section) => this.renderSection(section),
          )}`,
      )}
    `;
  }

  override render() {
    return html`<header>
        <img src=${competitionLogo()} alt="" />
        <h1>Startliste ${competitionName(this.systemStatus?.competition)}</h1>
        <span class="date"
          >${
            this.systemStatus?.competition
              ? formatDateRange(
                  this.systemStatus.competition.start_date,
                  this.systemStatus.competition.end_date,
                )
              : nothing
          }</span
        >
        <span class="location"
          >${this.systemStatus?.competition?.location}</span
        >
      </header>
      <main>
        <nav>
          <a href="/">Zurück zum Anmeldetool</a>
          <a href="https://freestyle-cup.nrw/"
            >Zurück zur Veranstaltungsseite</a
          >
        </nav>
        <i
          >Alle Zeitangaben sind vorläufig und können sich am Wettkampftag nach
          vorne UND hinten verschieben.</i
        >
        ${
          this.systemStatus && !this.systemStatus.start_numbers_sealed
            ? html`<i>Auch die Startnummern sind noch vorläufig.</i>`
            : nothing
        }
        ${this.renderStand()}
        ${this.startlist.render({
          pending: () =>
            this.last
              ? this.renderStartlist(this.last)
              : html`<p>Startliste wird geladen …</p>`,
          error: (error) => {
            if (unpublished(error)) {
              return html`<p>
                Die Startliste ist noch nicht veröffentlicht. Schau bald wieder
                vorbei.
              </p>`;
            }
            return this.last
              ? this.renderStartlist(this.last)
              : html`<p class="error">
                  Die Startliste konnte nicht geladen werden:
                  ${errorMessage(error)}
                </p>`;
          },
          complete: (startlist) => this.renderStartlist(startlist),
        })}
      </main>`;
  }
}
