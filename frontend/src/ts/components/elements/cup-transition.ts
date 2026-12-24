import { css, html, LitElement, type PropertyValues } from "lit";
import { customElement, property, state } from "lit/decorators.js";
import { classMap } from "lit/directives/class-map.js";
import { repeat } from "lit/directives/repeat.js";

/**
 * How the info board's content changes: `.swap` elements fade out, and the
 * `.current` one comes in after that. `.enter` also animates one that is new in
 * the page. Without any of it, the current one is simply there.
 */
export const swapStyles = css`
  .swap {
    opacity: 0;
    transform: translateY(-1%);
    transition:
      opacity 0.3s ease,
      transform 0.3s ease;
  }

  .swap.current {
    opacity: 1;
    transform: none;
    transition:
      opacity 0.5s ease 0.3s,
      transform 0.5s ease 0.3s;
  }

  .swap.current.enter {
    @starting-style {
      opacity: 0;
      transform: translateY(2%);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .swap,
    .swap.current {
      transition: none;
    }
  }

  cup-transition {
    display: grid;
    grid-template: minmax(0, 1fr) / minmax(0, 1fr);
    width: 100%;
    height: 100%;
    min-width: 0;
    min-height: 0;

    & > .swap {
      grid-area: 1 / 1;
      min-width: 0;
      min-height: 0;
    }
  }
`;

/** How long the old content stays for its exit, in ms. */
const EXIT_MS = 350;

interface Layer {
  id: number;
  key: string;
  content: unknown;
}

/**
 * Animates a change of what is shown, told by `key`; other changes of
 * `content` update in place. It renders into the light DOM, so the styles of
 * the element using it apply, which includes `swapStyles`. At most the last
 * content leaves while the newest comes in: nothing queues up.
 */
@customElement("cup-transition")
export default class CupTransition extends LitElement {
  @property() key = "";
  @property({ attribute: false }) content?: unknown;
  @state() private leaving?: Layer;
  private current?: Layer;
  private timer?: ReturnType<typeof setTimeout>;

  protected override createRenderRoot() {
    return this;
  }

  override disconnectedCallback() {
    super.disconnectedCallback?.();
    clearTimeout(this.timer);
    this.leaving = undefined;
  }

  override willUpdate(_changed: PropertyValues<this>) {
    if (this.current?.key === this.key) {
      this.current.content = this.content;
      return;
    }
    const last = this.current;
    this.current = {
      id: (last?.id ?? -1) + 1,
      key: this.key,
      content: this.content,
    };
    // A hidden tab has nothing to animate.
    if (last && !document.hidden) {
      this.leaving = last;
      clearTimeout(this.timer);
      this.timer = setTimeout(() => (this.leaving = undefined), EXIT_MS);
    } else {
      this.leaving = undefined;
    }
  }

  override render() {
    const layers = [this.leaving, this.current].filter(
      (layer) => layer !== undefined,
    );
    return repeat(
      layers,
      (layer) => layer.id,
      (layer) =>
        html`<div
          class=${classMap({
            swap: true,
            current: layer === this.current,
            enter: layer.id > 0,
          })}
          ?inert=${layer !== this.current}
          aria-hidden=${layer !== this.current}
        >
          ${layer.content}
        </div>`,
    );
  }
}
