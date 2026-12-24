import { css, html, LitElement, nothing } from "lit";
import { customElement, state } from "lit/decorators.js";
import { errorMessage, failureText, PollController, unwrap } from "../../api";
import { client, type schemas } from "../../apiClient";
import { adminStyles } from "../../styles/admin";
import { resetStyles } from "../../styles/base";
import { formatDateTime } from "../../utils";

/**
 * The push between the rack in the hall and this server (Systemadmin,
 * `manage_system`, ADR 0044): the switch on the receiving server, how pushing
 * goes on the rack, and nothing on a server that is neither.
 */
@customElement("cup-rack-settings")
export class CupRackSettings extends LitElement {
  static override styles = [
    resetStyles,
    adminStyles,
    css`
      p {
        padding: 0.25rem 0.5rem;
      }
    `,
  ];

  @state() private settings: schemas.RackSettings | null = null;
  @state() private error = "";

  private poll = new PollController(this, 5000, (signal) => this.load(signal));

  override connectedCallback() {
    super.connectedCallback?.();
    void this.poll.runNow();
  }

  private async load(signal?: AbortSignal) {
    try {
      this.settings = await unwrap(client.getRackSettings({ signal }));
      this.error = "";
    } catch (error) {
      this.error = failureText(
        "Rack-Status konnte nicht geladen werden",
        error,
      );
    }
  }

  private async onSwitch(e: Event) {
    const input = e.currentTarget as HTMLInputElement;
    try {
      await unwrap(
        client.setRackInCharge({ body: { in_charge: input.checked } }),
      );
    } catch (error) {
      input.checked = !input.checked;
      alert(
        `Rack-Betrieb konnte nicht geändert werden: ${errorMessage(error)}`,
      );
    }
    this.poll.request();
  }

  private renderReceiver({ in_charge, plan }: schemas.RackSettings) {
    return html`<p>
        <label
          ><input
            type="checkbox"
            .checked=${in_charge}
            @change=${this.onSwitch}
          />
          Das Rack in der Halle führt den Wettkampf (Änderungen auf diesem
          Server sind gesperrt)</label
        >
      </p>
      ${
        in_charge
          ? html`<p>
              ${
                plan
                  ? html`Zuletzt empfangen: ${formatDateTime(plan.received_at)},
                    Stand: ${formatDateTime(plan.made_at)}`
                  : "Noch kein Zeitplan vom Rack empfangen."
              }
            </p>`
          : nothing
      }`;
  }

  private renderRack({
    server,
    last_success,
    last_error,
  }: schemas.RackPushStatus) {
    return html`<p>Dieser Server ist das Rack und sendet an ${server}.</p>
      ${
        last_error
          ? html`<p class="error-banner" role="alert">${last_error}</p>`
          : nothing
      }
      <p>
        ${
          last_success
            ? `Zuletzt erfolgreich gesendet: ${formatDateTime(last_success)}`
            : "Noch nicht erfolgreich gesendet."
        }
      </p>`;
  }

  override render() {
    const { settings } = this;
    if (!settings?.push && !settings?.accepts_pushes) {
      return this.error
        ? html`<p class="error-banner" role="alert">${this.error}</p>`
        : nothing;
    }
    return html`<h2>Rack in der Halle</h2>
      ${
        this.error
          ? html`<p class="error-banner" role="alert">${this.error}</p>`
          : nothing
      }
      ${settings.push ? this.renderRack(settings.push) : this.renderReceiver(settings)}`;
  }
}
