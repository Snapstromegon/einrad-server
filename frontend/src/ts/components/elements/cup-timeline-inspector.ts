import { css, html, LitElement, nothing } from "lit";
import { customElement, property } from "lit/decorators.js";
import { repeat } from "lit/directives/repeat.js";
import { adminStyles } from "../../styles/admin";
import { iconStyles, resetStyles } from "../../styles/base";
import {
  type Clip,
  disciplineNames,
  lateness,
  type Part,
} from "../../timeline";
import {
  formatDateTime,
  formatTime,
  INTERNAL_ENTRY_TITLE,
  RERUN_LABEL,
} from "../../utils";
import {
  partName,
  partRiders,
  type Performer,
  stateNames,
} from "./cup-timeline-block.js";

const range = (start: number, end: number) =>
  `${formatTime(new Date(start))}–${formatTime(new Date(end))}`;

/**
 * The details of a clip or of one of its parts: planned, predicted and
 * actual times, the warm-up and the running order. Reports `close`.
 */
@customElement("cup-timeline-inspector")
export default class CupTimelineInspector extends LitElement {
  static override styles = [
    resetStyles,
    iconStyles,
    adminStyles,
    css`
      :host {
        display: flex;
        flex-direction: column;
        min-height: 0;
        border: 1px solid var(--color-border-strong);
        border-radius: 0.5rem;
        background: var(--color-surface);
      }

      header {
        display: flex;
        align-items: flex-start;
        gap: 0.5rem;
        padding: 0.5rem 0.75rem;
        border-bottom: 1px solid var(--color-border);
      }

      header h2 {
        flex: 1;
        margin: 0;
        overflow-wrap: anywhere;
      }

      .content {
        overflow: auto;
        padding: 0.5rem 0.75rem;
      }

      dl {
        display: grid;
        grid-template-columns: auto 1fr;
        gap: 0.125rem 0.75rem;
        margin: 0.5rem 0;
      }

      dt {
        color: var(--color-text-muted);
      }

      ol {
        list-style: none;
        display: grid;
        gap: 2px;
      }

      li {
        display: flex;
        gap: 0.5rem;
        padding: 0.125rem 0.25rem;
        border: 1px solid var(--color-border);
        border-radius: 0.25rem;
      }

      li.current {
        background: var(--color-highlight);
      }

      li span {
        min-width: 0;
        overflow-wrap: anywhere;
      }
    `,
  ];

  /** Without a clip the panel holds the form for a new entry. */
  @property({ attribute: false }) clip?: Clip;
  @property({ attribute: false }) piece?: Part;
  @property({ attribute: false }) performers = new Map<string, Performer>();

  private close() {
    this.dispatchEvent(new CustomEvent("close"));
  }

  private renderTimes(
    start: number,
    end: number,
    planned: { start: number; end: number },
    status: keyof typeof stateNames,
    actual?: { started?: string | null; ended?: string | null },
  ) {
    const late = lateness(start, planned.start);
    return html`<dl>
      <dt>Status</dt>
      <dd>${stateNames[status]}</dd>
      <dt>Geplant</dt>
      <dd>${range(planned.start, planned.end)}</dd>
      <dt>${status === "ended" ? "Tatsächlich" : "Prognose"}</dt>
      <dd>${range(start, end)}${late ? ` (${late})` : ""}</dd>
      ${actual?.started ? html`<dt>Gestartet</dt><dd>${formatDateTime(actual.started)}</dd>` : nothing}
      ${actual?.ended ? html`<dt>Beendet</dt><dd>${formatDateTime(actual.ended)}</dd>` : nothing}
    </dl>`;
  }

  private renderPart(part: Part) {
    const { item } = part;
    const performer = item.act_id
      ? this.performers.get(item.act_id)
      : undefined;
    const planned = {
      start: new Date(item.planned_start).getTime(),
      end: new Date(item.planned_end).getTime(),
    };
    return html`${
      performer
        ? html`<p><b>${performer.riders}</b></p>
        <p class="muted">
            ${performer.club} · ${performer.category}
          </p>`
        : nothing
    }
      <p>
        ${item.start_number ? html`<span class="chip">Nr. ${item.start_number}</span>` : nothing}
        ${item.rerun ? html`<span class="chip info">${RERUN_LABEL}</span>` : nothing}
        ${performer?.video ? html`<span class="chip">Video</span>` : nothing}
      </p>
      ${this.renderTimes(part.start, part.end, planned, part.status, {
        started: item.started_at,
        ended: item.ended_at,
      })}
      ${item.judged_until ? html`<p class="muted">Bewertung bis ${formatTime(item.judged_until)}</p>` : nothing}`;
  }

  private renderClip(clip: Clip) {
    const never = clip.block?.never_called ?? [];
    return html`${this.renderTimes(clip.start, clip.end, clip.planned, clip.status)}
      ${clip.internal ? html`<p><span class="chip info" title=${INTERNAL_ENTRY_TITLE}>intern</span></p>` : nothing}
      ${
        never.length
          ? html`<p class="warn-banner">
              Nach Ende des Blocks hinzugekommen, wird nie aufgerufen:
              ${never
                .map(
                  (n) => n.label || this.performers.get(n.act_id ?? "")?.riders,
                )
                .join(", ")}
            </p>`
          : nothing
      }
      ${
        clip.kind === "block"
          ? clip.parts.length
            ? html`<h3>Ablauf</h3>
                <ol>
                  ${repeat(
                    clip.parts,
                    (part) => part.item.id,
                    (part) => {
                      const performer = part.item.act_id
                        ? this.performers.get(part.item.act_id)
                        : undefined;
                      return html`<li class=${part.status === "running" ? "current" : ""}>
                        <time>${formatTime(part.item.predicted_start)}</time>
                        <span
                          >${part.status === "ended" ? "✓ " : part.status === "running" ? "▶ " : ""}<b>${partName(part, performer)}</b>
                          <span class="muted">${partRiders(part, performer)}</span></span
                        >
                      </li>`;
                    },
                  )}
                </ol>`
            : never.length
              ? nothing
              : html`<p class="muted">Keine Küren: der Block wird übersprungen.</p>`
          : nothing
      }`;
  }

  override render() {
    const { clip, piece: part } = this;
    const subtitle = !clip
      ? ""
      : part
        ? clip.title
        : clip.kind === "block"
          ? disciplineNames[clip.discipline]
          : "Eigener Eintrag";
    return html`<header>
        <div style="flex:1;min-width:0">
          <h2>
            ${part ? partName(part, this.performers.get(part.item.act_id ?? "")) : (clip?.title ?? "Neuer Eintrag")}
          </h2>
          <p class="muted">${subtitle}</p>
        </div>
        <button class="icon-btn" title="Schließen" aria-label="Schließen" @click=${this.close}>
          close
        </button>
      </header>
      <div class="content">
        <slot></slot>
        ${part ? this.renderPart(part) : clip ? this.renderClip(clip) : nothing}
      </div>`;
  }
}
