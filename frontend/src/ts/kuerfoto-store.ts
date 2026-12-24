// The Kürfotos as the pages show them, with the links still being fetched. It
// lives beside the pages, so a link keeps running (and shows its progress)
// when the live act moves on or the tab changes.
import type { ReactiveControllerHost } from "lit";
import { ApiError, errorMessage, unwrap } from "./api";
import { client, type schemas } from "./apiClient";
import { thumbnailUrl } from "./kuerfotos";

type Kuerfoto = schemas.Kuerfoto;
type PhotoInfo = schemas.PhotoInfo;

export type LinkSource = { photo: PhotoInfo } | { url: string };

export interface LinkJob {
  actId: string;
  source: LinkSource;
  preview?: string;
  /** The request failed; a failed fetch is a Kürfoto with `error` instead. */
  error?: string;
}

/** Fewer than the browser's connections per host, so the polls get through. */
const PARALLEL = 3;
/** The server's `error` of a Kürfoto whose first fetch still runs. */
const NOT_FETCHED = "Noch nicht abgerufen.";

class KuerfotoStore extends EventTarget {
  loaded = false;
  private list: Kuerfoto[] = [];
  private jobs: LinkJob[] = [];
  private waiting: LinkJob[] = [];
  private running = 0;
  /** Kürfotos with a running unlink or retry. */
  readonly busy = new Set<string>();
  /** `act|photo` linked since the page was loaded: the server doesn't say. */
  private linked = new Set<string>();
  /** A load that ran during a change is outdated. */
  private version = 0;

  async load(signal?: AbortSignal) {
    const version = this.version;
    const list = await unwrap(client.listKuerfotos({ signal }));
    if (version !== this.version) return;
    this.list = list;
    this.loaded = true;
    this.changed();
  }

  of(actId: string) {
    const linking = this.jobsOf(actId).some((job) => !job.error);
    return this.list.filter(
      (k) => k.act_id === actId && !(linking && k.error === NOT_FETCHED),
    );
  }

  jobsOf(actId: string) {
    return this.jobs.filter((job) => job.actId === actId);
  }

  /** The acts with photos still being linked from here, or that couldn't be. */
  openActs() {
    const linkedHere = new Set(
      [...this.linked].map((key) => key.split("|")[0]),
    );
    return new Set([
      ...this.jobs.map((job) => job.actId),
      ...this.list
        .filter((k) => k.status !== "available" && linkedHere.has(k.act_id))
        .map((k) => k.act_id),
    ]);
  }

  /** Whether this photo is linked to the act or on its way. */
  has(actId: string, photoId: string) {
    return (
      this.linked.has(`${actId}|${photoId}`) ||
      this.jobsOf(actId).some(
        ({ source, error }) =>
          !error && "photo" in source && source.photo.id === photoId,
      )
    );
  }

  link(actId: string, source: LinkSource) {
    const job: LinkJob = {
      actId,
      source,
      preview: "photo" in source ? thumbnailUrl(source.photo.url) : undefined,
    };
    this.jobs.push(job);
    this.waiting.push(job);
    this.changed();
    this.pump();
  }

  dismiss(job: LinkJob) {
    this.jobs = this.jobs.filter((other) => other !== job);
    this.changed();
  }

  async unlink(kuerfoto: Kuerfoto) {
    await this.command(kuerfoto.id, async () => {
      await unwrap(client.unlinkKuerfoto({ body: { id: kuerfoto.id } }));
      this.list = this.list.filter((k) => k.id !== kuerfoto.id);
      // Which photo it was is unknown, so any may be linked again.
      for (const key of this.linked) {
        if (key.startsWith(`${kuerfoto.act_id}|`)) this.linked.delete(key);
      }
    });
  }

  /** Why the fetch failed again, or nothing. */
  async retry(id: string) {
    let error: string | null | undefined;
    await this.command(id, async () => {
      const kuerfoto = await unwrap(client.retryKuerfoto({ body: { id } }));
      this.upsert(kuerfoto);
      error = kuerfoto.error;
    });
    return error;
  }

  private async command(id: string, run: () => Promise<void>) {
    this.busy.add(id);
    this.changed();
    try {
      await run();
    } finally {
      this.busy.delete(id);
      this.version++;
      this.changed();
    }
  }

  private pump() {
    while (this.running < PARALLEL && this.waiting.length) {
      void this.run(this.waiting.shift()!);
    }
  }

  private async run(job: LinkJob) {
    this.running++;
    const { actId: act_id, source } = job;
    try {
      const kuerfoto = await unwrap(
        "photo" in source
          ? client.linkKuerfotoFromSource({
              body: { act_id, photo_id: source.photo.id },
            })
          : client.linkKuerfotoUrl({ body: { act_id, url: source.url } }),
      );
      if ("photo" in source) this.linked.add(`${act_id}|${source.photo.id}`);
      this.jobs = this.jobs.filter((other) => other !== job);
      this.upsert(kuerfoto);
    } catch (error) {
      // Linked before this page was loaded: nothing to do.
      if (
        "photo" in source &&
        error instanceof ApiError &&
        error.status === 409
      ) {
        this.linked.add(`${act_id}|${source.photo.id}`);
        this.jobs = this.jobs.filter((other) => other !== job);
      } else {
        job.error = errorMessage(error);
      }
    }
    this.running--;
    this.version++;
    this.changed();
    this.pump();
  }

  private upsert(kuerfoto: Kuerfoto) {
    this.list = [...this.list.filter((k) => k.id !== kuerfoto.id), kuerfoto];
  }

  private changed() {
    this.dispatchEvent(new Event("change"));
  }
}

export const kuerfotoStore = new KuerfotoStore();

/** Renders `host` again when the store changes. */
export const watchKuerfotos = (host: ReactiveControllerHost) => {
  const update = () => host.requestUpdate();
  host.addController({
    hostConnected: () => {
      kuerfotoStore.addEventListener("change", update);
      update();
    },
    hostDisconnected: () => kuerfotoStore.removeEventListener("change", update),
  });
};
