import assert from "node:assert/strict";
import test from "node:test";
import { shownPath } from "../src/components/pathData.ts";

test("a short path is shown whole", () => {
  assert.equal(shownPath("m21 21-4-4"), "m21 21-4-4");
  const entries = [{ d: "M4 4h16", fill: "none" }, { d: "M0 0" }];
  assert.deepEqual(shownPath(entries), entries);
});

test("a long path shows its start and its length", () => {
  const d = `M0 0${"h1".repeat(400)}`;
  assert.equal(shownPath(d), `${d.slice(0, 200)}… (804 characters)`);
});

test("the entries of a list share the characters and keep their paint", () => {
  const long = `M0 0${"h1".repeat(75)}`;
  const shown = shownPath([
    { d: long, fill: { tokenId: "ink" } },
    { d: long, stroke: "none" },
    { d: "M9 9" },
  ]);
  assert.deepEqual(shown, [
    { d: long, fill: { tokenId: "ink" } },
    { d: `${long.slice(0, 46)}… (154 characters)`, stroke: "none" },
    { d: "… (4 characters)" },
  ]);
});
