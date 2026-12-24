import assert from "node:assert/strict";
import { existsSync } from "node:fs";
import { describe, test } from "vite-plus/test";
import CupViewAdminSystem from "../src/ts/components/views/cup-view-admin-system.ts";

describe("livestream script download", () => {
  test("the system page links the script shipped with the app", () => {
    const view = Object.create(CupViewAdminSystem.prototype);
    for (const name of ["settings", "representatives", "users"]) {
      Object.defineProperty(view, name, {
        value: { render: () => undefined },
      });
    }
    Object.defineProperty(view, "error", { value: undefined });
    const href = "/assets/livestream/cup_livestream.py";
    assert.ok(
      view.render().strings.join("").includes(`href="${href}" download`),
    );
    assert.ok(existsSync(new URL(`../src/public${href}`, import.meta.url)));
  });
});
