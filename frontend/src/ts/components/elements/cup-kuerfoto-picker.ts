import { css, html, LitElement } from "lit";
import { customElement, property, query, state } from "lit/decorators.js";
import { PollController, unwrap } from "../../api";
import { client, type schemas } from "../../apiClient";
import { kuerfotoStore } from "../../kuerfoto-store";
import { actRanges, type TimeRange } from "../../kuerfotos";
import { adminStyles, touchStyles } from "../../styles/admin";
import { iconStyles, resetStyles } from "../../styles/base";
import "./cup-photo-grid.js";

type PhotoInfo = schemas.PhotoInfo;

/**
 * Picks photos for an act: from the photo source (`cup-photo-grid`) or a
 * pasted URL. Opens as soon as it is rendered and fires `close-picker`.
 */
@customElement("cup-kuerfoto-picker")
export default class CupKuerfotoPicker extends LitElement {
  static override styles = [
    resetStyles,
    iconStyles,
    adminStyles,
    touchStyles,
    css`
      dialog {
        width: min(48rem, 100vw);
        max-width: 100vw;
        height: 100dvh;
        max-height: 100dvh;
        margin: auto;
        padding: 0;
        border: 1px solid var(--color-border);
        background: var(--color-surface);
        color: var(--color-text);
      }

      dialog[open] {
        display: flex;
        flex-direction: column;
      }

      dialog::backdrop {
        background: var(--color-shadow);
      }

      header,
      footer {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 0.5rem;
        padding: 0.5rem 0.75rem;
      }

      header {
        justify-content: space-between;
        border-bottom: 1px solid var(--color-border);
      }

      footer {
        border-top: 1px solid var(--color-border);
      }

      footer form {
        display: flex;
        flex: 1 1 100%;
        gap: 0.5rem;
      }

      footer input {
        flex: 1 1 auto;
        min-width: 0;
      }

      footer > .btn {
        flex: 1 1 auto;
      }

      cup-photo-grid {
        flex: 1 1 auto;
        min-height: 0;
        padding: 0 0.75rem;
      }
    `,
  ];

  @property({ attribute: "act-id" }) actId = "";
  @property({ attribute: "act-label" }) actLabel = "";

  @state() private ranges: TimeRange[] = [];
  @state() private selected: PhotoInfo[] = [];
  @state() private url = "";

  @query("dialog") private dialog!: HTMLDialogElement;

  /** The act may start or end while its picker is open; as often as the grid. */
  private timeplanPoll = new PollController(this, 5000, async (signal) => {
    const timeplan = await unwrap(client.predictTimeplan({ signal }));
    this.ranges = actRanges(timeplan, this.actId);
  });

  override firstUpdated() {
    this.dialog.showModal();
    void this.timeplanPoll.runNow();
  }

  override render() {
    const count = this.selected.length;
    return html`<dialog
      aria-labelledby="title"
      @close=${this.onClose}
    >
      <header>
        <h2 id="title">
          Fotos verknüpfen${this.actLabel ? ` – ${this.actLabel}` : ""}
        </h2>
        <button class="btn" @click=${this.close}>
          Schließen
        </button>
      </header>
      <cup-photo-grid
        act-id=${this.actId}
        .ranges=${this.ranges}
        @selection-change=${this.onSelection}
      ></cup-photo-grid>
      <footer>
        <form @submit=${this.linkUrl}>
          <input
            class="inline"
            type="url"
            required
            placeholder="https://… (Adresse eines Fotos)"
            aria-label="Adresse eines Fotos"
            .value=${this.url}
            @input=${this.onUrl}
          />
          <button class="btn">Verknüpfen</button>
        </form>
        <button
          class="btn primary"
          ?disabled=${!count}
          @click=${this.linkSelected}
        >
          ${count === 1 ? "1 Foto" : `${count} Fotos`} verknüpfen
        </button>
      </footer>
    </dialog>`;
  }

  private onClose() {
    this.dispatchEvent(new Event("close-picker"));
  }

  private close() {
    this.dialog.close();
  }

  private onUrl(e: Event) {
    this.url = (e.target as HTMLInputElement).value;
  }

  private onSelection(e: CustomEvent<PhotoInfo[]>) {
    this.selected = e.detail;
  }

  private linkSelected() {
    for (const photo of this.selected) {
      kuerfotoStore.link(this.actId, { photo });
    }
    this.close();
  }

  private linkUrl(e: Event) {
    e.preventDefault();
    kuerfotoStore.link(this.actId, { url: this.url.trim() });
    this.close();
  }
}
