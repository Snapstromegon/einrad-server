import { css, html, LitElement, nothing, type TemplateResult } from "lit";
import { customElement, property, state } from "lit/decorators.js";
import { live } from "lit/directives/live.js";
import { repeat } from "lit/directives/repeat.js";
import type { schemas } from "../../apiClient";
import {
  type FolderNode,
  folderState,
  folderTree,
  toggleFolder,
} from "../../kuerfotos";
import { iconStyles, resetStyles } from "../../styles/base";

/**
 * The photo source's folders with checkboxes; a ticked folder includes
 * everything below it, none ticked means all. Fires `folders-change` with the
 * ticked paths.
 *
 * With `single` one folder is chosen, without counts, and the tree may be
 * loaded step by step: opening a folder whose subfolders aren't `loaded` yet
 * fires `folder-open` with its path.
 */
@customElement("cup-folder-tree")
export default class CupFolderTree extends LitElement {
  static override styles = [
    resetStyles,
    iconStyles,
    css`
      ul {
        list-style: none;
      }

      ul ul {
        margin-left: 1.5rem;
      }

      .folder {
        display: flex;
        align-items: center;
      }

      button,
      .gap {
        flex: none;
        width: 2.75rem;
        min-height: 2.75rem;
        border: 0;
        background: none;
        color: inherit;
        cursor: pointer;
      }

      label {
        display: flex;
        flex: 1;
        align-items: center;
        gap: 0.5rem;
        min-width: 0;
        min-height: 2.75rem;
        overflow-wrap: anywhere;
      }

      input {
        flex: none;
        width: 1.25rem;
        height: 1.25rem;
      }
    `,
  ];

  @property({ attribute: false }) folders: schemas.PhotoFolder[] = [];
  @property({ attribute: false }) chosen: string[] = [];
  @property({ type: Boolean }) single = false;
  /** The folders whose subfolders are in `folders`. */
  @property({ attribute: false }) loaded = new Set<string>();

  @state() private open = new Set<string>();

  override willUpdate() {
    // The chosen folder is in view from the start.
    if (this.single && !this.hasUpdated) {
      const parts = this.chosen[0]?.split("/") ?? [];
      this.open = new Set(
        parts.slice(0, -1).map((_, i) => parts.slice(0, i + 1).join("/")),
      );
    }
  }

  override render() {
    const root = folderTree(this.folders);
    return html`<ul aria-label="Ordner">
      <li>
        <div class="folder">
          <span class="gap"></span>
          <label>
            ${
              this.single
                ? html`<input
                      type="radio"
                      name="folder"
                      data-path=""
                      .checked=${live(this.chosen[0] === "")}
                      @change=${this.pick}
                    />
                    Alle Ordner des Profils`
                : html`<input
                      type="checkbox"
                      .checked=${live(!this.chosen.length)}
                      @change=${this.chooseAll}
                    />
                    Alle Ordner (${root.photos})`
            }
          </label>
        </div>
      </li>
      ${this.renderFolders(root.children)}
    </ul>`;
  }

  private renderFolders(folders: FolderNode[]): TemplateResult {
    return html`${repeat(
      folders,
      (folder) => folder.path,
      (folder) => this.renderFolder(folder),
    )}`;
  }

  private renderFolder(folder: FolderNode): TemplateResult {
    const tick = folderState(this.chosen, folder.path);
    const open = this.open.has(folder.path);
    return html`<li>
      <div class="folder">
        ${
          folder.children.length ||
          (this.single && !this.loaded.has(folder.path))
            ? html`<button
                aria-expanded=${open}
                aria-label="Unterordner von ${folder.name}"
                data-path=${folder.path}
                @click=${this.expand}
              >
                <span class="material-icon" aria-hidden="true"
                  >${open ? "expand_more" : "chevron_right"}</span
                >
              </button>`
            : html`<span class="gap"></span>`
        }
        <label>
          ${
            this.single
              ? html`<input
                    type="radio"
                    name="folder"
                    data-path=${folder.path}
                    .checked=${live(this.chosen[0] === folder.path)}
                    @change=${this.pick}
                  />
                  ${folder.name}`
              : html`<input
                    type="checkbox"
                    data-path=${folder.path}
                    .checked=${live(tick === "chosen" || tick === "included")}
                    .indeterminate=${live(tick === "partial")}
                    ?disabled=${tick === "included"}
                    @change=${this.toggle}
                  />
                  ${folder.name} (${folder.photos})`
          }
        </label>
      </div>
      ${
        open && folder.children.length
          ? html`<ul>
              ${this.renderFolders(folder.children)}
            </ul>`
          : nothing
      }
    </li>`;
  }

  private expand(e: Event) {
    const { path } = (e.currentTarget as HTMLElement).dataset;
    const open = new Set(this.open);
    if (!open.delete(path!)) {
      open.add(path!);
      if (this.single && !this.loaded.has(path!)) {
        this.dispatchEvent(new CustomEvent("folder-open", { detail: path }));
      }
    }
    this.open = open;
  }

  private pick(e: Event) {
    this.change([(e.currentTarget as HTMLElement).dataset.path!]);
  }

  private toggle(e: Event) {
    const { path } = (e.currentTarget as HTMLElement).dataset;
    this.change(toggleFolder(this.chosen, path!));
  }

  private chooseAll() {
    this.change([]);
    // Unticking it with nothing chosen changes nothing.
    this.requestUpdate();
  }

  private change(chosen: string[]) {
    this.dispatchEvent(new CustomEvent("folders-change", { detail: chosen }));
  }
}
