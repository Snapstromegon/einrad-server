import assert from "node:assert/strict";
import { describe, test } from "vite-plus/test";
import { actRanges, takenDuring, thumbnailUrl } from "../src/ts/kuerfotos.ts";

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
