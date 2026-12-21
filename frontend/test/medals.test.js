import assert from "node:assert/strict";
import { describe, test } from "vite-plus/test";
import {
  finalAwards,
  sheetsOf,
  summarizeMedals,
  trophyList,
  withSheets,
} from "../src/ts/medals.ts";

const act = (category, regular, replacements = 0) => ({
  category,
  participants: [
    ...Array.from({ length: regular }, () => ({ is_replacement: false })),
    ...Array.from({ length: replacements }, () => ({ is_replacement: true })),
  ],
});

const podium = {
  trophy_places: 3,
  trophy_winners_get_medal: false,
  replacements_get_medal: true,
  finals_get_certificates: true,
};
const firstOnly = { ...podium, trophy_places: 1 };

const final = (name, act_type, counts, description = null) => ({
  name,
  description,
  act_type,
  slot_groups: counts.map((count) => ({ label: "", count })),
});

describe("medals", () => {
  test("summarizeMedals counts the riders of the three largest starts", () => {
    const categories = [
      {
        name: "KGU15",
        description: "Kleingruppe U15",
        act_type: "group_small",
      },
      { name: "EWU11", description: "", act_type: "single" },
      { name: "GG15+", description: null, act_type: "group_large" },
    ];
    const acts = [
      act("KGU15", 4),
      act("KGU15", 3, 1),
      act("KGU15", 6),
      act("KGU15", 5, 2),
      act(null, 2),
      act("GG15+", 12),
      act("GG15+", 10),
    ];
    const [groups, singles, large] = summarizeMedals(categories, acts, podium);
    assert.equal(groups.label, "Kleingruppe U15");
    assert.equal(groups.starts, 4);
    // Gold, silver and bronze each for the largest start (5 + 2 replacement
    // riders), as any start may win; replacements get a medal too.
    assert.deepEqual(groups.medals, [7, 7, 7]);
    assert.equal(groups.minPerStart, 4);
    assert.equal(groups.maxPerStart, 7);
    // A certificate for every rider of every start, replacements included.
    assert.equal(groups.certificates, 21);
    assert.equal(large.certificates, 22);
    assert.equal(singles.certificates, 0);
    assert.equal(singles.label, "EWU11");
    assert.deepEqual(singles.medals, [0, 0, 0]);
    // Group categories are finals themselves: a trophy for each start on
    // the podium, besides the riders' medals.
    assert.deepEqual(groups.trophies, [1, 1, 1]);
    assert.deepEqual(singles.trophies, [0, 0, 0]);
    // Two starts: no bronze.
    assert.deepEqual(large.medals, [12, 12, 0]);
    assert.deepEqual(large.trophies, [1, 1, 0]);

    // Trophies only for the winner; every podium rider still gets a medal.
    const [winnerOnly] = summarizeMedals(categories, acts, firstOnly);
    assert.deepEqual(winnerOnly.trophies, [1, 0, 0]);
    assert.deepEqual(winnerOnly.medals, [7, 7, 7]);

    // Without medals for replacements the largest start has 6 regular
    // riders; every rider still gets a certificate.
    const [regularOnly] = summarizeMedals(categories, acts, {
      ...podium,
      replacements_get_medal: false,
    });
    assert.deepEqual(regularOnly.medals, [6, 6, 6]);
    assert.equal(regularOnly.minPerStart, 3);
    assert.equal(regularOnly.maxPerStart, 6);
    assert.equal(regularOnly.certificates, 21);
  });

  test("single and pair categories get no trophies", () => {
    const [pairs] = summarizeMedals(
      [{ name: "PU13", description: "Paar U13", act_type: "pair" }],
      [act("PU13", 2), act("PU13", 2), act("PU13", 2)],
      podium,
    );
    assert.deepEqual(pairs.medals, [2, 2, 2]);
    assert.deepEqual(pairs.trophies, [0, 0, 0]);
  });

  const finals = [
    final("Finale 1 EW", "single", [5], "Finale 1 Einzel Weiblich"),
    final("Finale 2 P", "pair", [4, 4]),
    final("Finale P klein", "pair", [2]),
    final("Leer", "single", []),
  ];
  const awards = (settings) =>
    finalAwards(finals, settings).map((f) => [f.label, f.trophies, f.medals]);

  test("finalAwards gives every rider of the first three places a trophy", () => {
    // A pair is two trophies per place; a final with several slot groups is
    // one ranking.
    assert.deepEqual(awards(podium), [
      ["Finale 1 Einzel Weiblich", [1, 1, 1], [0, 0, 0]],
      ["Finale 2 P", [2, 2, 2], [0, 0, 0]],
      ["Finale P klein", [2, 2, 0], [0, 0, 0]],
      ["Leer", [0, 0, 0], [0, 0, 0]],
    ]);
  });

  test("with trophies only for the winner, the other podium places get medals", () => {
    assert.deepEqual(awards(firstOnly), [
      ["Finale 1 Einzel Weiblich", [1, 0, 0], [0, 1, 1]],
      ["Finale 2 P", [2, 0, 0], [0, 2, 2]],
      ["Finale P klein", [2, 0, 0], [0, 2, 0]],
      ["Leer", [0, 0, 0], [0, 0, 0]],
    ]);
  });

  test("trophy winners can get a medal too", () => {
    assert.deepEqual(awards({ ...firstOnly, trophy_winners_get_medal: true }), [
      ["Finale 1 Einzel Weiblich", [1, 0, 0], [1, 1, 1]],
      ["Finale 2 P", [2, 0, 0], [2, 2, 2]],
      ["Finale P klein", [2, 0, 0], [2, 2, 0]],
      ["Leer", [0, 0, 0], [0, 0, 0]],
    ]);
  });

  test("finalAwards gives every rider of a final a certificate", () => {
    const certificates = (settings) =>
      finalAwards(finals, settings).map((f) => f.certificates);
    // A pair is two riders per slot.
    assert.deepEqual(certificates(podium), [5, 16, 4, 0]);
    assert.deepEqual(
      certificates({ ...podium, finals_get_certificates: false }),
      [0, 0, 0, 0],
    );
  });

  test("group finals are left out: their category counts the groups", () => {
    // A group final has one placeholder slot (ADR 0015); the groups start
    // directly in it, so only the category knows how many there are.
    const awards = finalAwards(
      [
        final("Finale KG", "group_small", [1]),
        final("Finale EW", "single", [3]),
      ],
      podium,
    );
    assert.deepEqual(
      awards.map((f) => f.name),
      ["Finale EW"],
    );
  });

  test("stickers of categories and finals share the sheets of 65", () => {
    const label = (name, medals) => ({ name, label: name, medals });
    const categories = withSheets([
      label("A", [20, 20, 20]),
      label("B", [2, 2, 2]),
    ]);
    const finals = withSheets(
      [label("F", [0, 1, 1]), label("G", [0, 0, 0])],
      66,
    );
    assert.deepEqual(
      [...categories, ...finals].map((r) => [r.firstSheet, r.lastSheet]),
      [
        [1, 1],
        [1, 2],
        [2, 2],
        [2, 2],
      ],
    );
    assert.deepEqual(
      sheetsOf([...categories, ...finals]).map((sheet) => sheet.length),
      [65, 3],
    );
  });

  test("trophyList names every trophy by its place", () => {
    assert.deepEqual(
      trophyList([
        { label: "Kleingruppe U15", trophies: [1, 1, 0] },
        { label: "Einzel Männlich Junior Expert", trophies: [1, 0, 0] },
        { label: "Paar", trophies: [2, 2, 2] },
        { label: "Leer", trophies: [0, 0, 0] },
      ]),
      [
        { title: "1. Platz Kleingruppe U15", count: 1 },
        { title: "2. Platz Kleingruppe U15", count: 1 },
        { title: "1. Platz Einzel Männlich Junior Expert", count: 1 },
        { title: "1. Platz Paar", count: 2 },
        { title: "2. Platz Paar", count: 2 },
        { title: "3. Platz Paar", count: 2 },
      ],
    );
  });
});
