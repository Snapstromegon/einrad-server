import { css, html, LitElement, nothing } from "lit";
import { customElement, property } from "lit/decorators.js";
import { iconStyles } from "../../styles/base";

export type Tone = "error" | "warn" | "ok" | "info";

const toneIcons: Record<Tone, string> = {
  error: "error",
  warn: "warning",
  ok: "check_circle",
  info: "info",
};

/**
 * A message in one of the status tones, with the tone's icon. The content is
 * slotted and keeps the styles of the page; buttons go into the `actions` slot.
 * Its size follows the font size around it, so it fits dense and roomy pages;
 * margins are the page's. An error is announced at once (`role="alert"`), the
 * other tones politely; set `role` to say otherwise.
 *
 * @fires dismiss - The close button (`dismissible`) was used.
 */
@customElement("cup-banner")
export default class CupBanner extends LitElement {
  static override styles = [
    iconStyles,
    css`
      :host {
        display: flex;
        flex-wrap: wrap;
        align-items: flex-start;
        gap: 0.35em 0.5em;
        /* The pages' reset ("* { padding: 0 }") would win over ":host". */
        padding: 0.35em 0.75em !important;
        border: 1px solid var(--tone);
        border-left-width: 4px;
        border-radius: 4px;
        color: var(--tone-text);
        background: var(--tone-soft);
      }

      :host([tone="error"]) {
        --tone: var(--color-error);
        --tone-text: var(--color-error-strong);
        --tone-soft: var(--color-error-soft);
        /* The server's messages may have several lines. */
        white-space: pre-line;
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

      .material-icon {
        font-size: 1.25em;
      }

      /* Buttons wrap below the text before it gets too narrow. */
      .content {
        flex: 1 1 min(12rem, 60%);
        min-width: 0;
      }

      .icon-btn {
        margin: -1px -4px -1px 0;
      }

      @media print {
        :host([tone="error"]) {
          display: none !important;
        }
      }
    `,
  ];

  @property({ reflect: true }) tone: Tone = "info";

  /** Another Material Symbol than the tone's. */
  @property() icon?: string;

  /** Shows a button to close it, which fires `dismiss`. */
  @property({ type: Boolean }) dismissible = false;

  override connectedCallback() {
    super.connectedCallback?.();
    if (!this.hasAttribute("role")) {
      this.role = this.getAttribute("tone") === "error" ? "alert" : "status";
    }
  }

  override render() {
    // On one line: an error shows line breaks.
    return html`<i class="material-icon" aria-hidden="true">${this.icon ?? toneIcons[this.tone]}</i><div class="content"><slot></slot></div><slot name="actions"></slot>${
      this.dismissible
        ? html`<button
            type="button"
            class="icon-btn"
            title="Schließen"
            aria-label="Schließen"
            @click=${this.onDismiss}
          >close</button>`
        : nothing
    }`;
  }

  private onDismiss() {
    this.dispatchEvent(new CustomEvent("dismiss"));
  }
}

declare global {
  interface HTMLElementTagNameMap {
    "cup-banner": CupBanner;
  }
}
