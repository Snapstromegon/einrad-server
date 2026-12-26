// The shared elements in both schemes side by side, for checking them:
// /gallery.html on the dev server and on every instance, not linked anywhere.
import { css, html, LitElement, nothing } from "lit";
import { customElement, query, state } from "lit/decorators.js";
import "./components/ui/cup-banner.js";
import type CupDialog from "./components/ui/cup-dialog.js";
import "./components/ui/cup-dialog.js";
import { iconStyles, resetStyles } from "./styles/base";
import { darkColors, lightColors } from "./styles/theme";

const tones = ["error", "warn", "ok", "info"] as const;

const banners = () => [
  ...tones.map(
    (tone) => html`<cup-banner tone=${tone}>tone: ${tone}</cup-banner>`,
  ),
  html`<cup-banner tone="info" icon="lock">icon="lock"</cup-banner>`,
  html`<cup-banner tone="ok" dismissible>dismissible</cup-banner>`,
  html`<cup-banner tone="warn" dismissible>
    With a button in the actions slot, which moves below the text where there is
    little space.
    <button slot="actions">Action</button>
  </cup-banner>`,
  html`<cup-banner tone="error">Two lines\nfrom the server</cup-banner>`,
];

@customElement("cup-gallery")
export class CupGallery extends LitElement {
  static override styles = [
    resetStyles,
    iconStyles,
    lightColors(".light"),
    darkColors(".dark"),
    css`
      :host {
        display: grid;
        grid-template-columns: repeat(auto-fit, minmax(20rem, 1fr));
      }

      section {
        display: grid;
        gap: 0.5rem;
        padding: 1rem;
        color: var(--color-text);
        background: var(--color-surface);
      }
    `,
  ];

  /** The scheme whose dialog is open. */
  @state() private asking?: string;
  @state() private warning = false;
  @query("cup-dialog") private dialog?: CupDialog;

  override render() {
    return ["light", "dark"].map(
      (scheme) =>
        html`<section class=${scheme}>
          ${banners()}
          <button data-scheme=${scheme} @click=${this.open}>cup-dialog</button>
          <button data-scheme=${scheme} data-warning @click=${this.open}>
            cup-dialog warning
          </button>
          ${this.asking === scheme ? this.renderDialog() : nothing}
        </section>`,
    );
  }

  private open(e: Event) {
    const { scheme, warning } = (e.currentTarget as HTMLElement).dataset;
    this.warning = warning !== undefined;
    this.asking = scheme;
  }

  private close() {
    this.dialog?.close();
  }

  private onClosed() {
    this.asking = undefined;
  }

  private renderDialog() {
    return html`<cup-dialog
      heading="heading"
      ?warning=${this.warning}
      @closed=${this.onClosed}
    >
      <p>Escape or a click beside it closes it.</p>
      <button slot="actions" @click=${this.close}>Cancel</button>
      <button slot="actions" @click=${this.close}>Save</button>
    </cup-dialog>`;
  }
}
