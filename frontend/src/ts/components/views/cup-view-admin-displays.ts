import { css, html, LitElement, nothing } from "lit";
import { customElement, state } from "lit/decorators.js";
import { consume } from "@lit/context";
import { repeat } from "lit/directives/repeat.js";
import { failureText, unwrap } from "../../api";
import { LivePoll } from "../../live-socket";
import { client, type schemas } from "../../apiClient";
import { isPin } from "../../displays";
import { adminStyles } from "../../styles/admin";
import { iconStyles, resetStyles } from "../../styles/base";
import { type User, userContext } from "../../contexts/user";
import { can } from "../../roles";
import { formatDate, formatDateTime } from "../../utils";
import "../elements/cup-info-board-states.js";

type Display = schemas.Display;

/**
 * Anzeigen (Admin, `control_music`): the paired displays with their state, and
 * the field to pair a board by the PIN it shows. The board's QR code opens
 * this view with `?pin=` filled in. With `manage_competition` also the info
 * board states.
 */
@customElement("cup-view-admin-displays")
export default class CupViewAdminDisplays extends LitElement {
  static override styles = [
    resetStyles,
    iconStyles,
    adminStyles,
    css`
      .page-pad {
        max-width: 72rem;
      }
      form {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 0.5rem;
        margin: 0.5rem 0;
      }
      .pin {
        width: 6em;
        letter-spacing: 0.15em;
      }
      .actions {
        display: flex;
        flex-wrap: wrap;
        gap: 0.25rem;
      }
    `,
  ];

  @consume({ context: userContext, subscribe: true })
  user: User | null = null;

  @state() displays?: Display[];
  @state() error: string | null = null;
  @state() pin = new URLSearchParams(location.search).get("pin") ?? "";
  @state() name = "";
  /** The display being renamed, with the name typed so far. */
  @state() renaming: { id: string; name: string } | null = null;
  @state() busy = false;

  // "Online" and the validity move with the clock, so the interval stays.
  poll = new LivePoll(
    this,
    () => ["displays"],
    (signal) => this.load(signal),
    5000,
    { slowMs: 5000 },
  );

  override connectedCallback() {
    super.connectedCallback?.();
    this.poll.runNow();
  }

  async load(signal?: AbortSignal) {
    this.displays = await unwrap(client.listDisplays({ signal }));
  }

  /** Runs a command, then reloads the list; shows its error otherwise. */
  private async run(context: string, command: () => Promise<unknown>) {
    this.busy = true;
    this.error = null;
    try {
      await command();
      await this.load();
      return true;
    } catch (error) {
      this.error = failureText(context, error);
      return false;
    } finally {
      this.busy = false;
    }
  }

  private async onPair(event: SubmitEvent) {
    event.preventDefault();
    const paired = await this.run("Koppeln fehlgeschlagen", () =>
      unwrap(
        client.pairDisplay({
          body: { pin: this.pin, name: this.name.trim() },
        }),
      ),
    );
    if (paired) {
      this.pin = "";
      this.name = "";
    }
  }

  private async onRename(event: SubmitEvent) {
    event.preventDefault();
    const renaming = this.renaming;
    if (
      renaming &&
      (await this.run("Umbenennen fehlgeschlagen", () =>
        unwrap(
          client.renameDisplay({
            body: { id: renaming.id, name: renaming.name.trim() },
          }),
        ),
      ))
    ) {
      this.renaming = null;
    }
  }

  private idOf(event: Event) {
    return (event.currentTarget as HTMLElement).dataset.id ?? "";
  }

  private onPinInput(event: Event) {
    this.pin = (event.target as HTMLInputElement).value.trim();
  }

  private onNameInput(event: Event) {
    this.name = (event.target as HTMLInputElement).value;
  }

  private onRenameInput(event: Event) {
    if (this.renaming) {
      this.renaming = {
        id: this.renaming.id,
        name: (event.target as HTMLInputElement).value,
      };
    }
  }

  private onStartRename(event: Event) {
    const id = this.idOf(event);
    const display = this.displays?.find((d) => d.id === id);
    this.renaming = display ? { id, name: display.name } : null;
  }

  private onCancelRename() {
    this.renaming = null;
  }

  private onRevoke(event: Event) {
    const id = this.idOf(event);
    return this.run("Entkoppeln fehlgeschlagen", () =>
      unwrap(client.revokeDisplay({ body: { id } })),
    );
  }

  private onDelete(event: Event) {
    const id = this.idOf(event);
    return this.run("Löschen fehlgeschlagen", () =>
      unwrap(client.deleteDisplay({ body: { id } })),
    );
  }

  private validity(display: Display) {
    switch (display.validity) {
      case "valid":
        return `gültig bis ${display.valid_until ? formatDate(display.valid_until) : ""}`;
      case "expired":
        return "abgelaufen";
      case "revoked":
        return "entkoppelt";
    }
  }

  private renderPairing() {
    return html`<form @submit=${this.onPair}>
      <label>
        Bildschirm koppeln
        <input
          class="inline pin"
          inputmode="numeric"
          maxlength="6"
          placeholder="Code"
          autocomplete="off"
          .value=${this.pin}
          @input=${this.onPinInput}
        />
      </label>
      ${
        isPin(this.pin)
          ? html`<input
                class="inline"
                required
                placeholder="Name, z. B. Eingang"
                aria-label="Name des Bildschirms"
                .value=${this.name}
                @input=${this.onNameInput}
              />
              <button
                class="btn primary small"
                ?disabled=${this.busy || !this.name.trim()}
              >
                Koppeln
              </button>`
          : nothing
      }
    </form>`;
  }

  private renderName(display: Display) {
    const renaming = this.renaming;
    if (renaming?.id !== display.id) {
      return display.name;
    }
    return html`<form @submit=${this.onRename}>
      <input
        class="inline"
        required
        aria-label="Neuer Name"
        .value=${renaming.name}
        @input=${this.onRenameInput}
      />
      <button class="btn primary small" ?disabled=${this.busy || !renaming.name.trim()}>
        Speichern
      </button>
      <button type="button" class="btn small" @click=${this.onCancelRename}>
        Abbrechen
      </button>
    </form>`;
  }

  private renderList(displays: Display[]) {
    if (!displays.length) {
      return html`<p class="empty">Noch keine Bildschirme gekoppelt.</p>`;
    }
    return html`<div class="scroll"><table class="dense">
      <thead>
        <tr>
          <th>Name</th>
          <th>Status</th>
          <th>Gekoppelt</th>
          <th>Gültigkeit</th>
          <th class="actions"></th>
        </tr>
      </thead>
      <tbody>
        ${repeat(
          displays,
          (display) => display.id,
          (
            display,
          ) => html`<tr class=${display.validity === "valid" ? "" : "muted"}>
            <td>${this.renderName(display)}</td>
            <td>
              <span class="chip ${display.online ? "ok" : "muted"}">
                ${display.online ? "online" : "offline"}
              </span>
              ${
                display.last_seen_at
                  ? html`<span class="muted">zuletzt ${formatDateTime(display.last_seen_at)}</span>`
                  : nothing
              }
            </td>
            <td>
              ${formatDateTime(display.paired_at)}${
                display.paired_by ? ` von ${display.paired_by}` : ""
              }
            </td>
            <td>${this.validity(display)}</td>
            <td>
              <div class="actions">
                ${
                  this.renaming?.id === display.id
                    ? nothing
                    : html`<button
                        class="btn small"
                        ?disabled=${this.busy}
                        data-id=${display.id}
                        @click=${this.onStartRename}
                      >
                        Umbenennen
                      </button>`
                }
                ${
                  display.validity === "revoked"
                    ? nothing
                    : html`<button
                        class="btn small"
                        ?disabled=${this.busy}
                        data-id=${display.id}
                        @click=${this.onRevoke}
                      >
                        Entkoppeln
                      </button>`
                }
                <button
                  class="btn danger small"
                  ?disabled=${this.busy}
                  data-id=${display.id}
                  @click=${this.onDelete}
                >
                  Löschen
                </button>
              </div>
            </td>
          </tr>`,
        )}
      </tbody>
    </table></div>`;
  }

  override render() {
    return html`<div class="page-pad">
      <h1>Anzeigen</h1>
      <p>
        Gekoppelte Bildschirme zeigen das Info-Board ohne Anmeldung, bis sie
        entkoppelt werden oder der Wettkampf einen Tag vorbei ist.
      </p>
      ${this.renderPairing()}
      ${
        this.error
          ? html`<div class="error-banner" role="alert">${this.error}</div>`
          : nothing
      }
      ${this.displays ? this.renderList(this.displays) : html`<p class="empty">Lädt…</p>`}
      ${
        can(this.user, "manage_competition")
          ? html`<cup-info-board-states></cup-info-board-states>`
          : nothing
      }
    </div>`;
  }
}
