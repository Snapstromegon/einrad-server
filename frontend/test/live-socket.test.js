/* global document, Event, EventTarget, setImmediate */
import assert from "node:assert/strict";
import { afterEach, beforeEach, describe, test, vi } from "vite-plus/test";
import {
  BURST_MS,
  LiveHub,
  LivePoll,
  RETRY_MS,
  SILENCE_MS,
  SPREAD_MS,
} from "../src/ts/live-socket.ts";

const flush = () => new Promise((resolve) => setImmediate(resolve));
const deferred = () => {
  let resolve;
  const promise = new Promise((r) => {
    resolve = r;
  });
  return { promise, resolve };
};

/** A hub on fake sockets; `server` acts on the newest one. */
const setup = () => {
  const sockets = [];
  const hub = new LiveHub((url) => {
    const socket = {
      url,
      sent: [],
      closed: false,
      send(data) {
        this.sent.push(JSON.parse(data).topics);
      },
      close() {
        this.closed = true;
      },
    };
    sockets.push(socket);
    return socket;
  });
  const server = {
    get socket() {
      return sockets.at(-1);
    },
    send(message) {
      this.socket.onmessage({ data: JSON.stringify(message) });
    },
    /** Opens the socket and confirms what it asked for. */
    accept() {
      this.socket.onopen();
      this.send({ type: "subscribed", topics: this.socket.sent.at(-1) });
    },
    changed(topic) {
      this.send({ type: "changed", topic });
    },
    drop() {
      this.socket.onclose({ code: 1006 });
    },
  };
  return { hub, sockets, server };
};

/** A mounted component polling `topics`; `runs` holds what each run got. */
const mount = (
  hub,
  topics,
  {
    interval = 1000,
    callback = () => undefined,
    slowMs,
    jitterMs,
    onPlayback,
  } = {},
) => {
  const host = { addController: () => undefined };
  const runs = [];
  const poll = new LivePoll(
    host,
    typeof topics === "function" ? topics : () => topics,
    (signal, changed) => {
      runs.push([...changed].sort());
      return callback(signal, changed);
    },
    interval,
    { hub, slowMs, jitterMs, onPlayback },
  );
  poll.hostConnected();
  return { poll, runs };
};

const advance = async (ms) => {
  await vi.advanceTimersByTimeAsync(ms);
  await flush();
};

describe("live events", () => {
  beforeEach(() => {
    globalThis.document = Object.assign(new EventTarget(), {
      visibilityState: "visible",
    });
    globalThis.location = { protocol: "https:", host: "cup.example.org" };
    vi.useFakeTimers({
      toFake: [
        "setInterval",
        "clearInterval",
        "setTimeout",
        "clearTimeout",
        "Date",
      ],
    });
    vi.spyOn(Math, "random").mockReturnValue(0.5);
  });

  afterEach(() => {
    vi.useRealTimers();
    vi.restoreAllMocks();
    delete globalThis.document;
    delete globalThis.location;
  });

  test("shares one socket, subscribed to the union of the topics", () => {
    const { hub, sockets, server } = setup();
    mount(hub, ["timeplan"]);
    assert.equal(sockets.length, 1);
    assert.equal(server.socket.url, "wss://cup.example.org/api/ws/live");
    server.accept();
    mount(hub, ["startlist", "timeplan"]);
    assert.equal(sockets.length, 1);
    assert.deepEqual(server.socket.sent, [
      ["timeplan"],
      ["startlist", "timeplan"],
    ]);
  });

  test("connects with the first topic and closes without any", () => {
    const { hub, sockets, server } = setup();
    let topics = [];
    const user = mount(hub, () => topics, { interval: Infinity });
    assert.equal(sockets.length, 0);
    topics = ["user.1"];
    user.poll.hostUpdated();
    assert.equal(sockets.length, 1);
    const other = mount(hub, ["timeplan"]);
    server.accept();
    other.poll.hostDisconnected();
    assert.equal(server.socket.closed, false);
    assert.deepEqual(server.socket.sent.at(-1), ["user.1"]);
    user.poll.hostDisconnected();
    assert.equal(server.socket.closed, true);
    vi.advanceTimersByTime(60_000);
    assert.equal(sockets.length, 1);
  });

  test("fetches once subscribed and gives a burst one fetch", async () => {
    const { hub, server } = setup();
    const { runs } = mount(hub, ["startlist", "timeplan"]);
    server.accept();
    await advance(BURST_MS);
    assert.deepEqual(runs, [["startlist", "timeplan"]]);
    server.changed("timeplan");
    server.changed("startlist");
    server.changed("timeplan");
    await advance(BURST_MS);
    assert.equal(runs.length, 2);
    assert.deepEqual(runs[1], ["startlist", "timeplan"]);
  });

  test("hands over what plays, without a fetch", async () => {
    const { hub, server } = setup();
    const received = [];
    const moderation = mount(hub, ["playback"], {
      onPlayback: (playback) => received.push(playback),
    });
    const other = mount(hub, ["timeplan"], {
      onPlayback: () => assert.fail("not subscribed"),
    });
    server.accept();
    await advance(BURST_MS);
    server.send({ type: "playback", playback: { state: "paused" } });
    await advance(BURST_MS);
    assert.deepEqual(received, [{ state: "paused" }]);
    assert.equal(moderation.runs.length, 1);
    assert.equal(other.runs.length, 1);
  });

  test("only tells who subscribed the topic", async () => {
    const { hub, server } = setup();
    const timeplan = mount(hub, ["timeplan"]);
    const user = mount(hub, ["user.1"], { interval: Infinity });
    server.accept();
    await advance(BURST_MS);
    server.changed("user.1");
    await advance(BURST_MS);
    assert.equal(timeplan.runs.length, 1);
    assert.equal(user.runs.length, 2);
  });

  test("runs once more after events during a fetch", async () => {
    const { hub, server } = setup();
    let pending = deferred();
    const { runs } = mount(hub, ["timeplan"], {
      callback: () => pending.promise,
    });
    server.accept();
    await advance(BURST_MS);
    for (let i = 0; i < 3; i++) {
      server.changed("timeplan");
      await advance(BURST_MS);
    }
    assert.equal(runs.length, 1);
    const first = pending;
    pending = deferred();
    first.resolve();
    await flush();
    assert.equal(runs.length, 2);
    pending.resolve();
    await advance(BURST_MS);
    assert.equal(runs.length, 2);
  });

  test("tries again while the component can't fetch", async () => {
    const { hub, server } = setup();
    let busy = true;
    const { runs } = mount(hub, ["timeplan"], {
      callback: () => (busy ? false : undefined),
    });
    server.accept();
    await advance(BURST_MS);
    busy = false;
    await advance(1000);
    assert.deepEqual(runs.at(-1), ["timeplan"]);
    const count = runs.length;
    await advance(5000);
    assert.equal(runs.length, count);
  });

  test("spreads the refetch after a resync", async () => {
    const { hub, server } = setup();
    const { runs } = mount(hub, ["timeplan"]);
    server.accept();
    await advance(BURST_MS);
    server.send({ type: "resync" });
    await advance(BURST_MS + SPREAD_MS / 2 - 1);
    assert.equal(runs.length, 1);
    await advance(1);
    assert.equal(runs.length, 2);
  });

  test("an event doesn't wait for a spread refetch", async () => {
    const { hub, server } = setup();
    const { runs } = mount(hub, ["timeplan"]);
    server.accept();
    await advance(BURST_MS);
    server.send({ type: "resync" });
    server.changed("timeplan");
    await advance(BURST_MS);
    assert.equal(runs.length, 2);
    await advance(SPREAD_MS);
    assert.equal(runs.length, 2);
  });

  test("reconnects and refetches spread after subscribing again", async () => {
    const { hub, sockets, server } = setup();
    const { runs } = mount(hub, ["timeplan"], { interval: 100_000 });
    server.accept();
    await advance(BURST_MS);
    server.drop();
    await advance(1000);
    assert.equal(sockets.length, 2);
    // The next attempt waits longer.
    server.drop();
    await advance(1999);
    assert.equal(sockets.length, 2);
    await advance(1);
    assert.equal(sockets.length, 3);
    server.accept();
    assert.deepEqual(server.socket.sent, [["timeplan"]]);
    await advance(BURST_MS);
    assert.equal(runs.length, 1);
    await advance(SPREAD_MS / 2);
    assert.equal(runs.length, 2);
  });

  test("polls slowly only while connected", async () => {
    const { hub, server } = setup();
    const { runs } = mount(hub, ["timeplan"]);
    await advance(3000);
    assert.equal(runs.length, 3);
    server.accept();
    await advance(BURST_MS);
    const connected = runs.length;
    // Heartbeats keep the quiet socket alive.
    for (const ms of [20_000, 20_000, 19_000]) {
      await advance(ms);
      server.send({ type: "heartbeat" });
    }
    assert.equal(runs.length, connected);
    await advance(1000);
    assert.equal(runs.length, connected + 1);
    server.drop();
    await advance(3000);
    assert.equal(runs.length, connected + 4);
  });

  test("keeps the interval of a poll whose data has no events", async () => {
    const { hub, server } = setup();
    const { runs } = mount(hub, ["timeplan"], { slowMs: 1000 });
    server.accept();
    await advance(3000);
    assert.equal(runs.length, 4);
  });

  test("a removed component doesn't subscribe again", () => {
    const { hub, sockets, server } = setup();
    const { poll } = mount(hub, ["timeplan"]);
    server.accept();
    poll.hostDisconnected();
    poll.hostUpdated();
    assert.equal(server.socket.closed, true);
    assert.equal(sockets.length, 1);
  });

  test("tries a failed refetch for an event again", async () => {
    vi.spyOn(console, "error").mockImplementation(() => undefined);
    const { hub, server } = setup();
    let fail = false;
    const { runs } = mount(hub, ["timeplan"], {
      interval: 20_000,
      callback: () => {
        if (fail) {
          fail = false;
          throw new Error("Kaputt");
        }
      },
    });
    server.accept();
    await advance(BURST_MS);
    fail = true;
    server.changed("timeplan");
    await advance(BURST_MS + RETRY_MS);
    assert.deepEqual(runs.slice(1), [["timeplan"], ["timeplan"]]);
  });

  test("a hidden page fetches events once shown", async () => {
    const { hub, server } = setup();
    const { runs } = mount(hub, ["timeplan"]);
    const user = mount(hub, ["user.1"], { interval: Infinity });
    server.accept();
    await advance(BURST_MS);
    document.visibilityState = "hidden";
    document.dispatchEvent(new Event("visibilitychange"));
    server.changed("timeplan");
    server.changed("user.1");
    await advance(BURST_MS);
    assert.equal(runs.length, 1);
    assert.equal(user.runs.length, 2);
    document.visibilityState = "visible";
    document.dispatchEvent(new Event("visibilitychange"));
    await flush();
    assert.deepEqual(runs.at(-1), ["timeplan"]);
    assert.equal(runs.length, 2);
  });

  test("replaces a socket that went silent", async () => {
    const { hub, sockets, server } = setup();
    mount(hub, ["timeplan"]);
    server.accept();

    await advance(SILENCE_MS - 1);
    server.send({ type: "heartbeat" });
    await advance(SILENCE_MS - 1);
    assert.equal(sockets.length, 1);

    await advance(1);
    assert.equal(sockets.length, 2);
    assert.equal(sockets[0].closed, true);
  });

  test("delays the refetch after an event by the jitter", async () => {
    vi.spyOn(Math, "random").mockReturnValue(0.5);
    const { hub, server } = setup();
    const { runs } = mount(hub, ["timeplan"], { jitterMs: 1000 });
    server.accept();
    await advance(BURST_MS + 500);
    runs.length = 0;

    server.changed("timeplan");
    await advance(BURST_MS + 499);
    assert.equal(runs.length, 0);
    await advance(1);
    assert.equal(runs.length, 1);
    vi.restoreAllMocks();
  });

  test("reconnects for a new login", async () => {
    const { hub, sockets, server } = setup();
    const { runs } = mount(hub, ["user.1"], { interval: Infinity });
    server.accept();
    await advance(BURST_MS);
    const old = server.socket;
    hub.reconnect();
    assert.equal(old.closed, true);
    assert.equal(sockets.length, 2);
    server.accept();
    await advance(BURST_MS + SPREAD_MS);
    assert.equal(runs.length, 2);
  });
});
