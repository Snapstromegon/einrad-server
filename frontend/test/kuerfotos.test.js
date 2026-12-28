import assert from "node:assert/strict";
import { describe, test } from "vite-plus/test";
import {
  actRanges,
  defaultActId,
  existingFolders,
  folderState,
  folderTree,
  rangeIds,
  takenDuring,
  thumbnailUrl,
  toggleFolder,
} from "../src/ts/kuerfotos.ts";

const act = (id, started_at, ended_at) => ({ id, started_at, ended_at });
const block = (slots) => ({ timeplan_entry: { Acts: { slots } } });

const timeplan = {
  items: [
    block([
      { Act: act("a", "2027-06-01T10:00:00Z", "2027-06-01T10:05:00Z") },
      { Act: act("b", null, null) },
    ]),
    { timeplan_entry: { Custom: { label: "Mittag" } } },
    // Running: no end yet.
    block([{ Act: act("a", "2027-06-02T12:00:00+02:00", null) }]),
  ],
};

describe("Kürfotos", () => {
  test("a photo counts while the act ran, in any of its runs", () => {
    const ranges = actRanges(timeplan, "a");
    assert.equal(ranges.length, 2);
    // Instants are compared, whatever the offset.
    assert.ok(takenDuring("2027-06-01T12:03:00+02:00", ranges));
    assert.ok(takenDuring("2027-06-02T11:00:00Z", ranges));
    assert.ok(!takenDuring("2027-06-01T10:06:00Z", ranges));
    assert.ok(!takenDuring("2027-06-02T09:59:00Z", ranges));
  });

  test("an act that hasn't run has no time", () => {
    assert.deepEqual(actRanges(timeplan, "b"), []);
  });

  test("the thumbnail keeps an existing query", () => {
    assert.equal(thumbnailUrl("/api/photos/1"), "/api/photos/1?thumbnail=true");
    assert.equal(thumbnailUrl("/i?id=1"), "/i?id=1&thumbnail=true");
  });
});

describe("Fotos tab", () => {
  test("preselects the running act, else the last finished one", () => {
    assert.equal(defaultActId(timeplan), "a");
    const done = {
      items: [
        block([
          { Act: act("x", "2027-06-01T11:00:00Z", "2027-06-01T11:05:00Z") },
          { Act: act("y", "2027-06-01T10:00:00Z", "2027-06-01T10:05:00Z") },
          { Act: act("z", null, null) },
        ]),
      ],
    };
    assert.equal(defaultActId(done), "x");
    assert.equal(defaultActId({ items: [] }), undefined);
  });

  test("a range goes both ways and survives a lost anchor", () => {
    const ids = ["a", "b", "c", "d"];
    assert.deepEqual(rangeIds(ids, "b", "d"), ["b", "c", "d"]);
    assert.deepEqual(rangeIds(ids, "d", "b"), ["b", "c", "d"]);
    assert.deepEqual(rangeIds(ids, "c", "c"), ["c"]);
    assert.deepEqual(rangeIds(ids, "gone", "b"), ["b"]);
  });

  const folders = [
    { path: "", photos: 4 },
    { path: "Freitag", photos: 3 },
    { path: "Freitag/Kamera 10", photos: 1 },
    { path: "Freitag/Kamera 2", photos: 2 },
    { path: "Frei", photos: 1 },
  ];

  test("builds the folder tree, sorted", () => {
    const root = folderTree(folders);
    assert.equal(root.photos, 4);
    assert.deepEqual(
      root.children.map((node) => node.name),
      ["Frei", "Freitag"],
    );
    assert.deepEqual(
      root.children[1].children.map((node) => [node.name, node.photos]),
      [
        ["Kamera 2", 2],
        ["Kamera 10", 1],
      ],
    );
  });

  test("ticking folders", () => {
    const chosen = toggleFolder(["Freitag/Kamera 2", "Frei"], "Freitag");
    assert.deepEqual(chosen, ["Frei", "Freitag"]);
    assert.equal(folderState(chosen, "Freitag"), "chosen");
    assert.equal(folderState(chosen, "Freitag/Kamera 2"), "included");
    assert.equal(folderState(["Freitag/Kamera 2"], "Freitag"), "partial");
    // "Frei" is not above "Freitag".
    assert.equal(folderState(["Frei"], "Freitag"), "none");
    assert.deepEqual(toggleFolder(chosen, "Freitag"), ["Frei"]);
    assert.deepEqual(existingFolders(["Frei", "Weg"], folders), ["Frei"]);
  });
});
