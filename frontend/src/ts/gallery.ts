// The shared elements in both schemes side by side, for checking them while
// working on them: `npm run dev`, then /gallery.html. Not part of the build.
import { css, html, LitElement } from "lit";
import { customElement } from "lit/decorators.js";
import "./components/ui/cup-banner.js";
import type CupDialog from "./components/ui/cup-dialog.js";
import "./components/ui/cup-dialog.js";
import { iconStyles, resetStyles } from "./styles/base";
import { darkColors, lightColors } from "./styles/theme";

const tones = ["error", "warn", "ok", "info"] as const;

const banners = () =>
  tones.map(
    (tone) =>
      html`<cup-banner tone=${tone}
        ><i class="material-icon">info</i
        ><span class="grow">cup-banner ${tone}</span
        ><button class="icon-btn" aria-label="Schließen">
          close
        </button></cup-banner
      >`,
  );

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

  override render() {
    return ["light", "dark"].map(
      (scheme) =>
        html`<section class=${scheme}>
          ${banners()}
          <button @click=${this.open}>cup-dialog</button>
        </section>`,
    );
  }

  private open() {
    const dialog = document.createElement("cup-dialog") as CupDialog;
    dialog.label = "Beispiel";
    dialog.textContent = "cup-dialog: Escape oder Klick daneben schließt.";
    dialog.addEventListener("closed", () => dialog.remove());
    this.shadowRoot?.append(dialog);
  }
}
