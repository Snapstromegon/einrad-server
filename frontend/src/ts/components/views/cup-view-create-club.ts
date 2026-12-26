import { html, LitElement, nothing } from "lit";
import { customElement, state } from "lit/decorators.js";
import { client } from "../../apiClient";
import "../elements/cup-centered-icon-box.js";
import { consume } from "@lit/context";
import {
  type SystemStatus,
  systemStatusContext,
} from "../../contexts/systemStatus";
import { competitionName } from "../../utils";
import { authStyles } from "../../styles/auth";
import { iconStyles, resetStyles } from "../../styles/base";
import "../ui/cup-banner.js";

@customElement("cup-view-create-club")
export default class CupViewCreateClub extends LitElement {
  static override styles = [resetStyles, iconStyles, authStyles];
  @state() error?: string = undefined;
  @consume({ context: systemStatusContext, subscribe: true })
  systemStatus: SystemStatus | null = null;

  override render() {
    return html`<cup-centered-icon-box>
      <form @submit=${this.createClub}>
        <h1>${competitionName(this.systemStatus?.competition)}</h1>
        <h2>Verein erstellen</h2>
        ${
          this.systemStatus?.can_create_club
            ? html`
              <p>
                Erstelle hier ale Trainer einen neuen Verein. Jeder Verein kann
                nur einmal existieren.
              </p>
              ${this.error ? html`<cup-banner tone="error">${this.error}</cup-banner>` : nothing}
              <label>
                Vereinsname
                <input
                  type="text"
                  name="clubName"
                  placeholder="Vereinsname"
                  required
                />
              </label>
              <div id="action-buttons">
                <button type="submit">
                  <i class="material-icon">add_circle</i> Verein erstellen
                </button>
              </div>
            `
            : html` <p>Die Registrierung ist geschlossen!</p> `
        }
      </form>
    </cup-centered-icon-box>`;
  }

  async createClub(event: SubmitEvent) {
    event.preventDefault();
    const form = event.target as HTMLFormElement;
    const formData = new FormData(form);
    const data = Object.fromEntries(formData.entries()) as {
      clubName: string;
    };

    const resp = await client.createClub({
      body: {
        name: data.clubName,
      },
      // Errors are shown below, not thrown.
      throwOnError: false,
    });

    if (resp.response.status === 404) {
      this.error = "E-Mail nicht gefunden.";
      return;
    }

    if (resp.error) {
      this.error = (resp.error as { message?: string }).message || "";
      return;
    }

    window.location.href = "/";
  }
}
