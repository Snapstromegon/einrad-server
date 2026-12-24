import { css, html, LitElement, nothing } from "lit";
import { customElement, property, query, state } from "lit/decorators.js";
import { classMap } from "lit/directives/class-map.js";
import { repeat } from "lit/directives/repeat.js";
import { failureText, unwrap } from "../../api";
import { client, type schemas } from "../../apiClient";
import { kuerfotoStore, watchKuerfotos } from "../../kuerfoto-store";
import {
  actRanges,
  takenDuring,
  thumbnailUrl,
  type TimeRange,
} from "../../kuerfotos";
import { adminStyles, touchStyles } from "../../styles/admin";
import { iconStyles, resetStyles } from "../../styles/base";

type PhotoInfo = schemas.PhotoInfo;

/**
 * Picks photos for an act: the photo source's newest ones, several at once,
 * or a pasted URL. Opens as soon as it is rendered and fires `close-picker`.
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

      .body {
        flex: 1 1 auto;
        overflow: auto;
        padding: 0.5rem 0.75rem;
      }

      ul {
        display: grid;
        grid-template-columns: repeat(auto-fill, minmax(6.5rem, 1fr));
        gap: 0.375rem;
        list-style: none;
      }

      li button {
        display: grid;
        gap: 2px;
        width: 100%;
        height: 100%;
        align-content: start;
        padding: 3px;
        border: 3px solid transparent;
        border-radius: 6px;
        background: var(--color-surface-2);
        color: inherit;
        font: inherit;
        cursor: pointer;
      }

      li.during button {
        background: var(--color-highlight);
      }

      li button[aria-pressed="true"] {
        border-color: var(--color-primary-strong);
      }

      li button:focus-visible {
        outline: 2px solid var(--color-focus);
      }

      li button:disabled {
        opacity: 0.55;
        cursor: default;
      }

      img {
        width: 100%;
        aspect-ratio: 4 / 3;
        object-fit: cover;
      }
    `,
  ];

  @property({ attribute: "act-id" }) actId = "";
  @property({ attribute: "act-label" }) actLabel = "";

  /** `undefined` while loading. */
  @state() private configured?: boolean;
  @state() private photos: PhotoInfo[] = [];
  @state() private ranges: TimeRange[] = [];
  @state() private selected = new Set<string>();
  @state() private url = "";
  @state() private failed = false;
  @state() private error = "";

  @query("dialog") private dialog!: HTMLDialogElement;

  constructor() {
    super();
    watchKuerfotos(this);
  }

  override firstUpdated() {
    this.dialog.showModal();
    void this.load();
  }

  private async load() {
    this.failed = false;
    this.error = "";
    // Only for the highlight: the photos show without it.
    unwrap(client.predictTimeplan()).then(
      (timeplan) => {
        this.ranges = actRanges(timeplan, this.actId);
      },
      (error) => console.error(error),
    );
    try {
      const [overview, photos] = await Promise.all([
        unwrap(client.getPhotos()),
        unwrap(client.listPhotos()),
      ]);
      this.photos = photos;
      this.configured = overview.configured;
      this.error = overview.error
        ? `Fotos nicht erreichbar: ${overview.error}`
        : "";
    } catch (error) {
      this.failed = true;
      this.error = failureText("Fotos nicht geladen", error);
    }
  }

  override render() {
    const count = this.selected.size;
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
      <div class="body">
        ${
          this.error
            ? html`<div class="error-banner" role="alert">${this.error}</div>`
            : nothing
        }
        ${this.renderPhotos()}
      </div>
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
        ${
          this.photos.length
            ? html`<button
                class="btn primary"
                ?disabled=${!count}
                @click=${this.linkSelected}
              >
                ${count === 1 ? "1 Foto" : `${count} Fotos`} verknüpfen
              </button>`
            : nothing
        }
      </footer>
    </dialog>`;
  }

  private renderPhotos() {
    if (this.failed) {
      return html`<button class="btn" @click=${this.load}>
        Erneut laden
      </button>`;
    }
    if (this.configured === undefined) {
      return html`<p class="muted">Lädt…</p>`;
    }
    if (!this.configured) {
      return html`<p class="muted">
        Es ist keine Fotoquelle eingerichtet. Du kannst die Adresse eines Fotos
        einfügen.
      </p>`;
    }
    if (!this.photos.length) {
      return html`<p class="muted">Noch keine Fotos.</p>`;
    }
    return html`${
      this.ranges.length
        ? html`<p class="muted small">
            Hervorgehoben: während der Kür entstanden, nach der Dateizeit. Geht
            die Kamerauhr falsch, stimmt das nicht.
          </p>`
        : nothing
    }
      <ul>
        ${repeat(
          this.photos,
          (photo) => photo.id,
          (photo) => this.renderPhoto(photo),
        )}
      </ul>`;
  }

  private renderPhoto(photo: PhotoInfo) {
    const during = takenDuring(photo.modified, this.ranges);
    const linked = kuerfotoStore.has(this.actId, photo.id);
    const time = new Date(photo.modified).toLocaleString("de-DE", {
      weekday: "short",
      hour: "2-digit",
      minute: "2-digit",
    });
    return html`<li class=${classMap({ during })}>
      <button
        aria-pressed=${this.selected.has(photo.id)}
        ?disabled=${linked}
        data-id=${photo.id}
        @click=${this.toggle}
      >
        <img
          src=${thumbnailUrl(photo.url)}
          loading="lazy"
          alt="Foto ${time}"
        />
        <span class="small">${time}</span>
        ${during ? html`<b class="small">während der Kür</b>` : nothing}
        ${linked ? html`<span class="small">verknüpft ✓</span>` : nothing}
      </button>
    </li>`;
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

  private toggle(e: Event) {
    const id = (e.currentTarget as HTMLElement).dataset.id!;
    const selected = new Set(this.selected);
    if (!selected.delete(id)) selected.add(id);
    this.selected = selected;
  }

  private linkSelected() {
    for (const photo of this.photos) {
      if (this.selected.has(photo.id)) {
        kuerfotoStore.link(this.actId, { photo });
      }
    }
    this.close();
  }

  private linkUrl(e: Event) {
    e.preventDefault();
    kuerfotoStore.link(this.actId, { url: this.url.trim() });
    this.close();
  }
}
