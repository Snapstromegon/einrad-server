import { css, html, LitElement, nothing } from "lit";
import { customElement, state } from "lit/decorators.js";
import { classMap } from "lit/directives/class-map.js";
import { repeat } from "lit/directives/repeat.js";
import { failureText, unwrap } from "../../api";
import { client, type schemas } from "../../apiClient";
import { BLOCK_LABELS, editorOrder, moveBlock } from "../../info-board";
import { adminStyles } from "../../styles/admin";
import { iconStyles, resetStyles } from "../../styles/base";
import { displayColors, lightColors } from "../../styles/theme";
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
  /** All blocks, as the editor lists them. */
  order: Block[];
  /** The ticked ones. */
  chosen: Block[];
  showName: boolean;
  showSidebar: boolean;
}

/** The ticked blocks in the order the board shows them. */
const draftBlocks = ({ order, chosen }: Draft) =>
  order.filter((block) => chosen.includes(block));

/**
 * The ceremony step the preview shows: visibly a sample, its photo too, so it
 * can't be taken for the break image.
 */
const SAMPLE_STEP: schemas.AwardScreen = {
  group_id: "sample",
  group: "Einzel U15",
  entry: {
    id: "sample",
    place: 1,
    names: ["Max Müller"],
    clubs: ["Beispielverein"],
    photos: [
      `data:image/svg+xml,${encodeURIComponent(
        `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 400 300" font-family="sans-serif" font-size="36" text-anchor="middle">
          <rect x="4" y="4" width="392" height="292" fill="none" stroke="currentColor" stroke-width="4" stroke-dasharray="16 12"/>
          <text x="200" y="140">Beispiel</text>
          <text x="200" y="190">Kürfoto</text>
        </svg>`,
      )}`,
    ],
  },
};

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
    displayColors(".preview .sidebar"),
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
      .unchosen {
        visibility: hidden;
      }
      .seconds {
        width: 5em;
      }
      .preview-column {
        flex: 1 1 18rem;
        max-width: 40rem;
      }
      .preview {
        aspect-ratio: 16 / 9;
        container-type: size;
        border: 1px solid var(--color-border);
        background: var(--color-surface);
        color: var(--color-text);
        display: flex;
      }
      .sidebar {
        flex: 0 0 25%;
        display: flex;
        flex-direction: column;
        gap: 4cqh;
        padding: 4cqh 2cqh;
        background: var(--color-surface);
        color: var(--color-text);
        font-size: 4cqh;
        text-align: center;

        span {
          border: 1px dashed;
          padding: 3cqh 0;
        }
        span:last-child {
          flex: 1;
        }
      }
      .main {
        flex: 1;
        min-width: 0;
        padding: 5cqh;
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
  /** Whether the preview shows a ceremony step or the time between steps. */
  @state() private previewStep = false;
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
      order: editorOrder(["clock"]),
      chosen: ["clock"],
      showName: true,
      showSidebar: true,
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
        order: editorOrder(found.blocks),
        chosen: found.blocks,
        showName: found.show_name,
        showSidebar: found.show_sidebar,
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
    const chosen = this.draft?.chosen ?? [];
    this.change({
      chosen: input.checked
        ? [...chosen, block]
        : chosen.filter((b) => b !== block),
    });
  }

  private onShowName(e: Event) {
    this.change({ showName: (e.target as HTMLInputElement).checked });
  }

  private onPreviewStep(e: Event) {
    this.previewStep = (e.target as HTMLInputElement).checked;
  }

  private onShowSidebar(e: Event) {
    this.change({ showSidebar: (e.target as HTMLInputElement).checked });
  }

  private onMove(e: Event) {
    const { block, by } = (e.currentTarget as HTMLElement).dataset;
    if (this.draft) {
      const { order, chosen } = this.draft;
      this.change({
        order: moveBlock(order, chosen, block as Block, Number(by)),
      });
    }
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
              blocks: draftBlocks(draft),
              show_name: draft.showName,
              show_sidebar: draft.showSidebar,
            },
          }),
        ),
      ))
    ) {
      this.draft = null;
    }
  }

  private renderBlockChoice(draft: Draft) {
    const chosen = draftBlocks(draft);
    return html`<fieldset>
      <legend>Bausteine</legend>
      ${repeat(
        draft.order,
        (block) => block,
        (block) => {
          const index = chosen.indexOf(block);
          return html`<div class="block">
            <label>
              <input
                type="checkbox"
                data-block=${block}
                .checked=${index >= 0}
                @change=${this.onToggle}
              />
              ${BLOCK_LABELS[block]}
              ${
                block === "break_image"
                  ? html`<small>(mit Siegerehrung nur, wenn diese kein Foto zeigt)</small>`
                  : nothing
              }
            </label>
            <button
              type="button"
              class=${classMap({ "icon-btn": true, unchosen: index < 0 })}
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
              class=${classMap({ "icon-btn": true, unchosen: index < 0 })}
              data-block=${block}
              data-by="1"
              aria-label="${BLOCK_LABELS[block]} nach unten"
              ?disabled=${index === chosen.length - 1}
              @click=${this.onMove}
            >
              arrow_downward
            </button>
          </div>`;
        },
      )}
    </fieldset>`;
  }

  private renderExtras(draft: Draft) {
    return html`<fieldset>
      <legend>Außerdem zeigen</legend>
      <div class="block">
        <label>
          <input
            type="checkbox"
            .checked=${draft.showName}
            @change=${this.onShowName}
          />
          Name des Eintrags
        </label>
      </div>
      <div class="block">
        <label>
          <input
            type="checkbox"
            .checked=${draft.showSidebar}
            @change=${this.onShowSidebar}
          />
          Seitenleiste
        </label>
      </div>
    </fieldset>`;
  }

  private renderEditor(draft: Draft) {
    const valid =
      !!draft.name.trim() &&
      draft.chosen.length > 0 &&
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
        ${this.renderBlockChoice(draft)} ${this.renderExtras(draft)}
        <div class="actions">
          <button class="btn primary" ?disabled=${this.busy || !valid}>
            Speichern
          </button>
          <button type="button" class="btn" @click=${this.onCancel}>
            Abbrechen
          </button>
        </div>
      </form>
      <div class="preview-column">
        ${
          draft.chosen.includes("award")
            ? html`<label>
                <input
                  type="checkbox"
                  .checked=${this.previewStep}
                  @change=${this.onPreviewStep}
                />
                Vorschau mit Beispiel-Ehrung
              </label>`
            : nothing
        }
        <div class="preview" aria-label="Vorschau des Info-Boards">
          ${
            draft.showSidebar
              ? html`<div class="sidebar">
                  <span>Titel</span><span>Logo, Fotos</span><span>Zeitplan</span>
                </div>`
              : nothing
          }
          <div class="main">
            <cup-board-state
              .state=${{
                mode: draft.mode,
                rotation_seconds: draft.seconds,
                blocks: draftBlocks(draft),
                show_name: draft.showName,
              }}
              label="Mittagspause"
              .countdownEnd=${this.previewEnd}
              .nextItem=${"Einzel U15"}
              .award=${this.previewStep ? SAMPLE_STEP : null}
            ></cup-board-state>
          </div>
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
