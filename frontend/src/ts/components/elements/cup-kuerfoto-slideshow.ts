import { css, html, LitElement, type PropertyValues } from "lit";
import { customElement, property, state } from "lit/decorators.js";
import { Slideshow } from "../../kuerfotos";

const load = async (url: string) => {
  const image = new Image();
  image.alt = "Kürfoto";
  image.src = url;
  await image.decode();
  return image;
};

/**
 * The shown act's Kürfotos on the info board, one at a time. Its content
 * stands in while there is no photo to show.
 */
@customElement("cup-kuerfoto-slideshow")
export default class CupKuerfotoSlideshow extends LitElement {
  static override styles = css`
    :host {
      display: flex;
      flex-direction: column;
      align-items: center;
      justify-content: center;
    }

    img {
      width: 100%;
      height: 100%;
      min-height: 0;
      object-fit: contain;
      /* Each photo is a new element, which fades in. */
      animation: fade 0.5s;
    }

    @keyframes fade {
      from {
        opacity: 0;
      }
    }

    @media (prefers-reduced-motion: reduce) {
      img {
        animation: none;
      }
    }

    ::slotted(*) {
      width: 100%;
      min-height: 0;
    }
  `;

  @property({ attribute: false }) photos: string[] = [];
  /** The loaded element itself, so showing it doesn't request it again. */
  @state() private image?: HTMLImageElement;
  private slideshow = new Slideshow(load, (image) => (this.image = image));

  /** Moved within the page, it is disconnected and connected again. */
  override connectedCallback() {
    super.connectedCallback?.();
    this.slideshow.resume();
  }

  override disconnectedCallback() {
    super.disconnectedCallback?.();
    this.slideshow.stop();
  }

  override updated(changed: PropertyValues<this>) {
    if (changed.has("photos")) {
      this.slideshow.set(this.photos);
    }
  }

  override render() {
    return this.image ?? html`<slot></slot>`;
  }
}
