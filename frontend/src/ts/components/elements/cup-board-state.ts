import { css, html, LitElement, nothing, type PropertyValues } from "lit";
import { customElement, property, state } from "lit/decorators.js";
import { classMap } from "lit/directives/class-map.js";
import { repeat } from "lit/directives/repeat.js";
import type { schemas } from "../../apiClient";
import {
  mountedBlocks,
  nextBlock,
  PICTURE_BLOCKS,
  visibleBlocks,
} from "../../info-board";
import { breakImage } from "../../utils";
import { swapStyles } from "./cup-transition.js";
import "./cup-award-screen.js";
import "./cup-clock.js";
import "./cup-countdown.js";
import type CupFotobox from "./cup-fotobox.js";
import "./cup-fotobox.js";

type Block = schemas.BoardBlock;

/**
 * What the info board shows during a custom entry or a break: the label and
 * the blocks of its state (ADR 0041). Sizes are in `cqh`: of the screen, or
 * of the container that previews it.
 */
@customElement("cup-board-state")
export default class CupBoardState extends LitElement {
  static override styles = [
    swapStyles,
    css`
    * {
      margin: 0;
      padding: 0;
      box-sizing: border-box;
      font-family: "Mona Sans";
    }

    :host {
      display: flex;
      flex-direction: column;
      align-items: center;
      justify-content: center;
      gap: 5cqh;
      width: 100%;
      height: 100%;
      min-height: 0;
      text-align: center;
    }

    :host([pictures]) {
      gap: 1cqh;
    }

    h1 {
      font-size: 10cqh;
    }

    h2 {
      font-size: 6cqh;
    }

    h3 {
      font-size: 4cqh;
    }

    .pictures {
      display: flex;
      flex: 1;
      gap: 2cqh;
      width: 100%;
      min-height: 0;

      & > * {
        flex: 1;
        display: flex;
        flex-direction: column;
        min-width: 0;
        min-height: 0;
      }
    }

    .texts {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      justify-content: center;
      gap: 2cqh 8cqh;
    }

    /* All blocks of a rotation stay loaded on top of each other. */
    .rotation {
      display: grid;
      grid-template: minmax(0, 1fr) / minmax(0, 1fr);
      flex: 1;
      width: 100%;
      min-height: 0;

      & > * {
        grid-area: 1 / 1;
        display: flex;
        flex-direction: column;
        align-items: center;
        justify-content: center;
        min-width: 0;
        min-height: 0;
      }
    }

    [hidden],
    .empty {
      display: none !important;
    }

    .picture > * {
      flex: 1;
      width: 100%;
      min-height: 0;
    }
  `,
  ];

  @property({ attribute: false }) state?: {
    mode: schemas.BoardMode;
    rotation_seconds?: number | null;
    blocks: Block[];
    show_name: boolean;
  };
  @property() label = "";
  /** The start block of a break. */
  @property() subtitle?: string;
  @property({ attribute: false }) countdownEnd?: Date;
  @property({ attribute: false }) nextItem?: string;
  /** The ceremony step on screen, if one is (ADR 0043). */
  @property({ attribute: false }) award?: schemas.AwardScreen | null;
  @state() private noRandomPhotos = false;
  /** The block a rotation shows. */
  @state() private current?: Block;
  private timer?: ReturnType<typeof setInterval>;
  private interval?: number;

  override disconnectedCallback() {
    super.disconnectedCallback?.();
    clearInterval(this.timer);
    this.interval = undefined;
  }

  private visible() {
    return visibleBlocks(this.state?.blocks ?? [], {
      countdown: !!this.countdownEnd,
      next_item: !!this.nextItem,
      random_photos: !this.noRandomPhotos,
    });
  }

  override willUpdate(_changed: PropertyValues<this>) {
    const seconds =
      this.state?.mode === "rotation"
        ? (this.state.rotation_seconds ?? undefined)
        : undefined;
    // Only a changed duration restarts it, not every poll of the board.
    if (seconds !== this.interval) {
      this.interval = seconds;
      clearInterval(this.timer);
      if (seconds) {
        this.timer = setInterval(() => this.rotate(), seconds * 1000);
      }
    }
    const visible = this.visible();
    if (!this.current || !visible.includes(this.current)) {
      this.rotate();
    }
    this.toggleAttribute(
      "pictures",
      visible.some((block) => PICTURE_BLOCKS.has(block)),
    );
  }

  private rotate() {
    this.current = nextBlock(
      this.state?.blocks ?? [],
      this.visible(),
      this.current,
    );
  }

  private onPhotosLoad(e: Event) {
    this.noRandomPhotos = (e.target as CupFotobox).invisible;
  }

  /** One per block: a new block needs one here and a label. */
  private readonly renderers: Record<Block, () => unknown> = {
    clock: () => html`<cup-clock></cup-clock>`,
    countdown: () =>
      html`<cup-countdown .time=${this.countdownEnd}></cup-countdown>`,
    next_item: () =>
      html`<h3>Als Nächstes</h3>
        <h2>${this.nextItem}</h2>`,
    random_photos: () =>
      html`<cup-fotobox
        src="/api/photos/random"
        auto-reload
        @loadchange=${this.onPhotosLoad}
      ></cup-fotobox>`,
    // Between the ceremony's steps.
    award: () =>
      this.state?.blocks.includes("break_image")
        ? this.renderers.break_image()
        : nothing,
    break_image: () =>
      html`<cup-fotobox src=${breakImage()} auto-reload></cup-fotobox>`,
  };

  private renderBlocks(blocks: Block[], visible: Block[]) {
    return repeat(
      blocks,
      (block) => block,
      (block) =>
        html`<div
          class=${classMap({
            swap: this.state?.mode === "rotation",
            picture: PICTURE_BLOCKS.has(block),
            current: block === this.current,
            empty: !visible.includes(block),
          })}
        >
          ${this.renderers[block]()}
        </div>`,
    );
  }

  private renderTitle() {
    if (!this.state?.show_name) {
      return nothing;
    }
    return html`<h1>${this.label}</h1>
      ${this.subtitle ? html`<h2>${this.subtitle}</h2>` : nothing}`;
  }

  override render() {
    const blocks = this.state?.blocks ?? [];
    if (this.award && blocks.includes("award")) {
      return html`<cup-award-screen
        .screen=${this.award}
        .breakImage=${blocks.includes("break_image")}
      ></cup-award-screen>`;
    }
    const visible = this.visible();
    const mounted = mountedBlocks(blocks, visible);
    if (this.state?.mode === "rotation") {
      return html`<div class="rotation">
          ${this.renderBlocks(mounted, visible)}
        </div>
        ${this.renderTitle()}`;
    }
    const pictures = mounted.filter((block) => PICTURE_BLOCKS.has(block));
    const texts = mounted.filter((block) => !PICTURE_BLOCKS.has(block));
    return html`${
      pictures.length
        ? html`<div
              class="pictures"
              ?hidden=${!visible.some((block) => PICTURE_BLOCKS.has(block))}
            >
              ${this.renderBlocks(pictures, visible)}
            </div>`
        : nothing
    }
      ${this.renderTitle()}
      ${
        texts.length
          ? html`<div class="texts">
              ${this.renderBlocks(texts, visible)}
            </div>`
          : nothing
      }`;
  }
}
