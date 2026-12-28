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
  /** The ones switched on. */
  chosen: Block[];
  showName: boolean;
  showSidebar: boolean;
}

/** The blocks switched on, in the order the board shows them. */
const draftBlocks = ({ order, chosen }: Draft) =>
  order.filter((block) => chosen.includes(block));

/**
 * What the preview's Siegerehrung shows in place of an act's photos: visibly a
 * sample, so it can't be taken for the break image.
 */
const SAMPLE_PHOTOS = [
  `data:image/svg+xml,${encodeURIComponent(
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 400 300" font-family="sans-serif" font-size="36" text-anchor="middle">
      <rect x="4" y="4" width="392" height="292" fill="none" stroke="currentColor" stroke-width="4" stroke-dasharray="16 12"/>
      <text x="200" y="140">Beispiel</text>
      <text x="200" y="190">Kürfoto</text>
    </svg>`,
  )}`,
];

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
      /* Name, order, value: the values share one column on the right. */
      .setting {
        display: grid;
        grid-template-columns: 1fr auto auto;
        align-items: center;
        gap: 0.5rem;
        min-height: 2.25rem;

        & + & {
          border-top: 1px solid var(--color-border);
        }

        small {
          display: block;
          color: var(--color-text-muted);
        }

        input {
          grid-column: 3;
        }
      }
      input[role="switch"] {
        appearance: none;
        width: 2.5rem;
        height: 1.375rem;
        border: 1px solid var(--color-border-strong);
        border-radius: 1rem;
        background: var(--color-surface-2);
        cursor: pointer;

        &::before {
          content: "";
          display: block;
          width: 1rem;
          height: 1rem;
          margin: calc((1.375rem - 2px - 1rem) / 2);
          border-radius: 50%;
          background: var(--color-text-muted);
          transition: transform 0.15s;
        }

        &:checked {
          border-color: var(--color-primary-strong);
          background: var(--color-primary-strong);

          &::before {
            transform: translateX(1.125rem);
            background: var(--color-surface);
          }
        }

        &:focus-visible {
          outline: 2px solid var(--color-focus);
          outline-offset: 2px;
        }
      }
      @media (prefers-reduced-motion: reduce) {
        input[role="switch"]::before {
          transition: none;
        }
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
  /** Whether the preview's Siegerehrung shows a photo or has none yet. */
  @state() private previewPhoto = false;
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

  private onPreviewPhoto(e: Event) {
    this.previewPhoto = (e.target as HTMLInputElement).checked;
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

  private renderSettings(draft: Draft) {
    const chosen = draftBlocks(draft);
    return html`<fieldset>
      <legend>Auf dem Board</legend>
      ${this.renderSwitch("sidebar", "Seitenleiste", draft.showSidebar, this.onShowSidebar)}
      ${this.renderSwitch("name", "Name des Eintrags", draft.showName, this.onShowName)}
      ${repeat(
        draft.order,
        (block) => block,
        (block) => this.renderBlock(block, chosen),
      )}
      ${
        chosen.length > 1
          ? html`<p class="small muted">
              ${
                draft.mode === "rotation"
                  ? "Die Pfeile ändern, was nacheinander kommt."
                  : "Die Pfeile ändern die Reihenfolge nebeneinander; Bilder stehen immer über den Texten."
              }
            </p>`
          : nothing
      }
    </fieldset>`;
  }

  private renderSwitch(
    id: string,
    label: string,
    checked: boolean,
    onChange: (e: Event) => void,
  ) {
    return html`<div class="setting">
      <label for=${id}>${label}</label>
      <input
        id=${id}
        type="checkbox"
        role="switch"
        .checked=${checked}
        @change=${onChange}
      />
    </div>`;
  }

  private renderBlock(block: Block, chosen: Block[]) {
    const index = chosen.indexOf(block);
    const label = BLOCK_LABELS[block];
    return html`<div class="setting">
      <label for=${block}
        >${label}${
          block === "break_image"
            ? html`<small>mit Siegerehrung nur, wenn diese kein Foto zeigt</small>`
            : nothing
        }</label
      >
      ${
        index >= 0 && chosen.length > 1
          ? html`<span class="nowrap">
              <button
                type="button"
                class="icon-btn"
                data-block=${block}
                data-by="-1"
                title="Weiter nach vorn"
                aria-label="${label} weiter nach vorn"
                ?disabled=${index === 0}
                @click=${this.onMove}
              >
                arrow_upward</button
              ><button
                type="button"
                class="icon-btn"
                data-block=${block}
                data-by="1"
                title="Weiter nach hinten"
                aria-label="${label} weiter nach hinten"
                ?disabled=${index === chosen.length - 1}
                @click=${this.onMove}
              >
                arrow_downward
              </button>
            </span>`
          : nothing
      }
      <input
        id=${block}
        type="checkbox"
        role="switch"
        data-block=${block}
        .checked=${index >= 0}
        @change=${this.onToggle}
      />
    </div>`;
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
        ${this.renderSettings(draft)}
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
                  .checked=${this.previewPhoto}
                  @change=${this.onPreviewPhoto}
                />
                Vorschau mit Beispiel-Foto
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
              .kuerfotos=${this.previewPhoto ? SAMPLE_PHOTOS : []}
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
