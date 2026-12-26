import { css, html, LitElement, nothing } from "lit";
import { customElement, property } from "lit/decorators.js";
import { repeat } from "lit/directives/repeat.js";
import { resetStyles } from "../../styles/base";
import { disciplineStyles } from "../../styles/timeline";
import {
  type Clip,
  disciplineNames,
  lateness,
  type Part,
} from "../../timeline";
import { formatTime, RERUN_LABEL } from "../../utils";

/** Who performs an act, for the labels. */
export interface Performer {
  riders: string;
  club: string;
  category: string;
  video: boolean;
}

export interface TimelineSelect {
  /** The clip's key. */
  clip: string;
  /** The item's id, for a warm-up, start or break. */
  part?: string;
}

export const stateNames = {
  planned: "geplant",
  running: "läuft",
  ended: "beendet",
} as const;

/** What a part is called; an act without a title goes by its riders. */
export const partName = (part: Part, performer?: Performer) =>
  part.item.kind === "warm_up"
    ? "Einfahren"
    : part.item.label || performer?.riders || "";

/** Who performs, if the name doesn't say it already. */
export const partRiders = (part: Part, performer?: Performer) =>
  performer && partName(part, performer) !== performer.riders
    ? performer.riders
    : "";

const badges = { male: "♂", female: "♀", pair: "P", group: "G", none: "" };

/**
 * One start block or entry of the timeline, positioned by the custom
 * properties `--s` (start) and `--l` (length) in minutes and the inherited
 * `--z` (pixels per minute); with `vertical` time runs down. Reports clicks
 * as `timeline-select`.
 */
@customElement("cup-timeline-block")
export default class CupTimelineBlock extends LitElement {
  static override styles = [
    resetStyles,
    disciplineStyles,
    css`
      :host {
        --head: 1.6rem;
        position: absolute;
        container-type: inline-size;
        left: calc(var(--s) * var(--z) * 1px);
        width: max(5px, calc(var(--l) * var(--z) * 1px - 1px));
        top: 0;
        bottom: 0;
        display: flex;
        flex-direction: column;
        overflow: hidden;
        border: 1px solid var(--c);
        border-radius: 6px;
        /* Opaque: the tint over the surface, so no tick shows through. */
        background:
          linear-gradient(var(--tint), var(--tint)), var(--color-surface);
      }

      :host([vertical]) {
        container-type: size;
        --head: 9rem;
        left: 2px;
        right: 2px;
        width: auto;
        top: calc(var(--s) * var(--z) * 1px);
        bottom: auto;
        height: max(5px, calc(var(--l) * var(--z) * 1px - 1px));
        flex-direction: row;
      }

      :host([internal]) {
        border-style: dashed;
      }

      :host([status="ended"]) {
        opacity: 0.55;
      }

      :host([status="running"]) {
        outline: 2px solid var(--color-text);
        outline-offset: -1px;
      }

      :host([selected]) {
        outline: 3px solid var(--color-focus);
        z-index: 1;
      }

      button {
        font: inherit;
        color: inherit;
        text-align: left;
        border: 0;
        background: none;
        cursor: pointer;
        overflow: hidden;
      }

      button:focus-visible {
        outline: 3px solid var(--color-focus);
        outline-offset: -3px;
      }

      .head {
        flex: none;
        display: flex;
        align-items: center;
        gap: 0.35rem;
        height: var(--head);
        padding: 0 0.375rem;
        white-space: nowrap;
      }

      .head b,
      .head span {
        overflow: hidden;
        text-overflow: ellipsis;
      }

      .head .title {
        display: flex;
        gap: 0.35rem;
        min-width: 0;
        max-width: 100%;
      }

      .head .badge {
        flex: none;
        font-weight: 700;
      }

      :host([vertical]) .head {
        flex-direction: column;
        align-items: flex-start;
        justify-content: flex-start;
        white-space: normal;
        width: var(--head);
        height: 100%;
        padding: 0.25rem 0.375rem;
        border-right: 4px solid var(--c);
      }

      .body {
        position: relative;
        flex: 1;
        min-width: 0;
        min-height: 0;
      }

      .part {
        position: absolute;
        container-type: size;
        /* The place across the time axis: row --r of --n. */
        --across: calc(var(--r) * 100% / var(--n));
        --thick: calc(100% / var(--n) - (var(--n) - 1) * 1px);
        top: var(--across);
        height: var(--thick);
        left: calc(var(--ps) * var(--z) * 1px);
        width: max(2px, calc(var(--pl) * var(--z) * 1px - 1px));
        padding: 0;
        /* Act solid, judging light: --k is the act's share. */
        background: linear-gradient(
          90deg,
          var(--c) var(--k),
          var(--mid) var(--k)
        );
      }

      :host([vertical]) .part {
        left: var(--across);
        width: var(--thick);
        top: calc(var(--ps) * var(--z) * 1px);
        height: max(2px, calc(var(--pl) * var(--z) * 1px - 1px));
        padding-left: 12px;
        background:
          linear-gradient(180deg, var(--c) var(--k), var(--mid) var(--k)) 0 0 /
            10px 100% no-repeat,
          var(--tint);
      }

      .part.warm_up,
      :host([vertical]) .part.warm_up {
        background: var(--hatch);
      }

      .part.break,
      :host([vertical]) .part.break {
        background: repeating-linear-gradient(
          90deg,
          var(--color-border) 0 2px,
          var(--color-surface-2) 2px 6px
        );
      }

      .part.ended {
        opacity: 0.6;
      }

      .part.running {
        outline: 3px solid var(--color-text);
        outline-offset: -3px;
      }

      .part.selected {
        outline: 3px solid var(--color-focus);
        outline-offset: -3px;
      }

      .text {
        display: flex;
        flex-direction: column;
        justify-content: center;
        align-items: flex-start;
        gap: 1px;
        height: 100%;
        padding: 0 2px;
      }

      .text > * {
        max-width: 100%;
        overflow: hidden;
        text-overflow: ellipsis;
        white-space: nowrap;
        padding: 0 0.25rem;
        border-radius: 3px;
        background: var(--color-surface);
      }

      :host([vertical]) .text {
        flex-direction: row;
        flex-wrap: wrap;
        align-content: center;
        justify-content: flex-start;
        column-gap: 0.25rem;
      }

      /* Names in full. */
      :host([vertical]) .text > * {
        white-space: normal;
        overflow-wrap: anywhere;
        background: none;
      }

      :host([vertical]) .warm_up .text > * {
        background: var(--color-surface);
      }

      /* Small parts drop text step by step; the fill stays. */
      @container (max-width: 130px) {
        .more {
          display: none;
        }
      }

      @container (max-width: 70px) {
        .name {
          display: none;
        }
      }

      @container (max-width: 16px) {
        .text {
          display: none;
        }
      }

      @container (max-height: 15px) {
        .text {
          display: none;
        }
      }

      @container (max-height: 34px) {
        .text > .more {
          display: none;
        }
      }

      @container (max-width: 190px) {
        :host(:not([vertical])) .head .when {
          display: none;
        }
      }

      @container (max-width: 46px) {
        :host(:not([vertical])) .head b {
          display: none;
        }
      }

      @container (max-height: 90px) {
        :host([vertical]) .head .when {
          display: none;
        }
      }

      @container (max-height: 18px) {
        :host([vertical]) .head {
          padding-block: 0;
        }
      }

      @media (max-width: 700px) {
        :host([vertical]) {
          --head: 1.75rem;
        }

        :host([vertical]) .head {
          writing-mode: vertical-rl;
          rotate: 180deg;
          white-space: nowrap;
          border-right: 0;
          border-left: 4px solid var(--c);
          padding: 0.25rem 0;
        }

        :host([vertical]) .head .when {
          display: none;
        }
      }
    `,
  ];

  @property({ attribute: false }) clip!: Clip;
  @property({ attribute: false }) performers = new Map<string, Performer>();
  /** The selected item's id. */
  @property({ attribute: false }) itemId?: string;
  @property({ type: Boolean, reflect: true }) vertical = false;

  private select(part?: Part) {
    this.dispatchEvent(
      new CustomEvent<TimelineSelect>("timeline-select", {
        detail: { clip: this.clip.key, part: part?.item.id },
        bubbles: true,
        composed: true,
      }),
    );
  }

  private onHead() {
    this.select();
  }

  private onPart(e: Event) {
    const id = (e.currentTarget as HTMLElement).dataset.item;
    this.select(this.clip.parts.find((part) => part.item.id === id));
  }

  private renderPart(part: Part) {
    const { item } = part;
    const performer = item.act_id
      ? this.performers.get(item.act_id)
      : undefined;
    const name = partName(part, performer);
    const riders = partRiders(part, performer);
    const shown = part.shownEnd - part.start;
    const label = [
      name,
      riders,
      performer?.category,
      item.rerun ? RERUN_LABEL : "",
      `${formatTime(item.predicted_start)} Uhr`,
      stateNames[part.status],
    ]
      .filter(Boolean)
      .join(", ");
    // In a mixed block, colour alone must not say whose act it is.
    const other =
      item.act_id && part.discipline !== this.clip.discipline
        ? `${badges[part.discipline]} `
        : "";
    return html`<button
      class="part ${item.kind} ${part.status} ${this.itemId === item.id ? "selected" : ""}"
      data-d=${part.discipline}
      tabindex="-1"
      title=${label}
      aria-label=${label}
      style="--ps:${(part.start - this.clip.start) / 60_000};--pl:${shown / 60_000};--k:${shown ? ((part.end - part.start) / shown) * 100 : 100}%;--r:${part.row ?? 0};--n:${part.row === undefined ? 1 : this.clip.rows}"
      data-item=${item.id}
      @click=${this.onPart}
    >
      <span class="text">
        <b class="name"
          >${part.status === "running" ? "▶ " : part.status === "ended" ? "✓ " : ""}${other}${performer?.video ? "🎞 " : ""}${name}${item.rerun ? ` (${RERUN_LABEL})` : ""}</b
        >
        ${riders ? html`<span class="more">${riders}</span>` : nothing}
        <span class="more">${formatTime(item.predicted_start)}</span>
      </span>
    </button>`;
  }

  override render() {
    const { clip } = this;
    const late = lateness(clip.start, clip.planned.start);
    const times = `${formatTime(new Date(clip.start))}–${formatTime(new Date(clip.end))}`;
    const label = [
      clip.title,
      clip.kind === "block" ? disciplineNames[clip.discipline] : "",
      clip.internal ? "intern" : "",
      times,
      stateNames[clip.status],
      late ? `${late} zum Plan` : "",
      clip.block?.never_called.length ? "enthält nie aufgerufene Starts" : "",
    ]
      .filter(Boolean)
      .join(", ");
    const badge = badges[clip.discipline];
    return html`<button
        class="head"
        data-d=${clip.discipline}
        title=${label}
        aria-label=${label}
        @click=${this.onHead}
      >
        <span class="title">
          ${clip.status === "running" ? html`<span>▶</span>` : clip.status === "ended" ? html`<span>✓</span>` : nothing}
          ${badge ? html`<span class="badge" aria-hidden="true">${badge}</span>` : nothing}
          ${clip.block?.never_called.length ? html`<span>⚠</span>` : nothing}
          <b>${clip.title}</b>
        </span>
        <span class="when">${times}${late ? ` · ${late}` : ""}${clip.internal ? " · intern" : ""}</span>
      </button>
      <div class="body" data-d=${clip.discipline}>
        ${repeat(
          clip.parts,
          (part) => part.item.id,
          (part) => this.renderPart(part),
        )}
      </div>`;
  }
}
