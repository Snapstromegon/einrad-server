import assert from "node:assert/strict";
import { describe, test } from "vite-plus/test";
import { awaitsVerification, verificationChip } from "../src/ts/mail.ts";

describe("awaitsVerification", () => {
  test("asks a pending user while mails can be sent", () => {
    assert.equal(awaitsVerification("pending", true), true);
  });

  test("asks nobody without SMTP or while it is unknown", () => {
    assert.equal(awaitsVerification("pending", false), false);
    assert.equal(awaitsVerification("pending", undefined), false);
  });

  test("never asks verified or skipped users", () => {
    assert.equal(awaitsVerification("verified", true), false);
    assert.equal(awaitsVerification("skipped", true), false);
  });
});

describe("verificationChip", () => {
  test("names every status", () => {
    assert.equal(verificationChip("verified").label, "verifiziert");
    assert.equal(verificationChip("pending").label, "unverifiziert");
    assert.equal(verificationChip("skipped").label, "nicht geprüft");
  });
});
