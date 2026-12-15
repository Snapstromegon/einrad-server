import { css, html, LitElement, nothing } from "lit";
import { customElement, property, state } from "lit/decorators.js";
import { failureText, unwrap } from "../../api";
import { client, type schemas } from "../../apiClient";
import { text } from "../../form-data";
import { adminStyles } from "../../styles/admin";
import { iconStyles, resetStyles } from "../../styles/base";

type Kept = schemas.FederationRepresentatives;
type Person = Kept["representatives"][number];
type Group = Kept["groups"][number];

/**
 * Keeps the federation representatives (Verbandsvertreter) and their groups
 * for all events (System, #415). A person is stored once and can be in
 * several groups; events use whole groups. Fires `changed` after every save
 * or delete so the owner can load the data again.
 */
@customElement("cup-federation-representatives")
export default class CupFederationRepresentatives extends LitElement {
  static override styles = [
    resetStyles,
    iconStyles,
    adminStyles,
    css`
      /* Each frame's Speichern saves only what's inside. */
      section {
        max-width: 64rem;
        margin-top: 0.75rem;
        padding: 0.5rem 0.75rem 0.75rem;
        border: 1px dashed var(--color-border);
        border-radius: 4px;
      }

      h3 {
        margin-top: 0;
      }

      .row {
        display: flex;
        flex-wrap: wrap;
        gap: 0.5rem;
        align-items: center;
        padding: 0.25rem 0;
        border-top: 1px solid var(--color-border);
      }

      fieldset label {
        display: block;
      }
    `,
  ];

  @property({ attribute: false }) data: Kept = {
    representatives: [],
    groups: [],
    presets: [],
  };
  @state() private editingPerson: Person | null = null;
  @state() private editingGroup: Group | null = null;
  @state() private busy = false;
  @state() private error = "";

  override render() {
    return html`${
      this.error
        ? html`<div class="error-banner" role="alert">${this.error}</div>`
        : nothing
    }
    ${this.renderPeople()} ${this.renderGroups()}`;
  }

  private renderPeople() {
    const editing = this.editingPerson;
    const rows = this.data.representatives.map(
      (person) =>
        html`<div class="row">
          <b>${person.name}</b> ${person.email}
          ${person.label ? html`<span class="muted">${person.label}</span>` : nothing}
          <button class="btn" data-id=${person.id} ?disabled=${this.busy} @click=${this.editPerson}>
            Bearbeiten
          </button>
          <button class="btn danger" data-id=${person.id} ?disabled=${this.busy} @click=${this.deletePerson}>
            Löschen
          </button>
        </div>`,
    );
    return html`<section>
      <h3>Verbandsvertreter</h3>
      <p class="muted">
        Jede Person einmal; Löschen nimmt sie auch aus allen Gruppen.
      </p>
      ${rows}
      <form @submit=${this.savePerson}>
        <h4>${editing ? "Verbandsvertreter bearbeiten" : "Verbandsvertreter hinzufügen"}</h4>
        <input class="inline" name="name" placeholder="Name" aria-label="Name" required .value=${editing?.name ?? ""} />
        <input class="inline" name="email" type="email" placeholder="E-Mail" aria-label="E-Mail" required .value=${editing?.email ?? ""} />
        <input class="inline" name="label" placeholder="Bezeichnung, z. B. Verband" aria-label="Bezeichnung" .value=${editing?.label ?? ""} />
        <button class="btn" ?disabled=${this.busy}>Speichern</button>
        ${editing ? html`<button type="button" class="btn" @click=${this.cancelPerson}>Abbrechen</button>` : nothing}
      </form>
    </section>`;
  }

  private renderGroups() {
    const editing = this.editingGroup;
    const names = new Map(this.data.representatives.map((p) => [p.id, p.name]));
    const rows = this.data.groups.map(
      (group) =>
        html`<div class="row">
          <b>${group.name}</b>
          <span class="muted">${group.members.map((id) => names.get(id)).join(", ") || "keine Mitglieder"}</span>
          <button class="btn" data-id=${group.id} ?disabled=${this.busy} @click=${this.editGroup}>
            Bearbeiten
          </button>
          <button class="btn danger" data-id=${group.id} ?disabled=${this.busy} @click=${this.deleteGroup}>
            Löschen
          </button>
        </div>`,
    );
    const boxes = this.data.representatives.map(
      (person) =>
        html`<label
          ><input
            type="checkbox"
            name="member"
            .value=${person.id}
            .checked=${editing?.members.includes(person.id) ?? false}
          />
          ${person.name}${person.label ? html` · ${person.label}` : nothing}</label
        >`,
    );
    const existing = new Set(this.data.groups.map((g) => g.name));
    const imports = this.data.presets
      .filter((preset) => !existing.has(preset.name))
      .map(
        (preset) =>
          html`<button
            class="btn"
            data-name=${preset.name}
            title=${preset.members.map((m) => m.name).join(", ")}
            ?disabled=${this.busy}
            @click=${this.importPreset}
          >
            <span class="material-icon">download</span> Vorlage „${preset.name}“
            importieren
          </button>`,
      );
    return html`<section>
      <h3>Gruppen</h3>
      <p class="muted">
        Veranstaltungen übernehmen ganze Gruppen; Änderungen gelten dort
        sofort. Eine verwendete Gruppe lässt sich nicht löschen.
      </p>
      ${rows}
      ${imports.length ? html`<div class="toolbar">${imports}</div>` : nothing}
      <form @submit=${this.saveGroup}>
        <h4>${editing ? "Gruppe bearbeiten" : "Gruppe hinzufügen"}</h4>
        <input class="inline" name="name" placeholder="Name" aria-label="Name der Gruppe" required .value=${editing?.name ?? ""} />
        <fieldset>
          <legend>Mitglieder</legend>
          ${boxes}
        </fieldset>
        <button class="btn" ?disabled=${this.busy}>Speichern</button>
        ${editing ? html`<button type="button" class="btn" @click=${this.cancelGroup}>Abbrechen</button>` : nothing}
      </form>
    </section>`;
  }

  /** Runs `change`; on success tells the owner the data changed. */
  private async run(context: string, change: () => Promise<unknown>) {
    this.error = "";
    this.busy = true;
    try {
      await change();
      this.dispatchEvent(new Event("changed"));
      return true;
    } catch (error) {
      this.error = failureText(context, error);
      return false;
    } finally {
      this.busy = false;
    }
  }

  private savePerson = async (event: SubmitEvent) => {
    event.preventDefault();
    const form = event.target as HTMLFormElement;
    const data = new FormData(form);
    const body = {
      id: this.editingPerson?.id ?? null,
      name: text(data, "name"),
      email: text(data, "email"),
      label: text(data, "label"),
    };
    if (
      await this.run("Verbandsvertreter nicht gespeichert", () =>
        unwrap(client.saveFederationRepresentative({ body })),
      )
    ) {
      this.editingPerson = null;
      form.reset();
    }
  };

  private saveGroup = async (event: SubmitEvent) => {
    event.preventDefault();
    const form = event.target as HTMLFormElement;
    const data = new FormData(form);
    const body = {
      id: this.editingGroup?.id ?? null,
      name: text(data, "name"),
      members: data.getAll("member") as string[],
    };
    if (
      await this.run("Gruppe nicht gespeichert", () =>
        unwrap(client.saveFederationRepresentativeGroup({ body })),
      )
    ) {
      this.editingGroup = null;
      form.reset();
    }
  };

  private editPerson(event: Event) {
    const id = (event.currentTarget as HTMLElement).dataset.id;
    this.editingPerson =
      this.data.representatives.find((p) => p.id === id) ?? null;
  }

  private editGroup(event: Event) {
    const id = (event.currentTarget as HTMLElement).dataset.id;
    this.editingGroup = this.data.groups.find((g) => g.id === id) ?? null;
  }

  private cancelPerson() {
    this.editingPerson = null;
  }

  private cancelGroup() {
    this.editingGroup = null;
  }

  private deletePerson = (event: Event) => {
    const id = (event.currentTarget as HTMLElement).dataset.id ?? "";
    return this.run("Verbandsvertreter nicht gelöscht", () =>
      unwrap(client.deleteFederationRepresentative({ body: { id } })),
    );
  };

  private importPreset = (event: Event) => {
    const name = (event.currentTarget as HTMLElement).dataset.name ?? "";
    return this.run("Vorlage nicht importiert", () =>
      unwrap(client.importFederationRepresentativePreset({ body: { name } })),
    );
  };

  private deleteGroup = (event: Event) => {
    const id = (event.currentTarget as HTMLElement).dataset.id ?? "";
    return this.run("Gruppe nicht gelöscht", () =>
      unwrap(client.deleteFederationRepresentativeGroup({ body: { id } })),
    );
  };
}
