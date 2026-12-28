import assert from "node:assert/strict";
import {
  mkdtempSync,
  readFileSync,
  readdirSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { packageEngineWasm } from "../../scripts/package-engine-wasm.mjs";

test("the packaged engine carries the notice of the Vello crates in it", (t) => {
  const root = mkdtempSync(join(tmpdir(), "fagent-engine-package-"));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const [input, output] = [root, join(root, "out")];
  // A second build replaces the first one's module and keeps the notice.
  for (const build of ["first", "second"]) {
    writeFileSync(join(input, "fagent_engine_wasm.js"), build);
    writeFileSync(join(input, "fagent_engine_wasm_bg.wasm"), build);
    const { js, wasm } = packageEngineWasm(input, output);
    const compressed = [js, wasm].flatMap((name) => [
      name,
      `${name}.br`,
      `${name}.gz`,
    ]);
    assert.deepEqual(
      readdirSync(output).sort(),
      [...compressed, "LICENSE-vello.txt", "manifest.json"].sort(),
    );
  }
  const notice = readFileSync(join(output, "LICENSE-vello.txt"), "utf8");
  assert.match(notice, /^Copyright 2020 the Vello Authors\n/);
  assert.match(notice, /shall be included in all copies/);
  // It stands for every Vello crate that is built from vendor/.
  const vendor = new URL("../../vendor/", import.meta.url);
  for (const crate of ["vello_common", "vello_gpu"])
    assert.equal(
      readFileSync(new URL(`${crate}/LICENSE-MIT`, vendor), "utf8"),
      notice,
    );
});
