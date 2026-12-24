import { css, html, LitElement, nothing, type PropertyValues } from "lit";
import { customElement, property, state } from "lit/decorators.js";
import { keyed } from "lit/directives/keyed.js";
import { repeat } from "lit/directives/repeat.js";
import type { schemas } from "../../apiClient";
import { adminStyles } from "../../styles/admin";
import { resetStyles } from "../../styles/base";
import type { Clip, Part } from "../../timeline";
import { entryOf, type Intent, type NewEntry } from "../../timeline-edit";
import { formatDuration, parseDuration } from "../../utils";

const BLOCK = "block";
const CUSTOM = "custom";

/**
 * Changes what is selected in the timeline, or describes a new entry. Fires
 * `timeline-intent` with what should happen.
 */
@customElement("cup-timeline-form")
export default class CupTimelineForm extends LitElement {
  static override shadowRootOptions = {
    ...LitElement.shadowRootOptions,
    delegatesFocus: true,
  };

  static override styles = [
    resetStyles,
    adminStyles,
    css`
      :host {
        display: block;
        margin-bottom: 0.75rem;
      }

      fieldset {
        border: 0;
        margin: 0;
        padding: 0;
        min-width: 0;
      }

      form p {
        flex-basis: 100%;
      }

      form,
      .actions {
        display: flex;
        flex-wrap: wrap;
        align-items: end;
        gap: 0.5rem;
        margin-top: 0.75rem;
      }

      label {
        display: flex;
        flex-direction: column;
        gap: 2px;
        flex: 1 1 10rem;
        min-width: 0;
      }

      label[hidden] {
        display: none;
      }

      label.check {
        flex-direction: row;
        align-items: center;
      }

      @media (max-width: 700px) {
        .btn {
          min-height: 40px;
        }
      }
    `,
  ];

  /** The selection; without one the form adds an entry. */
  @property({ attribute: false }) clip?: Clip;
  /** An edit is being saved: nothing else can be sent. */
  @property({ type: Boolean }) busy = false;
  @property({ attribute: false }) piece?: Part;
  @property({ attribute: false }) entry?: schemas.TimeplanListEntry;
  /** The entries' ids in the order they move in. */
  @property({ attribute: false }) order: number[] = [];
  /** For a new entry: what it goes behind, `null` for the end. */
  @property({ attribute: false }) behind: number | null = null;
  /** For a new entry: where that is, in words. */
  @property() place = "";
  /** The titles of the entries in `order`, to move before one of them. */
  @property({ attribute: false }) titles = new Map<number, string>();
  /** For a start: the other blocks it can go to. */
  @property({ attribute: false }) blocks: Clip[] = [];
  @property({ attribute: false }) categories: schemas.Category[] = [];
  @property({ attribute: false }) finals: schemas.Final[] = [];

  /** What the new entry is; only its inputs show. */
  @state() private what = CUSTOM;

  /** What had the focus when saving began: disabling it took the focus. */
  private focused?: HTMLElement;

  /** A fresh form starts over, like its inputs. */
  override willUpdate(changed: PropertyValues<this>) {
    if (changed.has("behind") || (changed.has("clip") && !this.clip)) {
      this.what = CUSTOM;
    }
    if (changed.has("busy") && this.busy) {
      this.focused = this.shadowRoot?.activeElement as HTMLElement | undefined;
    }
  }

  /** Keyboard users carry on where they were, unless they have moved on. */
  override updated(changed: PropertyValues<this>) {
    const focused = this.focused;
    if (!changed.has("busy") || this.busy || !focused) {
      return;
    }
    this.focused = undefined;
    if (document.activeElement === document.body) {
      focused.focus();
      // Gone or disabled now: stay in the panel.
      if (document.activeElement === document.body) {
        this.focus();
      }
    }
  }

  /** The form last sent, for `saved()`. */
  private submitted?: HTMLFormElement;

  /**
   * What was sent is saved: its inputs follow the entry again. Otherwise the
   * next save would send them once more, over what someone else changed since.
   */
  saved() {
    this.submitted?.reset();
  }

  private onWhat(e: Event) {
    const select = e.currentTarget as HTMLSelectElement;
    this.what = select.value;
    // Hidden, an invalid duration would block the form without a word.
    if (select.form) {
      this.input(select.form, "duration")?.setCustomValidity("");
    }
  }

  private send(intent: Intent) {
    this.dispatchEvent(
      new CustomEvent<Intent>("timeline-intent", { detail: intent }),
    );
  }

  private input(form: HTMLFormElement, name: string) {
    return form.elements.namedItem(name) as HTMLInputElement | null;
  }

  /** The duration typed, `undefined` (and marked) if it isn't one. */
  private duration(input: HTMLInputElement) {
    const seconds = parseDuration(input.value);
    input.setCustomValidity(
      seconds === null ? "Dauer als m:ss oder in Sekunden" : "",
    );
    input.reportValidity();
    return seconds ?? undefined;
  }

  private onTyped(e: Event) {
    (e.target as HTMLInputElement).setCustomValidity?.("");
  }

  private onSaveEntry(e: SubmitEvent) {
    e.preventDefault();
    const form = e.target as HTMLFormElement;
    this.submitted = form;
    const label = this.input(form, "label");
    const duration = this.input(form, "duration");
    const internal = this.input(form, "internal");
    const warmup = this.input(form, "warmup");
    const id = this.entry?.id ?? 0;
    const changes: Extract<Intent, { type: "edit" }>["changes"] = {};
    if (label && label.value !== label.defaultValue) {
      changes.label = label.value.trim() || null;
    }
    if (duration && duration.value !== duration.defaultValue) {
      const seconds = this.duration(duration);
      if (seconds === undefined) {
        return;
      }
      changes.duration_seconds = seconds;
    }
    if (internal && internal.checked !== internal.defaultChecked) {
      changes.internal = internal.checked;
    }
    if (warmup && warmup.value !== warmup.defaultValue) {
      const seconds = warmup.value.trim() ? this.duration(warmup) : null;
      if (seconds === undefined) {
        return;
      }
      this.send({ type: "warmup", id, seconds });
    } else if (Object.keys(changes).length) {
      this.send({ type: "edit", id, changes });
    }
  }

  private onSaveBreak(e: SubmitEvent) {
    e.preventDefault();
    const form = e.target as HTMLFormElement;
    this.submitted = form;
    const label = this.input(form, "label");
    const duration = this.input(form, "duration");
    const seconds = duration && this.duration(duration);
    if (!this.clip || !this.piece || !label || seconds === undefined) {
      return;
    }
    this.send({
      type: "edit-break",
      block: entryOf(this.clip),
      slot: this.piece.item.id,
      label: label.value.trim(),
      seconds: seconds ?? 0,
    });
  }

  private onAdd(e: SubmitEvent) {
    e.preventDefault();
    const form = e.target as HTMLFormElement;
    const what = this.input(form, "what")?.value ?? CUSTOM;
    const label = this.input(form, "label")?.value.trim() || null;
    const duration = this.input(form, "duration");
    const earliest = this.input(form, "earliest")?.value;
    const [type, id] = what.split(":");
    let seconds: number | undefined;
    if (what === CUSTOM) {
      seconds = duration ? this.duration(duration) : undefined;
      if (seconds === undefined) {
        return;
      }
    }
    const entry: NewEntry = {
      kind: what === CUSTOM ? "custom" : "acts",
      category_id: type === "category" ? id : null,
      final_id: type === "final" ? id : null,
      label: type === "category" || type === "final" ? null : label,
      duration_seconds: seconds ?? null,
      earliest_start_time: earliest ? new Date(earliest).toISOString() : null,
      show_photos: true,
      internal: what === CUSTOM && !!this.input(form, "internal")?.checked,
    };
    this.send({ type: "add", after: this.behind, entry });
  }

  private onStep(e: Event) {
    const up = (e.currentTarget as HTMLElement).dataset.step === "up";
    const { clip, piece } = this;
    if (!clip) {
      return;
    }
    if (piece) {
      const ids = clip.parts
        .filter((p) => p.item.kind !== "warm_up")
        .map((p) => p.item.id);
      const index = ids.indexOf(piece.item.id);
      const before = ids[up ? index - 1 : index + 2] ?? null;
      this.send({
        type: "move-slot",
        from: entryOf(clip),
        slot: piece.item.id,
        to: entryOf(clip),
        before,
      });
      return;
    }
    const index = this.order.indexOf(entryOf(clip));
    const before = this.order[up ? index - 1 : index + 2] ?? null;
    this.send({ type: "move", id: entryOf(clip), before });
  }

  private onMoveBefore(e: Event) {
    const select = e.currentTarget as HTMLSelectElement;
    const value = select.value;
    select.value = "";
    if (value && this.clip) {
      this.send({
        type: "move",
        id: entryOf(this.clip),
        before: value === "end" ? null : Number(value),
      });
    }
  }

  private onToBlock(e: Event) {
    const select = e.currentTarget as HTMLSelectElement;
    const to = Number(select.value);
    select.value = "";
    if (to && this.clip && this.piece) {
      this.send({
        type: "move-slot",
        from: entryOf(this.clip),
        slot: this.piece.item.id,
        to,
        before: null,
      });
    }
  }

  private onDelete() {
    const { clip, piece, entry } = this;
    if (piece && clip) {
      if (confirm(`Pause „${piece.item.label}“ löschen?`)) {
        this.send({
          type: "delete-break",
          block: entryOf(clip),
          slot: piece.item.id,
        });
      }
      return;
    }
    const ordered = entry?.manually_ordered
      ? "\n\nSeine Pausen werden gelöscht; Küren aus anderen Kategorien gehen zurück in deren Blöcke."
      : "";
    if (
      entry &&
      confirm(`Zeitplan-Eintrag „${clip?.title}“ löschen?${ordered}`)
    ) {
      this.send({ type: "delete", id: entry.id });
    }
  }

  private renderMove(first: boolean, last: boolean) {
    return html`<button
        type="button"
        class="btn small"
        data-step="up"
        ?disabled=${first}
        @click=${this.onStep}
      >
        Davor
      </button>
      <button
        type="button"
        class="btn small"
        data-step="down"
        ?disabled=${last}
        @click=${this.onStep}
      >
        Dahinter
      </button>`;
  }

  private renderDelete() {
    return html`<button
      type="button"
      class="btn small danger"
      @click=${this.onDelete}
    >
      Löschen
    </button>`;
  }

  private renderSave(text = "Speichern") {
    return html`<button class="btn small primary">${text}</button>`;
  }

  private renderPiece(clip: Clip, piece: Part) {
    const { item, status } = piece;
    if (status !== "planned" || item.kind === "warm_up") {
      return nothing;
    }
    const ids = clip.parts
      .filter((p) => p.item.kind !== "warm_up")
      .map((p) => p.item.id);
    const index = ids.indexOf(item.id);
    const move = this.renderMove(index === 0, index === ids.length - 1);
    if (item.kind !== "break") {
      return html`<div class="actions">
        ${move}
        <label>
          In anderen Block
          <select
            class="inline"
            @change=${this.onToBlock}
          >
            <option value="">–</option>
            ${repeat(
              this.blocks,
              (b) => b.key,
              (b) => html`<option value=${entryOf(b)}>${b.title}</option>`,
            )}
          </select>
        </label>
      </div>`;
    }
    const seconds =
      (Date.parse(item.planned_end) - Date.parse(item.planned_start)) / 1000;
    return html`<form @submit=${this.onSaveBreak} @input=${this.onTyped}>
        <label>
          Pause
          <input class="inline" name="label" required .defaultValue=${item.label ?? ""} />
        </label>
        <label>
          Dauer (m:ss)
          <input
            class="inline"
            name="duration"
            .defaultValue=${formatDuration(seconds)}
          />
        </label>
        ${this.renderSave()}
      </form>
      <div class="actions">${move}${this.renderDelete()}</div>`;
  }

  private renderEntry(clip: Clip, entry: schemas.TimeplanListEntry) {
    const custom = entry.kind === "custom";
    const index = this.order.indexOf(entry.id);
    const planned = clip.status === "planned";
    return html`<form @submit=${this.onSaveEntry} @input=${this.onTyped}>
        <label>
          Bezeichnung
          <input
            class="inline"
            name="label"
            ?required=${custom}
            .defaultValue=${entry.label ?? ""}
          />
        </label>
        ${
          custom
            ? html`<label>
                  Dauer (m:ss)
                  <input
                    class="inline"
                    name="duration"
                    .defaultValue=${formatDuration(entry.duration_seconds)}
                  />
                </label>
                <label class="check">
                  <input
                    type="checkbox"
                    name="internal"
                    .defaultChecked=${entry.internal}
                  />
                  Intern
                </label>`
            : nothing
        }
        ${this.renderSave()}
      </form>
      ${
        custom || clip.status === "ended"
          ? nothing
          : html`<form @submit=${this.onSaveEntry} @input=${this.onTyped}>
              <label>
                Einfahrzeit (m:ss, leer = Standard)
                <input
                  class="inline"
                  name="warmup"
                  .defaultValue=${
                    entry.einfahrzeit_seconds === null ||
                    entry.einfahrzeit_seconds === undefined
                      ? ""
                      : formatDuration(entry.einfahrzeit_seconds)
                  }
                />
              </label>
              ${this.renderSave("Einfahrzeit setzen")}
            </form>`
      }
      ${
        planned
          ? html`<div class="actions">
              ${this.renderMove(index === 0, index === this.order.length - 1)}
              <label>
                Verschieben vor
                <select class="inline" @change=${this.onMoveBefore}>
                  <option value="">–</option>
                  ${repeat(
                    this.order.filter((id) => id !== entry.id),
                    (id) => id,
                    (id) =>
                      html`<option value=${id}>${this.titles.get(id)}</option>`,
                  )}
                  <option value="end">Ans Ende</option>
                </select>
              </label>
              ${this.renderDelete()}
            </div>`
          : nothing
      }`;
  }

  private renderNew() {
    return html`<form @submit=${this.onAdd} @input=${this.onTyped}>
      <p class="muted">${this.place}</p>
      <label>
        Art
        <select class="inline" name="what" @change=${this.onWhat}>
          <option value=${CUSTOM}>Eigener Eintrag (Pause, Ehrung, …)</option>
          <option value=${BLOCK}>Startblock ohne Kategorie</option>
          <optgroup label="Kategorie">
            ${repeat(
              this.categories,
              (c) => c.id,
              (c) => html`<option value="category:${c.id}">${c.name}</option>`,
            )}
          </optgroup>
          <optgroup label="Finale">
            ${repeat(
              this.finals,
              (f) => f.id,
              (f) => html`<option value="final:${f.id}">${f.name}</option>`,
            )}
          </optgroup>
        </select>
      </label>
      <label ?hidden=${this.what !== CUSTOM && this.what !== BLOCK}>
        Bezeichnung
        <input class="inline" name="label" ?required=${this.what === CUSTOM || this.what === BLOCK} />
      </label>
      <label ?hidden=${this.what !== CUSTOM}>
        Dauer (m:ss)
        <input class="inline" name="duration" value="15:00" />
      </label>
      ${
        this.order.length
          ? nothing
          : html`<label>
              Beginn
              <input
                class="inline"
                type="datetime-local"
                name="earliest"
                required
              />
            </label>`
      }
      <label class="check" ?hidden=${this.what !== CUSTOM}>
        <input type="checkbox" name="internal" /> Intern
      </label>
      ${this.renderSave("Hinzufügen")}
    </form>`;
  }

  private renderContent() {
    const { clip, piece, entry } = this;
    if (!clip) {
      return keyed(this.behind, this.renderNew());
    }
    return keyed(
      `${clip.key} ${piece?.item.id}`,
      piece
        ? this.renderPiece(clip, piece)
        : entry
          ? this.renderEntry(clip, entry)
          : nothing,
    );
  }

  override render() {
    return html`<fieldset ?disabled=${this.busy}>
      ${this.renderContent()}
    </fieldset>`;
  }
}
