import { consume } from "@lit/context";
import { Task, TaskStatus } from "@lit/task";
import { css, html, LitElement, nothing } from "lit";
import { customElement, query, state } from "lit/decorators.js";
import { keyed } from "lit/directives/keyed.js";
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
  coverage,
  registrationNote,
  deploymentNote,
  judgeRegistrationEnd,
  loadLabel,
  neededFor,
  shownUnits,
  TASKS,
  taskLabels,
  taskNames,
  unitName,
} from "../../jury";
import { finalInfos, planBlocks, rideIndex } from "../../jury-blocks";
import { seatOutcomeMessage } from "../../jury-seats";
import { adminStyles } from "../../styles/admin";
import { cardTableStyles } from "../../styles/card-table";
import "../judges/cup-judges-units";
import "../judges/cup-judges-double-jury";
import type CupJudgesDoubleJury from "../judges/cup-judges-double-jury";
import type { JuryChange } from "../judges/jury-change";
import "../ui/cup-banner";
import { renderLoaded } from "../ui/render-loaded";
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
type ClubJudge = schemas.ClubJudge;
type ClubOverview = schemas.ClubOverview;
type JuryPlan = schemas.JuryPlan;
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

      td input.override {
        width: 4.5em;
      }

      .fifteen {
        color: var(--color-warning-strong);
      }

      section,
      cup-judges-units {
        display: block;
        margin-top: 1.5rem;
      }

`,
    cardTableStyles,
    css`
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

  @state() private saving = false;
  @state() private error: string | null = null;
  @state() private search = "";
  /** Whether the Juryplan also shows the skipped Vorläufe. */
  @state() private showSkipped = false;
  /** While printing only the Juryplan. */
  @state() private printingPlan = false;
  /** The double jury dialog, open for a new one or for `id`. */
  @state() private doubleJury: { id?: string } | null = null;
  /** What the last split did (kept and deleted Einteilungen). */
  @state() private status: string | null = null;

  @query("#error") private errorBanner?: HTMLElement;
  @query("cup-judges-double-jury")
  private doubleJuryDialog?: CupJudgesDoubleJury;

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
          ? html`<cup-banner tone="warn"><span>Für diesen Wettkampf sind keine Jury-Regeln
              eingetragen (unter <a href="/admin-competition">Wettkampf</a>). Ohne
              sie gibt es keine Pflicht-Juryeinsätze und keine Jurygebühr;
              JurorInnen können trotzdem gemeldet und eingeteilt werden.</span></cup-banner>`
          : nothing
      }
      ${
        this.status
          ? html`<cup-banner tone="ok" class="no-print">${this.status}</cup-banner>`
          : nothing
      }
      ${this.renderDoubleJury()}
      ${
        this.error
          ? html`<cup-banner tone="error" id="error">
              <span>${this.error}</span>
              <button
                class="icon-btn"
                title="Schließen"
                aria-label="Schließen"
                @click=${this.closeError}
              >
                close
              </button>
            </cup-banner>`
          : nothing
      }
      ${renderLoaded(
        this.units,
        "Vorläufe und Finals",
        (units) =>
          html`${this.renderJudgeSections(units)}
          <cup-judges-units
            class="no-print"
            .units=${units}
            .judges=${this.judges.value?.[0]}
            .assignments=${this.judges.value?.[2].assignments}
            .judgesFailed=${this.judges.status === TaskStatus.ERROR}
            .saving=${this.saving}
            .change=${this.change}
            @jury-status=${this.onStatus}
          ></cup-judges-units>`,
        "Lade Vorläufe und Finals …",
      )}
    </div>`;
  }

  private renderKpis() {
    // Without the data there are no numbers to state; the page says why.
    if (!this.judges.value) {
      return nothing;
    }
    const [judges, clubs] = this.judges.value;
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
    return renderLoaded(
      this.judges,
      "JurorInnen",
      ([judges, clubs, plan]) =>
        html`${this.renderPlan(units, judges, plan)}
        ${this.renderCoverage(units, judges)} ${this.renderClubs(clubs)}
        ${this.renderJudges(units, judges, plan)}`,
      "Lade JurorInnen …",
    );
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

  private renderDoubleJury() {
    const units = this.units.value;
    if (!this.doubleJury || !units) {
      return nothing;
    }
    // Keyed: asking for another one replaces the draft.
    return keyed(
      this.doubleJury.id,
      html`<cup-judges-double-jury
        class="no-print"
        .units=${units}
        .editId=${this.doubleJury.id}
        .saving=${this.saving}
        .error=${this.error}
        @save=${this.onDoubleSave}
        @closed=${this.onDoubleClosed}
      ></cup-judges-double-jury>`,
    );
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
    this.doubleJury = {};
  }

  private onDoubleEdit(e: CustomEvent<DoubleJuryDetail>) {
    this.error = null;
    this.doubleJury = { id: e.detail.id };
  }

  private async onDoubleDissolve(e: CustomEvent<DoubleJuryDetail>) {
    const body = { id: e.detail.id };
    await this.change(
      () => unwrap(client.dissolveDoubleJury({ body })),
      "Auflösen",
    );
  }

  private async onDoubleSave(e: CustomEvent<schemas.SaveDoubleJuryBody>) {
    const saved = await this.change(
      () => unwrap(client.saveDoubleJury({ body: e.detail })),
      "Doppeljury speichern",
    );
    if (saved) {
      this.doubleJuryDialog?.close();
    }
  }

  private onDoubleClosed() {
    this.doubleJury = null;
  }

  private onStatus(e: CustomEvent<string>) {
    this.status = e.detail;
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

  private closeError() {
    this.error = null;
  }

  /** Runs a change, then reloads; a failure is shown above the table. */
  private change: JuryChange = async <T>(
    run: () => Promise<T>,
    action: string,
  ): Promise<T | undefined> => {
    this.saving = true;
    this.status = null;
    try {
      const result = await run();
      this.error = null;
      await Promise.all([this.units.run(), this.judges.run()]);
      return result;
    } catch (error) {
      this.error = `${action} fehlgeschlagen: ${errorMessage(error)}`;
      // The banner is at the top; the refusal may come from further down. The
      // double jury dialog shows and scrolls to its own. Centred, as the
      // sticky header would cover it at the edge.
      if (!this.doubleJury) {
        void this.updateComplete.then(() =>
          this.errorBanner?.scrollIntoView?.({ block: "center" }),
        );
      }
      // A refusal usually means the view was stale: show the current plan
      // before the next save is possible.
      await Promise.all([this.units.run(), this.judges.run()]);
      return undefined;
    } finally {
      this.saving = false;
    }
  };
}
