import assert from "node:assert/strict";
import { describe, test } from "vite-plus/test";
import CupViewStartlist, {
  buildStartlist,
} from "../src/ts/components/views/cup-view-startlist.ts";

/** Every value bound anywhere in a Lit template, `repeat` items included. */
const templateText = (value) => {
  if (Array.isArray(value)) {
    return value.map(templateText).join("");
  }
  if (value?.strings) {
    return value.strings.reduce(
      (text, part, i) => text + part + templateText(value.values[i] ?? ""),
      "",
    );
  }
  // A directive, here `repeat(items, key, render)`.
  if (value?.values) {
    const [items, , render] = value.values;
    return templateText(items.map(render));
  }
  return String(value);
};

const section = (number) => ({
  id: "EWU13",
  title: "Einzel Weiblich U13",
  category: "EWU13",
  rows: [{ id: "1", number, name: "Sternenstaub", who: "Erika Mustermann" }],
});

const rider = { firstname: "Erika", lastname: "Mustermann", club_name: "RSV" };
const act = {
  id: "1",
  name: "Sternenstaub",
  act_type: "single",
  category: "EWU13",
  participants: [rider],
  start_number: 4,
};
const finalist = (id, start_number, placed) => ({
  Finalist: {
    id,
    start_number,
    label: `${id}. Finalist (JE EW)`,
    final_id: "final",
    final_name: "Finale EW",
    final_description: "Finale Einzel Weiblich",
    predicted_start: "2027-06-06T10:00:00Z",
    act: placed ? { id: "1" } : null,
  },
});

describe("start list", () => {
  const view = Object.create(CupViewStartlist.prototype);

  test("shows the start number", () => {
    assert.match(
      templateText(view.renderSection(section(22))),
      /<td class="number">22<\/td>/,
    );
  });

  test("shows that there is no number yet", () => {
    assert.match(
      templateText(view.renderSection(section(null))),
      /<td class="number">⌛<\/td>/,
    );
  });

  test("lists a final with the numbers of its places", () => {
    const { sections } = buildStartlist([{ name: "EWU13" }], [act], {
      items: [
        {
          timeplan_entry: {
            Acts: {
              categories: [],
              warmup_seconds: 0,
              slots: [finalist("1", 30, true), finalist("2", 31, false)],
            },
          },
        },
      ],
    });
    assert.deepEqual(
      sections.map((s) => [s.title, s.rows.map((r) => [r.number, r.name])]),
      [
        ["EWU13", [[4, "Sternenstaub"]]],
        [
          "Finale Einzel Weiblich",
          [
            [30, "Sternenstaub"],
            [31, ""],
          ],
        ],
      ],
    );
  });

  test("lists a rerun where it runs, with its start's number", () => {
    const slot = (start, rerun, id = "1") => ({
      Act: { id, rerun, predicted_start: start },
    });
    const other = { ...act, id: "2", start_number: 5 };
    const { sections } = buildStartlist([{ name: "EWU13" }], [act, other], {
      items: [
        {
          timeplan_entry: {
            Acts: {
              categories: ["EWU13"],
              warmup_seconds: 0,
              slots: [
                slot("10:00"),
                slot("11:00", 7),
                slot("12:00", undefined, "2"),
              ],
            },
          },
        },
      ],
    });
    assert.deepEqual(
      sections[0].rows.map((r) => [r.number, r.start, !!r.rerun]),
      [
        [4, "10:00", false],
        [4, "11:00", true],
        [5, "12:00", false],
      ],
    );
  });

  test("sorts finals into their day, also across a month", () => {
    const at = (title, start) => ({
      id: title,
      title,
      rows: [{ id: title, name: "", who: "", start }],
    });
    const text = templateText(
      view.renderStartlist({
        sections: [
          at("Vorlauf Mai", "2027-05-31T10:00:00"),
          at("Vorlauf Juni", "2027-06-01T10:00:00"),
          at("Finale Mai", "2027-05-31T16:00:00"),
        ],
      }),
    );
    const found = text.match(/<h3>[^<]+/g);
    assert.deepEqual(found, [
      "<h3>Vorlauf Mai",
      "<h3>Finale Mai",
      "<h3>Vorlauf Juni",
    ]);
  });
});
