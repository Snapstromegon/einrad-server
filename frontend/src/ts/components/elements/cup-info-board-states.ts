import { css, html, LitElement, nothing } from "lit";
import { customElement, state } from "lit/decorators.js";
import { classMap } from "lit/directives/class-map.js";
import { repeat } from "lit/directives/repeat.js";
import { failureText, unwrap } from "../../api";
import { client, type schemas } from "../../apiClient";
import { BLOCK_LABELS } from "../../info-board";
import { adminStyles } from "../../styles/admin";
import { iconStyles, resetStyles } from "../../styles/base";
import { lightColors } from "../../styles/theme";
import { competitionLogo } from "../../utils";
import "./cup-board-state.js";

type State = schemas.InfoBoardStateListEntry;
type Block = schemas.BoardBlock;

/** A state being created or edited. */
interface Draft {
  id: string | null;
  /** Its name can't change. */
  isDefault: boolean;
  name: string;
  mode: schemas.BoardMode;
  /** Kept while the mode is "together". */
  seconds: number;
  blocks: Block[];
}

const allBlocks = Object.keys(BLOCK_LABELS) as Block[];
/** What the preview's Siegerehrung shows in place of an act's photos. */
const SAMPLE_PHOTOS = [competitionLogo()];

/**
 * The info board states (ADR 0041): list, edit and delete them, with a
 * preview of the board while editing.
 */
@customElement("cup-info-board-states")
export default class CupInfoBoardStates extends LitElement {
  static override styles = [
    resetStyles,
    iconStyles,
    adminStyles,
    lightColors(".preview"),
    css`
      :host {
        display: block;
        margin-top: 2rem;
      }
      .editor {
        display: flex;
        flex-wrap: wrap;
        align-items: flex-start;
        gap: 1rem;
        margin: 0.5rem 0;
      }
      form {
        display: grid;
        gap: 0.5rem;
        flex: 1 1 18rem;
      }
      fieldset {
        border: 1px solid var(--color-border);
        border-radius: 4px;
        padding: 0.25rem 0.5rem;
      }
      .block {
        display: flex;
        align-items: center;
        gap: 0.5rem;

        label {
          flex: 1;
        }
      }
      .seconds {
        width: 5em;
      }
      .preview {
        flex: 1 1 18rem;
        max-width: 40rem;
        aspect-ratio: 16 / 9;
        container-type: size;
        border: 1px solid var(--color-border);
        background: var(--color-surface);
        color: var(--color-text);

        div {
          height: 100%;
          padding: 5cqh;
        }
      }
      .actions {
        display: flex;
        flex-wrap: wrap;
        gap: 0.25rem;
      }
    `,
  ];

  @state() private states?: State[];
  @state() private draft: Draft | null = null;
  @state() private error = "";
  @state() private busy = false;
  /** Fixed while editing, so the preview's countdown runs. */
  private previewEnd = new Date();

  override connectedCallback() {
    super.connectedCallback?.();
    void this.load();
  }

  private async load() {
    try {
      this.states = await unwrap(client.listInfoBoardStates());
    } catch (error) {
      this.error = failureText("Laden fehlgeschlagen", error);
    }
  }

  private async run(failure: string, command: () => Promise<unknown>) {
    if (this.busy) {
      return false;
    }
    this.busy = true;
    this.error = "";
    try {
      await command();
      await this.load();
      return true;
    } catch (error) {
      this.error = failureText(failure, error);
      return false;
    } finally {
      this.busy = false;
    }
  }

  private edit(draft: Draft) {
    this.error = "";
    this.previewEnd = new Date(Date.now() + 10 * 60 * 1000);
    this.draft = draft;
  }

  private onNew() {
    this.edit({
      id: null,
      isDefault: false,
      name: "",
      mode: "together",
      seconds: 10,
      blocks: ["clock"],
    });
  }

  private onEdit(e: Event) {
    const id = (e.currentTarget as HTMLElement).dataset.id;
    const found = this.states?.find((s) => s.id === id);
    if (found) {
      this.edit({
        id: found.id,
        isDefault: found.is_default,
        name: found.name,
        mode: found.mode,
        seconds: found.rotation_seconds ?? 10,
        blocks: found.blocks,
      });
    }
  }

  private onDelete(e: Event) {
    const { id = "", name } = (e.currentTarget as HTMLElement).dataset;
    if (!confirm(`Zustand „${name}“ wirklich löschen?`)) return;
    return this.run("Löschen fehlgeschlagen", async () => {
      await unwrap(client.deleteInfoBoardState({ body: { id } }));
      if (this.draft?.id === id) {
        this.draft = null;
      }
    });
  }

  private change(changes: Partial<Draft>) {
    if (this.draft) {
      this.draft = { ...this.draft, ...changes };
    }
  }

  private onName(e: Event) {
    this.change({ name: (e.target as HTMLInputElement).value });
  }

  private onMode(e: Event) {
    this.change({
      mode: (e.target as HTMLSelectElement).value as schemas.BoardMode,
    });
  }

  private onSeconds(e: Event) {
    this.change({ seconds: Number((e.target as HTMLInputElement).value) });
  }

  private onToggle(e: Event) {
    const input = e.target as HTMLInputElement;
    const block = input.dataset.block as Block;
    const blocks = this.draft?.blocks ?? [];
    this.change({
      blocks: input.checked
        ? [...blocks, block]
        : blocks.filter((b) => b !== block),
    });
  }

  private onMove(e: Event) {
    const { block, by } = (e.currentTarget as HTMLElement).dataset;
    const blocks = [...(this.draft?.blocks ?? [])];
    const from = blocks.indexOf(block as Block);
    const [moved] = blocks.splice(from, 1);
    blocks.splice(from + Number(by), 0, moved!);
    this.change({ blocks });
  }

  private onCancel() {
    this.draft = null;
    this.error = "";
  }

  private async onSave(e: SubmitEvent) {
    e.preventDefault();
    const draft = this.draft;
    if (
      draft &&
      (await this.run("Speichern fehlgeschlagen", () =>
        unwrap(
          client.saveInfoBoardState({
            body: {
              id: draft.id,
              name: draft.name.trim(),
              mode: draft.mode,
              rotation_seconds:
                draft.mode === "rotation" ? draft.seconds : null,
              blocks: draft.blocks,
            },
          }),
        ),
      ))
    ) {
      this.draft = null;
    }
  }

  private renderBlockChoice(draft: Draft) {
    // The chosen ones first, in their order.
    const blocks = [
      ...draft.blocks,
      ...allBlocks.filter((b) => !draft.blocks.includes(b)),
    ];
    return html`<fieldset>
      <legend>Bausteine</legend>
      ${repeat(
        blocks,
        (block) => block,
        (block) => {
          const index = draft.blocks.indexOf(block);
          return html`<div class="block">
            <label>
              <input
                type="checkbox"
                data-block=${block}
                .checked=${index >= 0}
                @change=${this.onToggle}
              />
              ${BLOCK_LABELS[block]}
            </label>
            ${
              index < 0
                ? nothing
                : html`<button
                      type="button"
                      class="icon-btn"
                      data-block=${block}
                      data-by="-1"
                      aria-label="${BLOCK_LABELS[block]} nach oben"
                      ?disabled=${index === 0}
                      @click=${this.onMove}
                    >
                      arrow_upward
                    </button>
                    <button
                      type="button"
                      class="icon-btn"
                      data-block=${block}
                      data-by="1"
                      aria-label="${BLOCK_LABELS[block]} nach unten"
                      ?disabled=${index === draft.blocks.length - 1}
                      @click=${this.onMove}
                    >
                      arrow_downward
                    </button>`
            }
          </div>`;
        },
      )}
    </fieldset>`;
  }

  private renderEditor(draft: Draft) {
    const valid =
      !!draft.name.trim() &&
      draft.blocks.length > 0 &&
      (draft.mode === "together" || draft.seconds > 0);
    return html`<div class="editor">
      <form @submit=${this.onSave}>
        <label>
          Name
          <input
            class="inline"
            required
            .value=${draft.name}
            ?disabled=${draft.isDefault}
            @input=${this.onName}
          />
        </label>
        <label>
          Anzeige
          <select class="inline" @change=${this.onMode}>
            <option value="together" ?selected=${draft.mode === "together"}>
              Zusammen
            </option>
            <option value="rotation" ?selected=${draft.mode === "rotation"}>
              Im Wechsel
            </option>
          </select>
        </label>
        ${
          draft.mode === "rotation"
            ? html`<label>
                Wechsel alle
                <input
                  class="inline num seconds"
                  type="number"
                  min="1"
                  required
                  .value=${String(draft.seconds)}
                  @input=${this.onSeconds}
                />
                Sekunden
              </label>`
            : nothing
        }
        ${this.renderBlockChoice(draft)}
        <div class="actions">
          <button class="btn primary" ?disabled=${this.busy || !valid}>
            Speichern
          </button>
          <button type="button" class="btn" @click=${this.onCancel}>
            Abbrechen
          </button>
        </div>
      </form>
      <div class="preview" aria-label="Vorschau des Info-Boards">
        <div>
          <cup-board-state
            .state=${{
              mode: draft.mode,
              rotation_seconds: draft.seconds,
              blocks: draft.blocks,
            }}
            label="Mittagspause"
            .countdownEnd=${this.previewEnd}
            .nextItem=${"Einzel U15"}
            .kuerfotos=${SAMPLE_PHOTOS}
          ></cup-board-state>
        </div>
      </div>
    </div>`;
  }

  private renderList(states: State[]) {
    return html`<div class="scroll"><table class="dense">
      <thead>
        <tr>
          <th>Name</th>
          <th>Bausteine</th>
          <th></th>
        </tr>
      </thead>
      <tbody>
        ${repeat(
          states,
          (s) => s.id,
          (
            s,
          ) => html`<tr class=${classMap({ current: s.id === this.draft?.id })}>
            <td>${s.name}</td>
            <td class="wrap">
              ${s.blocks.map((b) => BLOCK_LABELS[b]).join(", ")}
              ${
                s.mode === "rotation"
                  ? html`<span class="chip">Wechsel ${s.rotation_seconds} s</span>`
                  : nothing
              }
            </td>
            <td>
              <div class="actions">
                <button
                  class="btn small"
                  data-id=${s.id}
                  aria-label="${s.name} bearbeiten"
                  @click=${this.onEdit}
                >
                  Bearbeiten
                </button>
                ${
                  s.is_default
                    ? nothing
                    : html`<button
                        class="btn danger small"
                        data-id=${s.id}
                        data-name=${s.name}
                        aria-label="${s.name} löschen"
                        ?disabled=${this.busy}
                        @click=${this.onDelete}
                      >
                        Löschen
                      </button>`
                }
              </div>
            </td>
          </tr>`,
        )}
      </tbody>
    </table></div>`;
  }

  override render() {
    return html`<h2>Zustände des Info-Boards</h2>
      <p>
        Was das Info-Board während eines eigenen Zeitplaneintrags oder einer
        Pause im Startblock zeigt; die Wahl treffen Sie im Zeitplan.
      </p>
      ${
        this.error
          ? html`<div class="error-banner" role="alert">${this.error}</div>`
          : nothing
      }
      ${this.draft ? this.renderEditor(this.draft) : nothing}
      ${this.states ? this.renderList(this.states) : html`<p class="empty">Lädt…</p>`}
      ${
        this.draft
          ? nothing
          : html`<button class="btn" @click=${this.onNew}>
              Neuer Zustand
            </button>`
      }`;
  }
}
