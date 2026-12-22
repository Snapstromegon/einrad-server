import { css, html, LitElement, nothing } from "lit";
import { customElement, property, state } from "lit/decorators.js";
import { errorMessage, PollController, unwrap } from "../../api";
import { client, type schemas } from "../../apiClient";
import { kuerfotoStore, watchKuerfotos } from "../../kuerfoto-store";
import type { Live } from "../../live";
import { adminStyles, touchStyles } from "../../styles/admin";
import { iconStyles, resetStyles } from "../../styles/base";
import { formatTime } from "../../utils";

/**
 * The photo the info board shows after the act, with "Nicht zeigen" and a
 * hint if it was taken before the act started. Hidden without a photo source.
 * `linkable` adds linking it to the current act as a Kürfoto.
 */
@customElement("cup-photo-preview")
export default class CupPhotoPreview extends LitElement {
  static override styles = [
    resetStyles,
    iconStyles,
    adminStyles,
    css`
      :host {
        flex: 1 1 auto;
        min-height: 10rem;
        display: flex;
        flex-direction: column;
      }

      :host([hidden]) {
        display: none;
      }

      figure {
        flex: 1 1 auto;
        min-height: 0;
        display: flex;
        flex-direction: column;
        gap: 2px;
      }

      figcaption {
        font-weight: 650;
      }

      img {
        flex: 1 1 auto;
        min-height: 0;
        width: 100%;
        object-fit: contain;
        object-position: left center;
      }

      .row {
        flex: none;
      }

      :host([linkable]) img {
        flex: none;
        max-height: 30dvh;
      }
    `,
    // Only the Fotograf's page is used with fingers.
    css`
      :host([linkable]) {
        ${touchStyles}
      }
    `,
  ];

  @property({ attribute: false }) live?: Live;
  @property({ attribute: false }) now = Date.now();
  @property({ type: Boolean, reflect: true }) linkable = false;

  /** The info board's photos (`[competition.photos]`). */
  @state() private photos?: schemas.PhotosOverview;
  @state() private error = "";

  poll = new PollController(this, 15_000, async (signal) => {
    this.photos = await unwrap(client.getPhotos({ signal }));
  });

  constructor() {
    super();
    watchKuerfotos(this);
  }

  override connectedCallback() {
    super.connectedCallback?.();
    void this.poll.runNow();
  }

  override willUpdate() {
    this.hidden = !this.photos?.configured;
  }

  override render() {
    const photos = this.photos;
    const live = this.live;
    if (!photos?.configured || !live) {
      return nothing;
    }
    const newest = photos.newest;
    const minutes = newest
      ? Math.floor((this.now - Date.parse(newest.modified)) / 60_000)
      : 0;
    const actStart = live.act?.started_at;
    const older =
      newest && actStart && Date.parse(newest.modified) < Date.parse(actStart);
    return html`<figure>
      <figcaption>
        ${live.phase === "judging" ? "Jetzt" : "Nach der Kür"} auf dem
        Info-Board
      </figcaption>
      ${
        newest
          ? html`<img src=${newest.url} alt="Neuestes Foto" />
            <div class="row small">
              <span
                >${formatTime(newest.modified)}
                <span class="muted"
                  >(${minutes < 1 ? "gerade eben" : `vor ${minutes} min`})</span
                ></span
              >
              <button
                class="btn small"
                title="Das Info-Board zeigt dann das nächstneuere Foto"
                data-id=${newest.id}
                @click=${this.hide}
              >
                Nicht zeigen
              </button>
              ${this.renderLink(newest)}
            </div>`
          : html`<span class="muted small">Noch keine Fotos.</span>`
      }
      ${
        older
          ? html`<span class="text-warn small">Noch kein Foto von dieser Kür</span>`
          : nothing
      }
      ${
        photos.error
          ? html`<span class="text-bad small" title=${photos.error}
              >Fotos nicht erreichbar</span
            >`
          : nothing
      }
      ${
        this.error
          ? html`<span class="text-bad small" role="alert">${this.error}</span>`
          : nothing
      }
    </figure>`;
  }

  private renderLink(photo: schemas.PhotoInfo) {
    const act = this.live?.act;
    if (!this.linkable || !act) {
      return nothing;
    }
    const linked = kuerfotoStore.has(act.id, photo.id);
    return html`<button
      class="btn primary"
      ?disabled=${linked}
      @click=${this.link}
    >
      ${linked ? "Verknüpft ✓" : "Mit aktueller Kür verknüpfen"}
    </button>`;
  }

  /** Links the shown photo to the act running now. */
  private link() {
    const act = this.live?.act;
    const photo = this.photos?.newest;
    if (act && photo) kuerfotoStore.link(act.id, { photo });
  }

  /** Hides the newest photo from the info board. */
  private async hide(e: Event) {
    const id = (e.currentTarget as HTMLElement).dataset.id!;
    this.error = "";
    try {
      await unwrap(client.setPhotoHidden({ body: { id, hidden: true } }));
      await this.poll.runNow();
    } catch (error) {
      this.error = `Foto nicht ausgeblendet: ${errorMessage(error)}`;
    }
  }
}
