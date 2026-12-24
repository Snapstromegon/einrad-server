/**
 * The page's one websocket of live events (`/api/ws/live`, ADR 0038) and
 * `LivePoll`, through which components refetch on them.
 */

import type { ReactiveControllerHost } from "lit";
import { PollController } from "./api";
import type { schemas } from "./apiClient";
import { PlayerSocket, type SocketLike } from "./player";

/** Events this close together give one refetch. */
export const BURST_MS = 100;
/** Refetches after missed events are spread over this, not all at once. */
export const SPREAD_MS = 2000;
/** The poll while events arrive: it covers lost ones and the clock. */
export const SLOW_POLL_MS = 60_000;
/** A refetch for an event that didn't work is tried again after this. */
export const RETRY_MS = 5000;
/** A socket this quiet is dead: the server sends a heartbeat every 10 s. */
export const SILENCE_MS = 30_000;

export interface LiveListener {
  /** Refetch what `topics` stand for, after `delayMs`. */
  changed(topics: readonly string[], delayMs: number): void;
  /** What plays now, sent with the events of the topic `playback`. */
  playback(playback: schemas.Playback): void;
  /** Whether events arrive. */
  connection(connected: boolean): void;
}

const liveUrl = () =>
  `${location.protocol === "https:" ? "wss:" : "ws:"}//${location.host}/api/ws/live`;

/**
 * Shares one socket between all listeners: subscribes to the union of their
 * topics, connects when the first needs one and closes when none does.
 */
export class LiveHub {
  private readonly listeners = new Map<LiveListener, readonly string[]>();
  private readonly socket: PlayerSocket<
    schemas.LiveMessage,
    schemas.LiveSubscribe
  >;
  /** What the server confirmed on the open socket. */
  private subscribed = new Set<string>();
  /** The last subscription sent on the open socket. */
  private sent = "";
  private connected = false;
  /** The connection was lost, so events may be missing. */
  private missed = false;
  /** Drops a socket that went silent; JS can't see the pings. */
  private watchdog?: ReturnType<typeof setTimeout>;

  constructor(createSocket?: (url: string) => SocketLike) {
    this.socket = new PlayerSocket({
      url: liveUrl,
      createSocket,
      onOpen: () => {
        this.expectMessage();
        this.subscribe();
      },
      onMessage: (message) => this.receive(message),
      onChange: () => {
        if (this.socket.state === "closed") {
          this.lost();
        }
      },
    });
  }

  /** Adds a listener or changes its topics. */
  set(listener: LiveListener, topics: readonly string[]) {
    const before = this.listeners.get(listener);
    if (before?.join() === topics.join()) {
      return;
    }
    this.listeners.set(listener, topics);
    listener.connection(this.connected);
    this.update();
  }

  delete(listener: LiveListener) {
    if (this.listeners.delete(listener)) {
      this.update();
    }
  }

  /** The login is the cookie of the upgrade request: call when it changes. */
  reconnect() {
    if (this.union().length > 0) {
      this.socket.reconnect();
    }
  }

  private union() {
    return [...new Set([...this.listeners.values()].flat())].sort();
  }

  private update() {
    if (this.union().length === 0) {
      this.socket.close();
      // Nobody is left who could have missed something.
      this.missed = false;
      return;
    }
    this.socket.open();
    this.subscribe();
  }

  private subscribe() {
    const topics = this.union();
    if (topics.join() !== this.sent && this.socket.send({ topics })) {
      this.sent = topics.join();
    }
  }

  private expectMessage() {
    clearTimeout(this.watchdog);
    this.watchdog = setTimeout(() => this.socket.reconnect(), SILENCE_MS);
  }

  private lost() {
    clearTimeout(this.watchdog);
    this.sent = "";
    this.subscribed.clear();
    this.missed = true;
    this.setConnected(false);
  }

  private setConnected(connected: boolean) {
    if (connected !== this.connected) {
      this.connected = connected;
      for (const listener of this.listeners.keys()) {
        listener.connection(connected);
      }
    }
  }

  private receive(message: schemas.LiveMessage) {
    this.expectMessage();
    switch (message.type) {
      case "subscribed": {
        // Changes from before the subscription weren't sent: fetch them.
        const added = new Set(
          message.topics.filter((topic) => !this.subscribed.has(topic)),
        );
        this.subscribed = new Set(message.topics);
        const spread = this.missed;
        this.missed = false;
        this.setConnected(true);
        this.notify((topic) => added.has(topic), spread);
        break;
      }
      case "changed":
        this.notify((topic) => topic === message.topic, false);
        break;
      case "playback":
        for (const [listener, topics] of this.listeners) {
          if (topics.includes("playback")) {
            listener.playback(message.playback);
          }
        }
        break;
      case "resync":
        this.notify(() => true, true);
        break;
      case "error":
        console.warn("Live events:", message.message);
    }
  }

  private notify(concerns: (topic: string) => boolean, spread: boolean) {
    const delay = spread ? BURST_MS + Math.random() * SPREAD_MS : BURST_MS;
    for (const [listener, topics] of this.listeners) {
      const changed = topics.filter(concerns);
      if (changed.length > 0) {
        listener.changed(changed, delay);
      }
    }
  }
}

export const liveHub = new LiveHub();

/**
 * A `PollController` that also runs when one of its `topics` changes, and
 * polls only every `slowMs` while such events arrive.
 *
 * `topics` is read after every update of the host. `changed` holds the topics
 * that had events since the last run; `onPlayback` gets what the events of
 * `playback` carry. A callback that fails, or can't run
 * right now and returns `false`, is called with them again. While the page is
 * hidden, events wait for it to show, unless there is no poll to catch up.
 */
export class LivePoll extends PollController implements LiveListener {
  private changedTopics = new Set<string>();
  private pending?: ReturnType<typeof setTimeout>;
  private due = 0;
  /** Lit updates a removed element too: it must not subscribe again. */
  private mounted = false;
  private readonly baseMs: number;
  private readonly slowMs: number;
  private readonly jitterMs: number;
  private readonly topics: () => readonly string[];
  private readonly hub: LiveHub;
  private readonly onPlayback?: (playback: schemas.Playback) => void;

  constructor(
    host: ReactiveControllerHost,
    topics: () => readonly string[],
    callback: (signal: AbortSignal, changed: ReadonlySet<string>) => unknown,
    intervalMs: number,
    {
      slowMs = Math.max(intervalMs, SLOW_POLL_MS),
      jitterMs = 0,
      hub = liveHub,
      onPlayback,
    }: {
      slowMs?: number;
      jitterMs?: number;
      hub?: LiveHub;
      onPlayback?: (playback: schemas.Playback) => void;
    } = {},
  ) {
    super(host, intervalMs, async (signal) => {
      const changed = this.changedTopics;
      this.changedTopics = new Set();
      const retry = () => {
        if (changed.size > 0) {
          this.changed([...changed], Math.min(intervalMs, RETRY_MS));
        }
      };
      try {
        if ((await callback(signal, changed)) === false) {
          retry();
        }
      } catch (error) {
        retry();
        throw error;
      }
    });
    this.baseMs = intervalMs;
    this.slowMs = slowMs;
    this.jitterMs = jitterMs;
    this.topics = topics;
    this.hub = hub;
    this.onPlayback = onPlayback;
  }

  override hostConnected() {
    super.hostConnected();
    this.mounted = true;
    this.hub.set(this, this.topics());
  }

  hostUpdated() {
    if (this.mounted) {
      this.hub.set(this, this.topics());
    }
  }

  override hostDisconnected() {
    super.hostDisconnected();
    this.mounted = false;
    this.hub.delete(this);
    clearTimeout(this.pending);
    this.pending = undefined;
    this.changedTopics.clear();
  }

  changed(topics: readonly string[], delayMs: number) {
    // A run that fails after the removal asks for a retry.
    if (!this.mounted) {
      return;
    }
    for (const topic of topics) {
      this.changedTopics.add(topic);
    }
    const delay = delayMs + Math.random() * this.jitterMs;
    const due = Date.now() + delay;
    // A waiting refetch covers this one, unless this one is due sooner.
    if (this.pending !== undefined && this.due <= due) {
      return;
    }
    clearTimeout(this.pending);
    this.due = due;
    this.pending = setTimeout(() => {
      this.pending = undefined;
      // Showing the page runs the poll, which picks the topics up.
      if (
        document.visibilityState !== "hidden" ||
        !Number.isFinite(this.baseMs)
      ) {
        this.request();
      }
    }, delay);
  }

  playback(playback: schemas.Playback) {
    this.onPlayback?.(playback);
  }

  connection(connected: boolean) {
    this.setInterval(connected ? this.slowMs : this.baseMs);
  }
}
