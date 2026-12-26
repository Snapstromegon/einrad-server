import { css, html, LitElement, nothing } from "lit";
import {
  customElement,
  property,
  query,
  queryAll,
  state,
} from "lit/decorators.js";
import { classMap } from "lit/directives/class-map.js";
import { repeat } from "lit/directives/repeat.js";
import { failureText, PollController, unwrap } from "../../api";
import { client, type schemas } from "../../apiClient";
import { kuerfotoStore, watchKuerfotos } from "../../kuerfoto-store";
import {
  existingFolders,
  rangeIds,
  takenDuring,
  thumbnailUrl,
  type TimeRange,
} from "../../kuerfotos";
import { adminStyles, touchStyles } from "../../styles/admin";
import { iconStyles, resetStyles } from "../../styles/base";
import { loadPref, savePref } from "./club/prefs";
import "./cup-folder-tree.js";

type PhotoInfo = schemas.PhotoInfo;

/** How long one page of photos may take to load. */
const PAGE_TIMEOUT_MS = 15_000;

const FOLDERS_PREF = "photos.folders";
const FOLDERS_OPEN_PREF = "photos.foldersOpen";

const photoTime = new Intl.DateTimeFormat("de-DE", {
  weekday: "short",
  hour: "2-digit",
  minute: "2-digit",
});

/**
 * The photo source's photos to link to an act: narrowed by folder, loaded
 * while scrolling, new ones appearing by themselves, one or a range of them
 * selected (Shift+click). The folders are a collapsible panel, beside the
 * photos where there is room. Scrolls itself, so give it a height. Fires
 * `selection-change` with the selected photos, oldest first.
 */
@customElement("cup-photo-grid")
export default class CupPhotoGrid extends LitElement {
  static override styles = [
    resetStyles,
    iconStyles,
    adminStyles,
    touchStyles,
    css`
      :host {
        display: block;
        container-type: size;
      }

      .layout {
        display: grid;
        grid-template:
          "bar" auto
          "folders" auto
          "photos" minmax(0, 1fr) / minmax(0, 1fr);
        gap: 0.375rem 0.75rem;
        height: 100%;
      }

      .head {
        grid-area: bar;
      }

      .bar {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 0.375rem;
        padding: 0.375rem 0;
      }

      .folders {
        max-width: 100%;
      }

      .folders span:last-child {
        overflow: hidden;
        text-overflow: ellipsis;
      }

      aside {
        grid-area: folders;
        max-height: 40cqh;
        overflow: auto;
      }

      .photos {
        grid-area: photos;
        /* Room for the focus outline. */
        padding: 2px;
        overflow: auto;
        /* Kept by hand: Safari has no scroll anchoring. */
        overflow-anchor: none;
      }

      @container (min-width: 36rem) {
        .layout.open {
          grid-template:
            "bar bar" auto
            "folders photos" minmax(0, 1fr) / 15rem minmax(0, 1fr);
        }

        aside {
          max-height: none;
          border-right: 1px solid var(--color-border);
        }
      }

      ul {
        display: grid;
        grid-template-columns: repeat(auto-fill, minmax(6.5rem, 1fr));
        gap: 0.375rem;
        list-style: none;
      }

      li button {
        display: grid;
        gap: 2px;
        width: 100%;
        height: 100%;
        align-content: start;
        padding: 3px;
        border: 3px solid transparent;
        border-radius: 6px;
        background: var(--color-surface-2);
        color: inherit;
        font: inherit;
        overflow-wrap: anywhere;
        cursor: pointer;
        /* Shift+click selects photos, not text. */
        user-select: none;
      }

      li.during button {
        background: var(--color-highlight);
      }

      li button[aria-pressed="true"] {
        border-color: var(--color-primary-strong);
      }

      li button:focus-visible {
        outline: 2px solid var(--color-focus);
      }

      li button:disabled {
        opacity: 0.55;
        cursor: default;
      }

      .image {
        width: 100%;
        aspect-ratio: 4 / 3;
        object-fit: cover;
      }

      .more {
        width: 100%;
        margin-top: 0.375rem;
      }
    `,
  ];

  @property({ attribute: "act-id" }) actId = "";
  /** When the act ran. */
  @property({
    attribute: false,
    // Pages pass a new array on every render, e.g. each tick of a clock.
    hasChanged: (value: TimeRange[], old?: TimeRange[]) =>
      JSON.stringify(value) !== JSON.stringify(old),
  })
  ranges: TimeRange[] = [];

  @state() private configured?: boolean;
  @state() private sourceError = "";
  @state() private error = "";
  @state() private folders: schemas.PhotoFolder[] = [];
  /** As stored, also with folders that are gone for now. */
  @state() private stored = loadPref<string[]>(FOLDERS_PREF, []);
  @state() private photos: PhotoInfo[] = [];
  @state() private next?: string | null;
  @state() private loading = false;
  @state() private selected = new Map<string, PhotoInfo>();
  @state() private foldersOpen = loadPref(
    FOLDERS_OPEN_PREF,
    matchMedia("(min-width: 48rem)").matches,
  );
  /** Photos that were in view: only their images are loaded. */
  @state() private seen = new Set<string>();
  /** The photo a range starts at. */
  private anchor?: string;

  /** What the loaded photos were listed for. */
  private listed?: string;
  @query(".photos") private scroller?: HTMLElement;
  @queryAll("li button") private tiles!: NodeListOf<HTMLElement>;
  /** `loading="lazy"` also loads images far outside the view. */
  private observer = new IntersectionObserver((entries) => {
    const ids: string[] = [];
    for (const { isIntersecting, target } of entries) {
      if (!isIntersecting) continue;
      this.observer.unobserve(target);
      ids.push((target as HTMLElement).dataset.id!);
    }
    if (ids.length) this.seen = new Set([...this.seen, ...ids]);
  });
  /** Loads run one after another. */
  private queue: Promise<unknown> = Promise.resolve();
  private kept?: { id: string; top: number };

  private poll = new PollController(this, 5000, (signal) => this.check(signal));

  constructor() {
    super();
    watchKuerfotos(this);
  }

  override connectedCallback() {
    super.connectedCallback?.();
    void this.poll.runNow();
  }

  clearSelection() {
    this.select(new Map());
    this.anchor = undefined;
  }

  private get chosen() {
    return existingFolders(this.stored, this.folders);
  }

  /** Reloads when the photos changed since the last look. */
  private async check(signal: AbortSignal) {
    try {
      const [overview, tree] = await Promise.all([
        unwrap(client.getPhotos({ signal })),
        unwrap(client.listPhotoFolders({ signal })),
      ]);
      this.configured = overview.configured;
      this.sourceError = overview.error
        ? `Fotos nicht erreichbar: ${overview.error}`
        : "";
      this.folders = tree.folders;
      const current = `${tree.revision} ${JSON.stringify(this.chosen)}`;
      if (current !== this.listed) {
        // Set first: a slow load must not be queued again by the next poll.
        this.listed = current;
        await this.load(() => this.reload()).catch((error) => {
          this.listed = undefined;
          throw error;
        });
      }
      this.error = "";
    } catch (error) {
      this.error = failureText("Fotos nicht geladen", error);
    }
  }

  private load(run: () => Promise<void>) {
    const done = this.queue.then(async () => {
      this.loading = true;
      try {
        await run();
      } finally {
        this.loading = false;
      }
    });
    this.queue = done.catch(() => undefined);
    return done;
  }

  private fetchPage(after?: string) {
    return unwrap(
      client.listPhotos({
        query: { folder: this.chosen, after },
        // Loads run one after another: a lost request must not hold up all.
        signal: AbortSignal.timeout(PAGE_TIMEOUT_MS),
      }),
    );
  }

  /** Loads from the newest on, as far as was loaded before: new photos can
   * land anywhere, as uploads keep the camera's time. */
  private async reload() {
    const wanted = this.photos.length;
    let { photos, next } = await this.fetchPage();
    while (next && photos.length < wanted) {
      const page = await this.fetchPage(next);
      photos = [...photos, ...page.photos];
      next = page.next;
    }
    this.photos = photos;
    this.next = next;
  }

  private async more() {
    if (!this.next) return;
    const page = await this.fetchPage(this.next);
    const known = new Set(this.photos.map((photo) => photo.id));
    this.photos = [
      ...this.photos,
      ...page.photos.filter((photo) => !known.has(photo.id)),
    ];
    this.next = page.next;
  }

  private async loadMore() {
    try {
      await this.load(() => this.more());
      this.error = "";
    } catch (error) {
      this.error = failureText("Fotos nicht geladen", error);
    }
  }

  private loadIfAtEnd() {
    const list = this.scroller;
    // Also not while hidden.
    if (!list?.clientHeight) return;
    const rest = list.scrollHeight - list.scrollTop - list.clientHeight;
    // After an error only the button tries again.
    if (this.next && !this.loading && !this.error && rest < 600) {
      void this.loadMore();
    }
  }

  override willUpdate(changed: Map<PropertyKey, unknown>) {
    if (changed.has("actId")) this.anchor = undefined;
    // Remember the first photo in view, to keep it there.
    this.kept = undefined;
    const list = this.scroller;
    const moves = changed.has("photos") || changed.has("foldersOpen");
    if (moves && list && list.scrollTop > 0) {
      const top = list.getBoundingClientRect().top;
      for (const tile of this.tiles) {
        const box = tile.getBoundingClientRect();
        if (box.bottom > top) {
          this.kept = { id: tile.dataset.id!, top: box.top - top };
          break;
        }
      }
    }
  }

  override updated(changed: Map<PropertyKey, unknown>) {
    const kept = this.kept;
    if (kept) {
      const tile = [...this.tiles].find((t) => t.dataset.id === kept.id);
      const moved = tile
        ? tile.getBoundingClientRect().top -
          this.scroller!.getBoundingClientRect().top -
          kept.top
        : 0;
      // Setting it for nothing would stop a swipe's momentum.
      if (moved) this.scroller!.scrollTop += moved;
    }
    if (changed.has("photos")) {
      for (const tile of this.tiles) {
        if (!this.seen.has(tile.dataset.id!)) this.observer.observe(tile);
      }
    }
    // A page that doesn't fill the grid can't be scrolled.
    const loaded = changed.has("loading") && !this.loading;
    if (loaded || changed.has("photos") || changed.has("foldersOpen")) {
      this.loadIfAtEnd();
    }
  }

  override render() {
    if (this.configured === undefined) {
      return this.error
        ? html`<div class="error-banner" role="alert">${this.error}</div>`
        : html`<p class="muted">Lädt…</p>`;
    }
    if (!this.configured) {
      return html`<p class="muted">Es ist keine Fotoquelle eingerichtet.</p>`;
    }
    const error = this.error || this.sourceError;
    return html`<div class="layout ${classMap({ open: this.foldersOpen })}">
      <div class="head">
        ${this.renderBar()}
        ${
          error
            ? html`<div class="error-banner" role="alert">${error}</div>`
            : nothing
        }
      </div>
      <aside id="folders" aria-label="Ordner" ?hidden=${!this.foldersOpen}>
        <cup-folder-tree
          .folders=${this.folders}
          .chosen=${this.chosen}
          @folders-change=${this.onFolders}
        ></cup-folder-tree>
      </aside>
      <div class="photos" @scroll=${this.loadIfAtEnd}>
      ${
        this.ranges.length
          ? html`<p class="muted small">
              Hervorgehoben: während der Kür entstanden, nach der Dateizeit. Geht
              die Kamerauhr falsch, stimmt das nicht.
            </p>`
          : nothing
      }
      <ul aria-label="Fotos">
        ${repeat(
          this.photos,
          (photo) => photo.id,
          (photo) => this.renderPhoto(photo),
        )}
      </ul>
      ${
        this.next
          ? html`<button
              class="btn more"
              ?disabled=${this.loading}
              @click=${this.loadMore}
            >
              ${this.loading ? "Lädt…" : "Mehr laden"}
            </button>`
          : this.photos.length
            ? nothing
            : html`<p class="muted">
                ${this.loading ? "Lädt…" : "Noch keine Fotos."}
              </p>`
      }
      </div>
    </div>`;
  }

  private toggleFolders() {
    this.foldersOpen = !this.foldersOpen;
    savePref(FOLDERS_OPEN_PREF, this.foldersOpen);
  }

  private renderBar() {
    const chosen = this.chosen;
    const count = this.selected.size;
    return html`<div class="bar">
      <button
        class="btn folders"
        aria-expanded=${this.foldersOpen}
        aria-controls="folders"
        @click=${this.toggleFolders}
      >
        <span class="material-icon" aria-hidden="true"
          >${this.foldersOpen ? "folder_open" : "folder"}</span
        >
        <span
          >Ordner:
          ${
            !chosen.length
              ? "alle"
              : chosen.length === 1
                ? chosen[0]
                : `${chosen.length} gewählt`
          }</span
        >
      </button>
      ${
        this.ranges.length
          ? html`<button
              class="btn"
              ?disabled=${this.loading}
              @click=${this.selectDuring}
            >
              Alle während der Kür
            </button>`
          : nothing
      }
      <button class="btn" ?disabled=${!count} @click=${this.clearSelection}>
        Auswahl aufheben
      </button>
      <span class="small" role="status">
        ${count} ausgewählt
      </span>
    </div>`;
  }

  private renderPhoto(photo: PhotoInfo) {
    const during = takenDuring(photo.modified, this.ranges);
    const linked = kuerfotoStore.has(this.actId, photo.id);
    const time = photoTime.format(new Date(photo.modified));
    return html`<li class=${classMap({ during })}>
      <button
        aria-pressed=${this.selected.has(photo.id)}
        ?disabled=${linked}
        data-id=${photo.id}
        @click=${this.onPhoto}
      >
        ${
          this.seen.has(photo.id)
            ? html`<img
                class="image"
                src=${thumbnailUrl(photo.url)}
                alt="Foto ${time}"
              />`
            : html`<span class="image"></span>`
        }
        <span class="small">${time}</span>
        ${
          photo.folder
            ? html`<span class="small muted">${photo.folder}</span>`
            : nothing
        }
        ${during ? html`<b class="small">während der Kür</b>` : nothing}
        ${linked ? html`<span class="small">verknüpft ✓</span>` : nothing}
      </button>
    </li>`;
  }

  private select(selected: Map<string, PhotoInfo>) {
    this.selected = selected;
    const photos = [...selected.values()].sort(
      (a, b) => Date.parse(a.modified) - Date.parse(b.modified),
    );
    this.dispatchEvent(new CustomEvent("selection-change", { detail: photos }));
  }

  /** Adds those not yet linked to the act. */
  private add(photos: PhotoInfo[]) {
    const selected = new Map(this.selected);
    for (const photo of photos) {
      if (!kuerfotoStore.has(this.actId, photo.id)) {
        selected.set(photo.id, photo);
      }
    }
    this.select(selected);
  }

  private onPhoto(e: MouseEvent) {
    const id = (e.currentTarget as HTMLElement).dataset.id!;
    const photo = this.photos.find((p) => p.id === id)!;
    if (this.anchor && e.shiftKey) {
      const ids = new Set(
        rangeIds(
          this.photos.map((p) => p.id),
          this.anchor,
          id,
        ),
      );
      this.add(this.photos.filter((p) => ids.has(p.id)));
      return;
    }
    this.anchor = id;
    const selected = new Map(this.selected);
    if (!selected.delete(id)) selected.set(id, photo);
    this.select(selected);
  }

  /** Selects the photos taken while the act ran, loading as far back. */
  private async selectDuring() {
    const start = Math.min(...this.ranges.map((range) => range.from));
    try {
      await this.load(async () => {
        while (this.next && Date.parse(this.photos.at(-1)!.modified) >= start) {
          await this.more();
        }
        this.add(
          this.photos.filter((p) => takenDuring(p.modified, this.ranges)),
        );
      });
      this.error = "";
    } catch (error) {
      this.error = failureText("Fotos nicht geladen", error);
    }
  }

  private onFolders(e: CustomEvent<string[]>) {
    this.stored = e.detail;
    savePref(FOLDERS_PREF, e.detail);
    this.photos = [];
    this.seen = new Set();
    this.next = undefined;
    this.anchor = undefined;
    if (this.scroller) this.scroller.scrollTop = 0;
    this.load(() => this.reload()).catch((error) => {
      // The next poll tries again.
      this.listed = undefined;
      this.error = failureText("Fotos nicht geladen", error);
    });
  }
}
