import { css, html, LitElement, nothing } from "lit";
import { customElement, property, query } from "lit/decorators.js";
import { iconStyles } from "../../styles/base";

/**
 * A question or small form over the page, as a `popover="auto"`: it opens
 * when rendered, and Escape or a click on the backdrop dismiss it, the safe
 * answer. Render it only while it is asked; on `closed` stop rendering it.
 * Close it with `close()`, not by removing it, so the focus returns to where
 * it was. The content is slotted and keeps the styles of the page, which may
 * set its width with `--dialog-width` (32rem). Its buttons go into the
 * `actions` slot.
 */
@customElement("cup-dialog")
export default class CupDialog extends LitElement {
  static override styles = [
    iconStyles,
    css`
    :host {
      display: contents;
    }

    [popover] {
      position: fixed;
      inset: 0;
      margin: auto;
      width: min(var(--dialog-width, 32rem), calc(100vw - 2rem));
      height: fit-content;
      max-height: calc(100dvh - 2rem);
      overflow: auto;
      box-sizing: border-box;
      padding: 1.5rem;
      text-align: left;
      color: var(--color-text);
      background: var(--color-surface);
      border: 1px solid var(--color-border);
      border-radius: 0.75rem;
      box-shadow: 0 12px 48px var(--color-shadow);
    }

    /* ::backdrop cannot read custom properties everywhere: literal. */
    [popover]::backdrop {
      background: rgb(0 0 0 / 0.5); /* color-literal-ok */
      backdrop-filter: blur(3px);
    }

    h3 {
      display: flex;
      align-items: center;
      gap: 0.5rem;
      margin: 0 0 0.75rem;
    }

    h3 .material-icon {
      color: var(--color-warning-strong);
    }

    .actions {
      display: flex;
      flex-wrap: wrap;
      justify-content: flex-end;
      gap: 0.5rem;
      margin-top: 1rem;
    }
  `,
  ];

  /** The title, also what a screen reader calls the dialog. */
  @property() heading = "";

  /** Something gets lost: shows a warning icon next to the title. */
  @property({ type: Boolean }) warning = false;

  @query("[popover]") private popup?: HTMLElement;

  /**
   * Where the focus was. The popover's own return of the focus misses slotted
   * content, so `onBeforeToggle` does it.
   */
  private opener?: HTMLElement;

  override firstUpdated() {
    let focused = document.activeElement;
    while (focused?.shadowRoot?.activeElement) {
      focused = focused.shadowRoot.activeElement;
    }
    this.opener = focused as HTMLElement | undefined;
    this.popup?.showPopover();
  }

  close() {
    this.popup?.hidePopover();
  }

  override render() {
    return html`<div
      popover="auto"
      role="dialog"
      aria-label=${this.heading}
      @beforetoggle=${this.onBeforeToggle}
      @toggle=${this.onToggle}
    >
      <h3>
        ${this.warning ? html`<i class="material-icon" aria-hidden="true">warning</i>` : nothing}
        ${this.heading}
      </h3>
      <slot></slot>
      <div class="actions"><slot name="actions"></slot></div>
    </div>`;
  }

  private onBeforeToggle(e: Event) {
    const closing = (e as ToggleEvent).newState === "closed";
    // Not `:focus-within`: it doesn't see the slotted content here.
    const root = this.getRootNode() as Document | ShadowRoot;
    if (closing && this.contains(root.activeElement)) {
      this.opener?.focus();
    }
  }

  private onToggle(e: Event) {
    // A replaced dialog's toggle may still be queued: it is not news.
    if ((e as ToggleEvent).newState === "closed" && this.isConnected) {
      this.dispatchEvent(new CustomEvent("closed"));
    }
  }
}

declare global {
  interface HTMLElementTagNameMap {
    "cup-dialog": CupDialog;
  }
}
