import { css, html, LitElement, nothing } from "lit";
import { customElement, property } from "lit/decorators.js";
import type { schemas } from "../../apiClient";
import { textScale } from "../../awards";
import { breakImage } from "../../utils";
import "./cup-fotobox.js";
import "./cup-kuerfoto-slideshow.js";

/**
 * The info board's ceremony screen (ADR 0043): a group's title, or a placed
 * act with its photos beside its place and names. It gets only what is shown
 * now. Sizes are in `cqh`, as in `cup-board-state`.
 */
@customElement("cup-award-screen")
export default class CupAwardScreen extends LitElement {
  static override styles = css`
    * {
      margin: 0;
      padding: 0;
      box-sizing: border-box;
      font-family: "Mona Sans";
    }

    :host {
      display: flex;
      flex-direction: column;
      align-items: center;
      justify-content: center;
      gap: 2cqh;
      width: 100%;
      height: 100%;
      min-height: 0;
      text-align: center;
      overflow-wrap: anywhere;
      text-wrap: balance;
    }

    h1 {
      font-size: 10cqh;
    }

    h2 {
      font-size: 7cqh;
    }

    .picture {
      flex: 1;
      width: 100%;
      min-height: 0;
    }

    /* Photos beside the details; either alone takes the whole width. */
    .act {
      display: flex;
      align-items: center;
      gap: 3cqh;
      width: 100%;
      height: 100%;
      min-height: 0;

      & > * {
        flex: 1;
        min-width: 0;
        min-height: 0;
      }

      & > .photos {
        flex: 1.3;
        height: 100%;

        & > * {
          width: 100%;
          height: 100%;
        }
      }
    }

    .details {
      display: flex;
      flex-direction: column;
      align-items: center;
      gap: 2cqh;

      & .group {
        font-size: calc(4cqh * var(--scale));
      }

      & .place {
        font-size: calc(11cqh * var(--scale));
        font-weight: 800;
        line-height: 1.1;
      }

      & .names {
        font-size: calc(6cqh * var(--scale));
        line-height: 1.15;
        list-style: none;
      }

      & .act-name {
        font-size: calc(4cqh * var(--scale));
        font-style: italic;
      }

      & .clubs {
        font-size: calc(3cqh * var(--scale));
      }

      /* One after the other, all there within a second. */
      & > * {
        animation: rise 0.4s ease both;
        animation-delay: calc(0.3s + var(--i) * 0.08s);
      }
    }

    @keyframes rise {
      from {
        opacity: 0;
        transform: translateY(2cqh);
      }
    }

    @media (prefers-reduced-motion: reduce) {
      .details > * {
        animation: none;
      }
    }
  `;

  @property({ attribute: false }) screen?: schemas.AwardScreen;
  /** Whether the state has the break image: else no screen shows it. */
  @property({ attribute: false }) breakImage = false;

  private renderBreakImage() {
    return html`<cup-fotobox src=${breakImage()} auto-reload></cup-fotobox>`;
  }

  override render() {
    const screen = this.screen;
    if (!screen) {
      return nothing;
    }
    const entry = screen.entry;
    // `null`: the event shows no photos; empty: the act has none.
    const photos = entry?.photos;
    // Without the break image, an act without photos has no picture.
    const pictured = !!photos && (photos.length > 0 || this.breakImage);
    if (!entry || (!pictured && !entry.names.length)) {
      return html`${
        this.breakImage
          ? html`<div class="picture">${this.renderBreakImage()}</div>`
          : nothing
      }
        <h1>Siegerehrung</h1>
        <h2>${screen.group}</h2>`;
    }
    const names = entry.names.map((name) => html`<li>${name}</li>`);
    const scale = textScale([
      screen.group,
      ...entry.names,
      entry.act_name ?? "",
      ...entry.clubs,
    ]);
    return html`<div class="act">
      ${
        pictured
          ? html`<div class="photos">
              ${
                photos.length
                  ? html`<cup-kuerfoto-slideshow
                      .photos=${photos}
                    ></cup-kuerfoto-slideshow>`
                  : this.renderBreakImage()
              }
            </div>`
          : nothing
      }
      ${
        entry.names.length
          ? html`<div class="details" style="--scale: ${scale}">
              <h3 class="group" style="--i: 0">${screen.group}</h3>
              ${
                entry.place
                  ? html`<p class="place" style="--i: 1">${entry.place}. Platz</p>`
                  : nothing
              }
              <ul class="names" style="--i: 2">
                ${names}
              </ul>
              ${
                entry.act_name
                  ? html`<p class="act-name" style="--i: 3">
                      ${entry.act_name}
                    </p>`
                  : nothing
              }
              <p class="clubs" style="--i: 4">${entry.clubs.join(" · ")}</p>
            </div>`
          : nothing
      }
    </div>`;
  }
}
