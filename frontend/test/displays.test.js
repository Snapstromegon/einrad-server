import assert from "node:assert/strict";
import { describe, test } from "vite-plus/test";
import { isPin, pairingUrl } from "../src/ts/displays.ts";

describe("isPin", () => {
  test("accepts exactly six digits", () => {
    assert.ok(isPin("012345"));
    assert.ok(!isPin("12345"));
    assert.ok(!isPin("1234567"));
    assert.ok(!isPin("12a456"));
  });
});

describe("pairingUrl", () => {
  test("opens the Anzeigen view with the PIN", () => {
    assert.equal(
      pairingUrl("https://cup.example", "012345"),
      "https://cup.example/admin-displays?pin=012345",
    );
  });
});
