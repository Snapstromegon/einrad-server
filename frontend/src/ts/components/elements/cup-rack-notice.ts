import { css, html, LitElement, nothing } from "lit";
import { customElement, state } from "lit/decorators.js";
import { unwrap } from "../../api";
import { client } from "../../apiClient";
import { LivePoll } from "../../live-socket";
import { adminStyles } from "../../styles/admin";
import { resetStyles } from "../../styles/base";

/**
 * Says that changes are refused while the rack in the hall is in charge
 * (ADR 0044); shows nothing otherwise.
 */
@customElement("cup-rack-notice")
export class CupRackNotice extends LitElement {
  static override styles = [
    resetStyles,
    adminStyles,
    css`
      .warn-banner {
        margin: 0;
        border-width: 0 0 1px;
        white-space: normal;
      }
    `,
  ];

  @state() private inCharge = false;

  private poll = new LivePoll(
    this,
    () => ["timeplan"],
    async (signal) => {
      const status = await unwrap(client.getRackStatus({ signal }));
      this.inCharge = status.in_charge;
    },
    30_000,
  );

  override connectedCallback() {
    super.connectedCallback?.();
    void this.poll.runNow();
  }

  override render() {
    return this.inCharge
      ? html`<p class="warn-banner" role="status">
          Der Wettkampf läuft gerade auf dem Server in der Halle. Änderungen
          sind hier gesperrt.
        </p>`
      : nothing;
  }
}
