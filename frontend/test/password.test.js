import assert from "node:assert/strict";
import { describe, test } from "vite-plus/test";
import { getProblemWithPassword } from "../src/ts/password.ts";

describe("getProblemWithPassword", () => {
  test("asks for 8 characters", () => {
    assert.match(getProblemWithPassword("Aa1!Aa1"), /8 Zeichen/);
  });

  test("asks for 3 of the 4 kinds of characters", () => {
    for (const weak of ["abcdefgh", "abcdefg1", "ABCDEFG!"]) {
      assert.match(getProblemWithPassword(weak), /3 der folgenden/);
    }
    for (const good of ["abcdeF12", "abcde 1f!", "ABCDE-f9"]) {
      assert.equal(getProblemWithPassword(good), null);
    }
  });
});
