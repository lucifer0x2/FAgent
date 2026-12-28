import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

const read = (path) =>
  readFileSync(new URL(`../../${path}`, import.meta.url), "utf8");

test("every Docker stage that runs cargo has all workspace members", () => {
  const list = read("Cargo.toml").match(/^members = \[(.*?)\]/ms)[1];
  const members = [...list.matchAll(/"([^"]+)"/g)].map((found) => found[1]);
  assert.ok(members.length > 10);
  // Cargo loads the manifest of every member, whichever package it builds.
  const stages = read("Dockerfile")
    .split(/^FROM /m)
    .filter((stage) => stage.includes("COPY Cargo.toml"));
  assert.equal(stages.length, 2);
  for (const stage of stages) {
    const copied = [...stage.matchAll(/^COPY (?!--from)(.+) \S+$/gm)].flatMap(
      (found) => found[1].split(" "),
    );
    for (const member of members) {
      const has = copied.some((path) => `${member}/`.startsWith(`${path}/`));
      assert.ok(has, `${stage.split("\n")[0]} lacks ${member}`);
    }
  }
});
