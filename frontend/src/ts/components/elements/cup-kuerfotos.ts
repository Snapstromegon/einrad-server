import { consume } from "@lit/context";
import { css, html, LitElement, nothing } from "lit";
import { customElement, property, state } from "lit/decorators.js";
import { repeat } from "lit/directives/repeat.js";
import { failureText } from "../../api";
import type { schemas } from "../../apiClient";
import { type User, userContext } from "../../contexts/user";
import {
  kuerfotoStore,
  type LinkJob,
  watchKuerfotos,
} from "../../kuerfoto-store";
import { thumbnailUrl } from "../../kuerfotos";
import { can } from "../../roles";
import { adminStyles, touchStyles } from "../../styles/admin";
import { iconStyles, resetStyles } from "../../styles/base";
import "./cup-kuerfoto-picker.js";

type Kuerfoto = schemas.Kuerfoto;

/**
 * An act's Kürfotos; with `manage_act_photos` also link, unlink and retry.
 * The page loads them (`kuerfotoStore.load`).
 *
 * `<cup-kuerfotos act-id=${act.id} act-label="Max Müller">`
 */
@customElement("cup-kuerfotos")
export default class CupKuerfotos extends LitElement {
  static override styles = [
    resetStyles,
    iconStyles,
    adminStyles,
    touchStyles,
    css`
      ul {
        display: grid;
        grid-template-columns: repeat(auto-fill, minmax(8.5rem, 1fr));
        gap: 0.5rem;
        list-style: none;
      }

      ul:not(:empty) {
        margin-bottom: 0.5rem;
      }

      li {
        display: flex;
        flex-direction: column;
        gap: 0.25rem;
        padding: 0.25rem;
        border: 1px solid var(--color-border);
        border-radius: 4px;
      }

      li.bad {
        border-color: var(--color-error-border);
        background: var(--color-error-soft);
      }

      img,
      .placeholder {
        width: 100%;
        aspect-ratio: 4 / 3;
        object-fit: contain;
        background: var(--color-surface-2);
      }

      .placeholder {
        display: grid;
        place-items: center;
        align-content: center;
        padding: 0.25rem;
        text-align: center;
        overflow-wrap: anywhere;
      }

      progress {
        width: 100%;
      }

      li .btn {
        margin-top: auto;
        white-space: normal;
      }
    `,
  ];

  @property({ attribute: "act-id" }) actId = "";
  /** Names the act in the picker. */
  @property({ attribute: "act-label" }) actLabel = "";
  /** Where the page offers the photos itself. */
  @property({ attribute: "no-picker", type: Boolean }) noPicker = false;

  @consume({ context: userContext, subscribe: true })
  user: User | null = null;

  @state() private picking = false;
  @state() private error = "";

  constructor() {
    super();
    watchKuerfotos(this);
  }

  override willUpdate(changed: Map<PropertyKey, unknown>) {
    // The live tab reuses the element for the next act.
    if (changed.has("actId")) {
      this.picking = false;
      this.error = "";
    }
  }

  override render() {
    const canEdit = can(this.user, "manage_act_photos");
    const photos = kuerfotoStore.of(this.actId);
    const jobs = kuerfotoStore.jobsOf(this.actId);
    return html`${
      this.error
        ? html`<div class="error-banner" role="alert">${this.error}</div>`
        : nothing
    }
      <ul aria-label="Kürfotos">
        ${repeat(
          photos,
          (photo) => photo.id,
          (photo, i) => this.renderPhoto(photo, i + 1, canEdit),
        )}${repeat(jobs, (job) => this.renderJob(job))}
      </ul>
      ${
        !photos.length && !jobs.length
          ? html`<p class="muted">
              ${kuerfotoStore.loaded ? "Noch keine Kürfotos." : "Lädt…"}
            </p>`
          : nothing
      }
      ${
        canEdit && !this.noPicker
          ? html`<button
              class="btn"
              @click=${this.openPicker}
            >
              <span class="material-icon" aria-hidden="true"
                >add_a_photo</span
              >
              Fotos verknüpfen
            </button>`
          : nothing
      }
      ${
        this.picking
          ? html`<cup-kuerfoto-picker
              act-id=${this.actId}
              act-label=${this.actLabel}
              @close-picker=${this.closePicker}
            ></cup-kuerfoto-picker>`
          : nothing
      }`;
  }

  private renderPhoto(photo: Kuerfoto, number: number, canEdit: boolean) {
    const busy = kuerfotoStore.busy.has(photo.id);
    const reachable = photo.status === "available";
    return html`<li class=${reachable ? "" : "bad"}>
      ${
        reachable
          ? html`<a href=${photo.image_url} target="_blank" rel="noopener"
              ><img
                src=${thumbnailUrl(photo.image_url)}
                loading="lazy"
                alt="Kürfoto ${number}"
            /></a>`
          : html`<div class="placeholder">
                <b class="text-bad">nicht erreichbar</b>
                <span class="small">${photo.error}</span>
              </div>
              ${
                canEdit
                  ? html`<button
                      class="btn"
                      ?disabled=${busy}
                      data-id=${photo.id}
                      @click=${this.retry}
                    >
                      ${busy ? "Lädt…" : "Erneut versuchen"}
                    </button>`
                  : nothing
              }`
      }
      ${
        canEdit
          ? html`<button
              class="btn danger"
              aria-label="Kürfoto ${number} entfernen"
              ?disabled=${busy}
              data-id=${photo.id}
              @click=${this.unlink}
            >
              Entfernen
            </button>`
          : nothing
      }
    </li>`;
  }

  private renderJob(job: LinkJob) {
    return html`<li class=${job.error ? "bad" : ""}>
      ${
        job.preview
          ? html`<img src=${job.preview} alt="" />`
          : html`<div class="placeholder small">
              ${"url" in job.source ? job.source.url : nothing}
            </div>`
      }
      ${
        job.error
          ? html`<span class="text-bad small" role="alert"
                >Nicht verknüpft: ${job.error}</span
              >
              <button
                class="btn"
                data-index=${kuerfotoStore.jobsOf(this.actId).indexOf(job)}
                @click=${this.dismiss}
              >
                Verwerfen
              </button>`
          : html`<progress aria-label="Foto wird geholt"></progress>
              <span class="small muted">wird geholt…</span>`
      }
    </li>`;
  }

  private openPicker() {
    this.picking = true;
  }

  private closePicker() {
    this.picking = false;
  }

  private dismiss(e: Event) {
    const { index } = (e.currentTarget as HTMLElement).dataset;
    const job = kuerfotoStore.jobsOf(this.actId)[Number(index)];
    if (job) kuerfotoStore.dismiss(job);
  }

  private async unlink(e: Event) {
    const { id } = (e.currentTarget as HTMLElement).dataset;
    const photo = kuerfotoStore.of(this.actId).find((p) => p.id === id);
    if (!photo) return;
    if (!confirm("Dieses Kürfoto entfernen?")) return;
    this.error = "";
    try {
      await kuerfotoStore.unlink(photo);
    } catch (error) {
      this.error = failureText("Foto nicht entfernt", error);
    }
  }

  private async retry(e: Event) {
    const id = (e.currentTarget as HTMLElement).dataset.id!;
    this.error = "";
    try {
      const error = await kuerfotoStore.retry(id);
      if (error) this.error = `Foto nicht geholt: ${error}`;
    } catch (error) {
      this.error = failureText("Foto nicht geholt", error);
    }
  }
}
