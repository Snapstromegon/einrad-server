import { css, html, LitElement, nothing, type PropertyValues } from "lit";
import {
  customElement,
  property,
  query,
  queryAll,
  state,
} from "lit/decorators.js";
import { repeat } from "lit/directives/repeat.js";
import { resetStyles } from "../../styles/base";
import {
  type Axis,
  type Clip,
  clampZoom,
  minuteOf,
  scrollAfterZoom,
  tickStep,
  cluster,
  timeAt,
} from "../../timeline";
import { formatTime } from "../../utils";
import "./cup-timeline-block.js";
import { type Dragged, dropAt, type Intent } from "../../timeline-edit";
import type {
  default as CupTimelineBlock,
  Performer,
  TimelineSelect,
} from "./cup-timeline-block.js";

const isEmpty = (clip: Clip) => clip.kind === "block" && !clip.parts.length;

/** Starts came in after the block ended: nothing calls them any more. */
const neverCalled = (clip: Clip) => !!clip.block?.never_called.length;
const NEVER_CALLED = "enthält nie aufgerufene Starts";

const weekday = (time: number) =>
  new Date(time).toLocaleDateString("de-DE", { weekday: "short" });

/** Room for the labels along the axis, in px: above the lane, or left of it. */
const RULER = { horizontal: 28, vertical: 52 };

/**
 * The timeline: the axis with its labels, the clips on one row, the "now"
 * line and a faint mark where a late clip was planned. With `vertical` time
 * runs down. Ctrl + wheel and a two-finger pinch zoom around the pointer,
 * the plain wheel scrolls; `+` and `-` zoom, the arrow keys walk the clips
 * and their parts. Reports `timeline-zoomed` and, from its blocks,
 * `timeline-select`.
 */
@customElement("cup-timeline")
export default class CupTimeline extends LitElement {
  static override styles = [
    resetStyles,
    css`
      :host {
        display: block;
        min-height: 0;
      }

      .scroll {
        position: relative;
        overflow: auto;
        height: 100%;
        overscroll-behavior-x: contain;
        touch-action: pan-x pan-y;
        border: 1px solid var(--color-border-strong);
        border-radius: 0.5rem;
        background: var(--color-surface);
      }

      .canvas {
        position: relative;
        height: 100%;
        width: calc(var(--length) * var(--z) * 1px);
        font-variant-numeric: tabular-nums;
      }

      :host([vertical]) .canvas {
        width: 100%;
        height: calc(var(--length) * var(--z) * 1px);
        /* Room for the now label above the first minute. */
        margin-top: 0.5rem;
      }

      .lane {
        position: absolute;
        inset: ${RULER.horizontal}px 0 6px 0;
      }

      :host([vertical]) .lane {
        inset: 0 0 0 ${RULER.vertical}px;
      }

      /* What overruns stays visible over what the plan puts after it. */
      cup-timeline-block[status="running"] {
        z-index: 1;
      }

      /* Start blocks without anything to run: named where they sit. Those too
         close to each other show as one, which opens into the names. */
      .empties {
        position: absolute;
        bottom: 6px;
        left: calc(var(--s) * var(--z) * 1px);
        display: flex;
        flex-direction: column-reverse;
        gap: 2px;
        width: 4.5rem;
        z-index: 1;
      }

      :host([vertical]) .empties {
        flex-direction: column;
        bottom: auto;
        left: auto;
        right: 2px;
        top: calc(var(--s) * var(--z) * 1px);
        width: 6rem;
      }

      .empties button {
        font: inherit;
        font-size: 12px;
        line-height: 18px;
        height: 20px;
        flex: none;
        padding: 0 4px;
        overflow: hidden;
        white-space: nowrap;
        text-overflow: ellipsis;
        border: 1px dashed var(--color-border-strong);
        border-radius: 4px;
        background: var(--color-surface);
        color: var(--color-text-muted);
        cursor: pointer;
      }

      .empties button[aria-current="true"] {
        outline: 3px solid var(--color-focus);
      }

      .lane.with-empties {
        bottom: 30px;
      }

      :host([vertical]) .lane.with-empties {
        bottom: 0;
        right: calc(6rem + 4px);
      }

      @media (max-width: 700px) {
        :host([vertical]) .empties {
          width: 4.5rem;
        }

        :host([vertical]) .lane.with-empties {
          right: calc(4.5rem + 4px);
        }
      }

      :host([editable]) .lane {
        user-select: none;
      }

      .drop {
        position: absolute;
        top: 0;
        bottom: 0;
        left: calc(var(--s) * var(--z) * 1px);
        border-left: 4px solid var(--color-focus);
        margin-left: -2px;
        pointer-events: none;
        z-index: 3;
      }

      :host([vertical]) .drop {
        left: 0;
        right: 0;
        bottom: auto;
        top: calc(var(--s) * var(--z) * 1px);
        border-left: 0;
        border-top: 4px solid var(--color-focus);
        margin: -2px 0 0;
      }

      .tick {
        position: absolute;
        top: 0;
        bottom: 0;
        left: calc(var(--s) * var(--z) * 1px);
        border-left: 1px solid var(--color-border);
        padding: 4px 4px 0;
        font-size: 12px;
        white-space: nowrap;
        color: var(--color-text-muted);
        pointer-events: none;
      }

      .tick.day {
        border-left: 2px solid var(--color-border-strong);
        font-weight: 700;
        color: var(--color-text);
      }

      :host([vertical]) .tick {
        left: 0;
        right: 0;
        bottom: auto;
        top: calc(var(--s) * var(--z) * 1px);
        border-left: 0;
        border-top: 1px solid var(--color-border);
        padding: 0 4px;
      }

      :host([vertical]) .tick.day {
        border-top: 2px solid var(--color-border-strong);
        font-size: 11px;
        white-space: normal;
        width: ${RULER.vertical}px;
      }

      .ghost {
        position: absolute;
        left: calc(var(--s) * var(--z) * 1px);
        width: calc(var(--l) * var(--z) * 1px);
        bottom: -5px;
        height: 4px;
        border: 1px solid var(--color-border-strong);
        border-top: 0;
        pointer-events: none;
      }

      :host([vertical]) .ghost {
        left: -5px;
        width: 4px;
        bottom: auto;
        top: calc(var(--s) * var(--z) * 1px);
        height: calc(var(--l) * var(--z) * 1px);
        border-top: 1px solid var(--color-border-strong);
        border-right: 0;
      }

      .now {
        position: absolute;
        top: 0;
        bottom: 0;
        left: calc(var(--s) * var(--z) * 1px);
        border-left: 2px solid var(--color-error);
        pointer-events: none;
        z-index: 2;
      }

      .now span {
        position: absolute;
        top: 2px;
        left: -1px;
        padding: 0 4px;
        border-radius: 0 4px 4px 0;
        font-size: 12px;
        font-weight: 700;
        background: var(--color-error-strong);
        color: var(--color-on-error-strong);
      }

      :host([vertical]) .now {
        left: 0;
        right: 0;
        bottom: auto;
        top: calc(var(--s) * var(--z) * 1px);
        border-left: 0;
        border-top: 2px solid var(--color-error);
      }

      :host([vertical]) .now span {
        left: 0;
        top: -0.6rem;
      }
    `,
  ];

  @property({ attribute: false }) clips: Clip[] = [];
  @property({ attribute: false }) axis!: Axis;
  @property({ attribute: false }) performers = new Map<string, Performer>();
  @property({ attribute: false }) now = 0;
  /** The selected clip's key and part's id. */
  @property({ attribute: false }) selected?: { clip: string; part?: string };
  @property({ type: Boolean, reflect: true }) vertical = false;

  @property({ type: Boolean, reflect: true }) editable = false;

  /** Where a dragged clip would land, as a time. */
  @state() private drop?: number;

  private drag?: {
    dragged: Dragged;
    x: number;
    y: number;
    moved: boolean;
    intent?: Intent;
  };

  /** The opened group of empty blocks: its first one's key. */
  @state() private open = "";

  /** Pixels per minute. */
  private zoom = 0;
  private pinch?: { distance: number; zoom: number };

  @query(".scroll") private scroller?: HTMLElement;
  @query(".canvas") private canvas?: HTMLElement;

  @queryAll("cup-timeline-block")
  private blocks!: NodeListOf<CupTimelineBlock>;

  @queryAll(".empties button")
  private emptyButtons!: NodeListOf<HTMLButtonElement>;

  override firstUpdated() {
    new ResizeObserver(() => this.requestUpdate()).observe(this);
  }

  /** The visible minutes' room in px, without the ruler. */
  private get room() {
    const box = this.scroller;
    if (!box) {
      return 0;
    }
    return this.vertical ? box.clientHeight : box.clientWidth;
  }

  /** The zoom that fits `minutes` into the view. */
  fit(minutes: number) {
    return minutes > 0 && this.room > 0 ? (this.room - 8) / minutes : 1;
  }

  get pixelsPerMinute() {
    return this.zoom;
  }

  /**
   * Zooms, keeping the time at `pointer` (px from the view's start, else its
   * middle) in place. Sets the custom property right away, so nothing has to
   * render again and the scroll position is correct in the same frame.
   */
  zoomTo(zoom: number, pointer = this.room / 2) {
    const box = this.scroller;
    if (!box || !this.canvas) {
      return;
    }
    const next = clampZoom(zoom, this.fit(this.axis.length));
    const from = this.zoom || next;
    const scroll = this.vertical ? box.scrollTop : box.scrollLeft;
    this.zoom = next;
    this.canvas.style.setProperty("--z", String(next));
    const position = scrollAfterZoom(scroll, pointer, from, next);
    box.scrollTo(this.vertical ? { top: position } : { left: position });
    this.dispatchEvent(
      new CustomEvent<number>("timeline-zoomed", { detail: next }),
    );
    // The labels' distance depends on the zoom.
    this.requestUpdate();
  }

  /** Puts a time `share` of the view from its start. */
  scrollToTime(time: number, share = 0) {
    const position = minuteOf(this.axis, time) * this.zoom - this.room * share;
    this.scroller?.scrollTo(
      this.vertical ? { top: position } : { left: position },
    );
  }

  /** The time in the middle of the view. */
  get centre() {
    const box = this.scroller;
    if (!box || !this.zoom) {
      return 0;
    }
    const scroll = this.vertical ? box.scrollTop : box.scrollLeft;
    return timeAt(this.axis, (scroll + this.room / 2) / this.zoom);
  }

  private pointerAt(x: number, y: number) {
    const rect = this.scroller?.getBoundingClientRect();
    if (!rect) {
      return 0;
    }
    return this.vertical ? y - rect.top : x - rect.left;
  }

  private onWheel = {
    passive: false,
    handleEvent: (e: WheelEvent) => {
      if (!e.ctrlKey && !e.metaKey) {
        return;
      }
      e.preventDefault();
      const delta = Math.max(
        -25,
        Math.min(25, e.deltaY * (e.deltaMode ? 16 : 1)),
      );
      this.zoomTo(
        this.zoom * Math.exp(-delta * 0.01),
        this.pointerAt(e.clientX, e.clientY),
      );
    },
  };

  private onTouch = {
    passive: false,
    handleEvent: (e: TouchEvent) => {
      if (e.touches.length !== 2) {
        this.pinch = undefined;
        return;
      }
      e.preventDefault();
      const [a, b] = [e.touches[0], e.touches[1]];
      const distance = Math.hypot(a.clientX - b.clientX, a.clientY - b.clientY);
      this.pinch ??= { distance, zoom: this.zoom };
      this.zoomTo(
        (this.pinch.zoom * distance) / this.pinch.distance,
        this.pointerAt(
          (a.clientX + b.clientX) / 2,
          (a.clientY + b.clientY) / 2,
        ),
      );
    },
  };

  /** Every clip head and part, then the empty blocks. */
  private stops() {
    return [
      ...[...this.blocks].flatMap((block) => [
        ...(block.shadowRoot?.querySelectorAll("button") ?? []),
      ]),
      ...this.emptyButtons,
    ];
  }

  private onKeyDown(e: KeyboardEvent) {
    if (e.key === "+" || e.key === "-") {
      e.preventDefault();
      this.zoomTo(this.zoom * (e.key === "+" ? 1.4 : 1 / 1.4));
      return;
    }
    const step = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[
      e.key
    ];
    if (!step || e.ctrlKey || e.metaKey || e.altKey) {
      return;
    }
    const stops = this.stops();
    const [focused] = e.composedPath();
    const index = stops.indexOf(focused as HTMLButtonElement);
    const next = stops[index + step];
    if (index >= 0 && next) {
      e.preventDefault();
      next.focus();
    }
  }

  private timeUnder(x: number, y: number) {
    const box = this.scroller;
    const scroll = (this.vertical ? box?.scrollTop : box?.scrollLeft) ?? 0;
    return timeAt(this.axis, (scroll + this.pointerAt(x, y)) / this.zoom);
  }

  /** What a pointer on `path` would drag: a planned clip or part of it. */
  private dragTarget(path: EventTarget[]): Dragged | undefined {
    const [button] = path as HTMLElement[];
    const block = path.find(
      (t): t is CupTimelineBlock =>
        (t as HTMLElement).localName === "cup-timeline-block",
    );
    if (!block || button === undefined) {
      return undefined;
    }
    const element = button.closest?.("button");
    if (element?.classList.contains("head")) {
      return block.clip.status === "planned"
        ? { clip: block.clip.key }
        : undefined;
    }
    const part = block.clip.parts.find(
      (p) => p.item.id === element?.dataset.item,
    );
    return part && part.status === "planned" && part.item.kind !== "warm_up"
      ? { clip: block.clip.key, part: part.item.id }
      : undefined;
  }

  /** Mouse and pen drag; touch scrolls and uses the buttons in the details. */
  private onPointerDown(e: PointerEvent) {
    if (!this.editable || e.pointerType === "touch" || e.button !== 0) {
      return;
    }
    const dragged = this.dragTarget(e.composedPath());
    if (!dragged) {
      return;
    }
    this.drag = { dragged, x: e.clientX, y: e.clientY, moved: false };
    window.addEventListener("pointermove", this.onPointerMove);
    window.addEventListener("pointerup", this.onPointerUp);
    window.addEventListener("pointercancel", this.endDrag);
    window.addEventListener("keydown", this.onDragKey);
  }

  private onPointerMove = (e: PointerEvent) => {
    const drag = this.drag;
    if (!drag) {
      return;
    }
    if (!drag.moved) {
      if (Math.hypot(e.clientX - drag.x, e.clientY - drag.y) < 6) {
        return;
      }
      drag.moved = true;
      this.dispatchEvent(new CustomEvent("timeline-drag", { detail: true }));
    }
    // Near an edge the timeline scrolls along.
    const at = this.pointerAt(e.clientX, e.clientY);
    const along = at < 40 ? -24 : at > this.room - 40 ? 24 : 0;
    this.scroller?.scrollBy(this.vertical ? { top: along } : { left: along });
    const time = this.timeUnder(e.clientX, e.clientY);
    const drop = dropAt(this.clips, drag.dragged, time);
    drag.intent = drop?.intent;
    this.drop = drop?.at;
  };

  private onPointerUp = () => {
    const drag = this.drag;
    if (drag?.moved) {
      // The click that follows a drag must not open the details.
      const swallow = (e: Event) => e.stopPropagation();
      window.addEventListener("click", swallow, { capture: true });
      setTimeout(() =>
        window.removeEventListener("click", swallow, { capture: true }),
      );
      if (drag.intent) {
        this.dispatchEvent(
          new CustomEvent<Intent>("timeline-intent", { detail: drag.intent }),
        );
      }
    }
    this.endDrag();
  };

  private onDragKey = (e: KeyboardEvent) => {
    if (e.key === "Escape") {
      this.endDrag();
    }
  };

  private endDrag = () => {
    window.removeEventListener("pointermove", this.onPointerMove);
    window.removeEventListener("pointerup", this.onPointerUp);
    window.removeEventListener("pointercancel", this.endDrag);
    window.removeEventListener("keydown", this.onDragKey);
    if (this.drag?.moved) {
      this.dispatchEvent(new CustomEvent("timeline-drag", { detail: false }));
    }
    this.drag = undefined;
    this.drop = undefined;
  };

  /** A double click (or tap) on a free spot; a single one does nothing. */
  private onDoubleClick(e: MouseEvent) {
    const onSomething = e
      .composedPath()
      .some((t) => (t as HTMLElement).localName === "button");
    if (this.editable && !onSomething) {
      this.dispatchEvent(
        new CustomEvent<number>("timeline-add", {
          detail: this.timeUnder(e.clientX, e.clientY),
        }),
      );
    }
  }

  override updated(changed: PropertyValues<this>) {
    if (changed.has("vertical")) {
      this.zoom = 0;
    }
  }

  private onGroup(e: Event) {
    const key = (e.currentTarget as HTMLElement).dataset.group ?? "";
    this.open = this.open === key ? "" : key;
  }

  private renderGroup(stack: Clip[]) {
    const warn = stack.some(neverCalled);
    const titles = stack.map((c) => c.title).join(", ");
    const label = warn
      ? `${stack.length} Blöcke, ${NEVER_CALLED}: ${titles}`
      : `${stack.length} Blöcke ohne Küren: ${titles}`;
    return html`<button
      data-group=${stack[0].key}
      title=${label}
      aria-label=${label}
      aria-expanded=${this.open === stack[0].key}
      @click=${this.onGroup}
    >
      ${warn ? `⚠ ${stack.length} Blöcke` : `∅ ${stack.length} leer`}
    </button>`;
  }

  private onEmpty(e: Event) {
    this.dispatchEvent(
      new CustomEvent<TimelineSelect>("timeline-select", {
        detail: { clip: (e.currentTarget as HTMLElement).dataset.clip ?? "" },
      }),
    );
  }

  private renderEmpty(clip: Clip) {
    const why = neverCalled(clip) ? NEVER_CALLED : "keine Küren";
    const label = `${clip.title}: ${why}, ${formatTime(new Date(clip.start))}`;
    return html`<button
      data-clip=${clip.key}
      title=${label}
      aria-label=${label}
      aria-current=${this.selected?.clip === clip.key}
      @click=${this.onEmpty}
    >
      ${neverCalled(clip) ? "⚠" : "∅"} ${clip.title}
    </button>`;
  }

  /** Puts the focus on a clip's head, or on one of its parts. */
  focusStop(clip: string, part?: string) {
    const block = [...this.blocks].find((b) => b.clip.key === clip);
    if (!block) {
      // In a closed group the block has no button of its own.
      const buttons = [...this.emptyButtons];
      (
        buttons.find((b) => b.dataset.clip === clip) ??
        buttons.find((b) => b.dataset.group === clip)
      )?.focus();
      return;
    }
    const index = block.clip.parts.findIndex((p) => p.item.id === part);
    block.shadowRoot?.querySelectorAll("button")[index + 1]?.focus();
  }

  private renderTicks() {
    const step = tickStep(this.zoom || 1, this.vertical ? 24 : 64);
    return this.axis.days.flatMap((day) => {
      const minutes = (day.end - day.start) / 60_000;
      return Array.from({ length: Math.ceil(minutes / step) }, (_, i) => {
        const time = day.start + i * step * 60_000;
        return html`<div
          class="tick ${i === 0 ? "day" : ""}"
          aria-hidden="true"
          style="--s:${day.offset + i * step}"
        >
          ${i === 0 && this.axis.days.length > 1 ? `${weekday(time)} ` : ""}${formatTime(new Date(time))}
        </div>`;
      });
    });
  }

  private span(start: number, end: number) {
    const from = minuteOf(this.axis, start);
    return `--s:${from};--l:${minuteOf(this.axis, end) - from}`;
  }

  override render() {
    const today = this.axis.days.find(
      (day) => this.now >= day.start && this.now <= day.end,
    );
    const filled = this.clips.filter((clip) => !isEmpty(clip));
    const stacks = cluster(
      this.clips.filter(isEmpty),
      (start) => minuteOf(this.axis, start) * (this.zoom || 1),
      this.vertical ? 22 : 76,
    );
    return html`<div
      class="scroll"
      @wheel=${this.onWheel}
      @touchstart=${this.onTouch}
      @touchmove=${this.onTouch}
      @touchend=${this.onTouch}
      @keydown=${this.onKeyDown}
      @pointerdown=${this.onPointerDown}
      @dblclick=${this.onDoubleClick}
    >
      <div
        class="canvas"
        style="--length:${this.axis.length};--z:${this.zoom || 1}"
      >
        ${this.renderTicks()}
        <div
          class="lane ${stacks.length ? "with-empties" : ""}"
        >
          ${repeat(
            filled,
            (clip) => clip.key,
            (clip) =>
              Math.abs(clip.start - clip.planned.start) >= 60_000
                ? html`<div
                    class="ghost"
                    title="Geplant: ${formatTime(new Date(clip.planned.start))}"
                    style=${this.span(clip.planned.start, clip.planned.end)}
                  ></div>`
                : nothing,
          )}
          ${repeat(
            filled,
            (clip) => clip.key,
            (clip) =>
              html`<cup-timeline-block
                data-d=${clip.discipline}
                status=${clip.status}
                style=${this.span(clip.start, clip.end)}
                ?internal=${clip.internal}
                ?selected=${this.selected?.clip === clip.key}
                ?vertical=${this.vertical}
                .clip=${clip}
                .performers=${this.performers}
                .itemId=${this.selected?.clip === clip.key ? this.selected.part : undefined}
              ></cup-timeline-block>`,
          )}
        </div>
        ${
          this.drop === undefined
            ? nothing
            : html`<div
                class="drop"
                style="--s:${minuteOf(this.axis, this.drop)}"
              ></div>`
        }
        <div class="empty-marks">
          ${repeat(
            stacks,
            (stack) => stack[0].key,
            (stack) =>
              html`<div
                class="empties"
                style="--s:${minuteOf(this.axis, stack[0].start)}"
              >
                ${stack.length > 1 ? this.renderGroup(stack) : nothing}
                ${repeat(
                  stack.length > 1 && this.open !== stack[0].key ? [] : stack,
                  (clip) => clip.key,
                  (clip) => this.renderEmpty(clip),
                )}
              </div>`,
          )}
        </div>
        ${
          today
            ? html`<div
                class="now"
                style="--s:${minuteOf(this.axis, this.now)}"
              >
                <span>${formatTime(new Date(this.now))}</span>
              </div>`
            : nothing
        }
      </div>
    </div>`;
  }
}
