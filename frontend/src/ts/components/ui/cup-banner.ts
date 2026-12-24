import { css, html, LitElement } from "lit";
import { customElement, property } from "lit/decorators.js";

export type Tone = "error" | "warn" | "ok" | "info";

/**
 * A message in one of the status tones. The content is slotted and keeps the
 * styles of the page: text (newlines show, so write it right after the tag),
 * an optional `.material-icon`, a `.grow` text and an `.icon-btn` to close it.
 * Its size follows the font size around it, so it fits dense and roomy pages;
 * margins are the page's. An error is announced at once (`role="alert"`), the
 * other tones politely; set `role` to say otherwise.
 */
@customElement("cup-banner")
export default class CupBanner extends LitElement {
  static override styles = css`
    :host {
      display: flex;
      align-items: flex-start;
      gap: 0.5rem;
      /* The pages' reset ("* { padding: 0 }") would win over ":host". */
      padding: 0.35em 0.75em !important;
      border: 1px solid var(--tone);
      border-left-width: 4px;
      border-radius: 4px;
      color: var(--tone-text);
      background: var(--tone-soft);
      white-space: pre-line;
    }

    :host([tone="error"]) {
      --tone: var(--color-error);
      --tone-text: var(--color-error-strong);
      --tone-soft: var(--color-error-soft);
    }

    :host([tone="warn"]) {
      --tone: var(--color-warning);
      --tone-text: var(--color-warning-strong);
      --tone-soft: var(--color-warning-soft);
    }

    :host([tone="ok"]) {
      --tone: var(--color-ok);
      --tone-text: var(--color-ok-strong);
      --tone-soft: var(--color-ok-soft);
    }

    :host([tone="info"]) {
      --tone: var(--color-primary-strong);
      --tone-text: var(--color-primary-strong);
      --tone-soft: var(--color-primary-soft);
    }

    /* Over the page's icon size and reset, which ::slotted rules lose to. */
    ::slotted(.material-icon) {
      font-size: 1.25em !important;
    }

    ::slotted(.grow) {
      flex: 1;
      min-width: 0;
    }

    ::slotted(.icon-btn) {
      margin: -1px -4px -1px auto !important;
    }

    @media print {
      :host([tone="error"]) {
        display: none !important;
      }
    }
  `;

  @property({ reflect: true }) tone: Tone = "info";

  override connectedCallback() {
    super.connectedCallback?.();
    if (!this.hasAttribute("role")) {
      this.role = this.getAttribute("tone") === "error" ? "alert" : "status";
    }
  }

  override render() {
    return html`<slot></slot>`;
  }
}

declare global {
  interface HTMLElementTagNameMap {
    "cup-banner": CupBanner;
  }
}
