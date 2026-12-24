import {
  afterEach,
  beforeEach,
  describe,
  expect,
  test,
  vi,
} from "vite-plus/test";
import { boardAction, SLIDE_MS, Slideshow } from "../src/ts/kuerfotos.ts";

describe("boardAction", () => {
  test("offers to show the photos of an act that has some", () => {
    expect(boardAction("a", null, true, 2)).toBe("show");
    expect(boardAction("a", "b", true, 1)).toBe("show");
    expect(boardAction("a", null, true, 0)).toBeUndefined();
  });

  test("is blocked outside an award entry", () => {
    expect(boardAction("a", null, false, 1)).toBe("blocked");
  });

  test("hides the shown act, also without photos left", () => {
    expect(boardAction("a", "a", true, 0)).toBe("hide");
  });
});

describe("Slideshow", () => {
  let shown;
  let broken;
  let slideshow;
  const next = () => vi.advanceTimersByTimeAsync(SLIDE_MS);
  const set = async (...urls) => {
    slideshow.set(urls);
    await vi.advanceTimersByTimeAsync(0);
  };

  beforeEach(() => {
    vi.useFakeTimers();
    shown = [];
    broken = new Set();
    slideshow = new Slideshow(
      async (url) => {
        if (broken.has(url)) throw new Error(url);
        return url;
      },
      (photo) => shown.push(photo),
    );
  });
  afterEach(() => vi.useRealTimers());

  test("cycles every 5 s in a loop", async () => {
    expect(SLIDE_MS).toBe(5000);
    await set("a", "b");
    await next();
    await next();
    expect(shown).toEqual(["a", "b", "a"]);
  });

  test("a single photo stays", async () => {
    await set("a");
    await next();
    await next();
    expect(shown).toEqual(["a"]);
  });

  test("the same list again doesn't restart the time", async () => {
    await set("a", "b");
    await vi.advanceTimersByTimeAsync(3000);
    await set("a", "b");
    await vi.advanceTimersByTimeAsync(2000);
    expect(shown).toEqual(["a", "b"]);
  });

  test("leaves out a photo that fails to load", async () => {
    broken.add("b");
    await set("a", "b", "c");
    await next();
    expect(shown).toEqual(["a", "c"]);
  });

  test("shows nothing if none loads, and tries again", async () => {
    broken.add("a");
    await set("a");
    expect(shown).toEqual([undefined]);
    broken.clear();
    await next();
    expect(shown).toEqual([undefined, "a"]);
  });

  test("switches straight to another act, without a gap", async () => {
    await set("a", "b");
    await set("c", "d");
    expect(shown).toEqual(["a", "c"]);
  });

  test("replaces an unlinked photo at once, and empties at once", async () => {
    await set("a", "b");
    await set("b");
    await set();
    await next();
    expect(shown).toEqual(["a", "b", undefined]);
  });

  test("ignores a load that finishes after the list changed", async () => {
    let finish;
    slideshow = new Slideshow(
      () => new Promise((resolve) => (finish = resolve)),
      (photo) => shown.push(photo),
    );
    slideshow.set(["a"]);
    const late = finish;
    slideshow.set([]);
    late("a");
    await vi.advanceTimersByTimeAsync(0);
    expect(shown).toEqual([undefined]);
  });

  test("goes on after a stop with the photo shown", async () => {
    await set("a", "b");
    slideshow.stop();
    await next();
    expect(shown).toEqual(["a"]);
    slideshow.resume();
    await next();
    expect(shown).toEqual(["a", "b"]);
  });

  test("loads the first photo again if stopped before it was there", async () => {
    slideshow.set(["a"]);
    slideshow.stop();
    slideshow.resume();
    await vi.advanceTimersByTimeAsync(0);
    expect(shown).toEqual(["a"]);
  });

  test("has nothing to go on with before it has photos", async () => {
    slideshow.resume();
    await next();
    expect(shown).toEqual([]);
  });
});
