import assert from "node:assert/strict";
import { describe, test } from "vite-plus/test";
import CupViewStartlist from "../src/ts/components/views/cup-view-startlist.ts";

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

const section = (start_number) => ({
  category: { name: "EWU13", description: "Einzel Weiblich U13" },
  acts: [
    {
      act: {
        id: "1",
        name: "Sternenstaub",
        act_type: "single",
        participants: [
          { firstname: "Erika", lastname: "Mustermann", club_name: "RSV" },
        ],
        start_number,
      },
    },
  ],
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
});
