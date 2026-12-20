import assert from "node:assert/strict";
import { describe, test } from "vite-plus/test";
import { clubMailto } from "../src/ts/video-qualification.ts";

describe("clubMailto", () => {
  const view = {
    event_contacts: [
      { name: "Veranstalter: Cup 2027", email: "orga@example.org" },
      { name: "Max Müller", email: "max@example.org" },
    ],
    federation_representatives: [
      { name: "Erika Beispiel", email: "erika@example.org", label: "Nord" },
      { name: "Lena Schmitz", email: "lena@example.org", label: "" },
    ],
    act: {
      name: "Kür & Mehr",
      act_type: "pair",
      clubs: "RC Beispiel",
      riders: ["Anna Muster", "Bea Muster"],
    },
  };

  /** Splits `mailto:<to>?<query>` into the recipients and the decoded fields. */
  const parse = (href) => {
    const [head, query] = href.split("?");
    assert.ok(head.startsWith("mailto:"));
    return {
      to: head.slice("mailto:".length),
      fields: Object.fromEntries(
        query
          .split("&")
          .map((pair) => pair.split("="))
          .map(([key, value]) => [key, decodeURIComponent(value)]),
      ),
    };
  };

  test("sends to the representatives and copies the event contacts", () => {
    const { to, fields } = parse(clubMailto(view, ""));
    assert.equal(to, "erika@example.org,lena@example.org");
    assert.equal(fields.cc, "orga@example.org,max@example.org");
  });

  test("names the club, the act, its type and the riders", () => {
    const { fields } = parse(clubMailto(view, ""));
    assert.equal(
      fields.subject,
      "Antrag auf Videoqualifikation: RC Beispiel – Kür & Mehr",
    );
    for (const line of [
      "Verein: RC Beispiel",
      "Kür: Kür & Mehr",
      "Kürart: Paarkür",
      "Fahrer/innen: Anna Muster, Bea Muster",
    ]) {
      assert.ok(fields.body.includes(line), line);
    }
    assert.ok(fields.body.includes("ausgefüllte Antragsformular (PDF)"));
  });

  test("an act without a title is called Ohne Titel", () => {
    const { fields } = parse(
      clubMailto({ ...view, act: { ...view.act, name: "" } }, ""),
    );
    assert.ok(fields.body.includes("Kür: Ohne Titel"));
    assert.ok(fields.subject.endsWith("– Ohne Titel"));
  });

  test("names the video only once it is entered", () => {
    assert.ok(!parse(clubMailto(view, "  ")).fields.body.includes("Video:"));
    const { fields } = parse(
      clubMailto(view, " https://example.org/v?a=1&b=2 "),
    );
    assert.ok(fields.body.includes("Video: https://example.org/v?a=1&b=2\r\n"));
  });

  test("encodes special characters and line breaks", () => {
    const href = clubMailto(view, "");
    assert.ok(!href.includes(" "));
    assert.ok(!href.includes("\n"));
    assert.ok(href.includes("%0D%0A"));
    assert.ok(href.includes("K%C3%BCr%20%26%20Mehr"));
  });

  test("works without recipients", () => {
    const empty = {
      ...view,
      event_contacts: [],
      federation_representatives: [],
    };
    const { to, fields } = parse(clubMailto(empty, ""));
    assert.equal(to, "");
    assert.equal(fields.cc, undefined);
  });
});
