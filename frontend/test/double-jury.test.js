import assert from "node:assert/strict";
import { describe, test } from "vite-plus/test";
import {
  addMember,
  candidates,
  defaultOffsets,
  doubleJuryBody,
  draftFor,
  linkNames,
  moveMember,
  removeMember,
  seatGroups,
  setOffset,
} from "../src/ts/double-jury.ts";

const day1 = "2027-06-01";
const day2 = "2027-06-02";

const link = (position, offset = 0, id = "link") => ({
  id,
  position,
  offset_technical: offset,
  offset_performance: offset,
  offset_dismounts: offset,
});
const session = (id, fields = {}) => ({
  id,
  categories: [{ id: `c-${id}`, name: `K${id}` }],
  needed_technical: 5,
  needed_performance: 4,
  needed_dismounts: 3,
  day: day1,
  ...fields,
});
const unit = (name, ...sessions) => ({ id: name, name, day: day1, sessions });

const units = () => [
  unit("A", session("a", { double_jury: link(2, 5) })),
  unit("B", session("b1"), session("b2", { double_jury: link(1) })),
  unit("C", session("c")),
  unit("D", session("d", { day: day2 })),
  unit("E", session("e", { day: null })),
  unit("F", session("f", { double_jury: link(1, 0, "other") })),
];

const ids = (members) => members.map((m) => m.session.id);

describe("double jury", () => {
  test("a link shows once, where its first member appears, in seat order", () => {
    const groups = seatGroups(units().slice(0, 3), units());
    assert.deepEqual(
      groups.map((g) => [g.link, ids(g.members)]),
      [
        ["link", ["b2", "a"]],
        [null, ["b1"]],
        [null, ["c"]],
      ],
    );
  });

  test("a hidden partner is left out of the rows but still named", () => {
    const groups = seatGroups([units()[0]], units());
    assert.deepEqual(ids(groups[0].members), ["a"]);
    assert.deepEqual(linkNames(units(), "link"), ["Kb2", "A"]);
  });

  test("offers only free sessions of the first member's day", () => {
    const draft = draftFor(units());
    assert.deepEqual(ids(candidates(units(), draft)), ["b1", "c", "d"]);
    assert.deepEqual(ids(candidates(units(), addMember(draft, "c"))), ["b1"]);
  });

  test("editing starts from the current order and offsets, and keeps them", () => {
    const draft = draftFor(units(), "link");
    assert.deepEqual(doubleJuryBody(draft), {
      id: "link",
      sessions: [
        {
          session_id: "b2",
          offset_technical: 0,
          offset_performance: 0,
          offset_dismounts: 0,
        },
        {
          session_id: "a",
          offset_technical: 5,
          offset_performance: 5,
          offset_dismounts: 5,
        },
      ],
    });
  });

  test("blank offsets are left to the server, which the placeholder shows", () => {
    let draft = addMember(addMember(draftFor(units()), "c"), "b1");
    draft = setOffset(draft, 1, "dismounts", "7");
    assert.deepEqual(doubleJuryBody(draft), {
      sessions: [
        { session_id: "c" },
        { session_id: "b1", offset_dismounts: 7 },
      ],
    });
    assert.deepEqual(defaultOffsets(units(), draft), [
      { technical: 0, performance: 0, dismounts: 0 },
      { technical: 5, performance: 4, dismounts: 3 },
    ]);
  });

  test("reordering or removing clears the offsets of the old order", () => {
    const draft = draftFor(units(), "link");
    const moved = moveMember(draft, 1, -1);
    assert.deepEqual(doubleJuryBody(moved).sessions, [
      { session_id: "a" },
      { session_id: "b2" },
    ]);
    assert.deepEqual(doubleJuryBody(removeMember(draft, 0)).sessions, [
      { session_id: "a" },
    ]);
    assert.equal(moveMember(draft, 0, -1), draft);
  });
});
