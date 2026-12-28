import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { readFileSync } from "node:fs";
import { createServer } from "node:http";
import { test } from "node:test";

const read = (path) =>
  readFileSync(new URL(`../../${path}`, import.meta.url), "utf8");

test("every way to build has the same default render backend", () => {
  const places = {
    Dockerfile: /^ARG FAGENT_RENDER_BACKEND=(\w+)$/m,
    "compose.yaml": /FAGENT_RENDER_BACKEND: \$\{FAGENT_RENDER_BACKEND:-(\w+)\}/,
    "scripts/app.mjs": /process\.env\.FAGENT_RENDER_BACKEND \|\| "(\w+)"/,
    "scripts/native/build-release.sh":
      /^backend=\$\{FAGENT_RENDER_BACKEND:-(\w+)\}$/m,
    "scripts/native/deploy-common.sh":
      /^NATIVE_RENDER_BACKEND=\$\{FAGENT_RENDER_BACKEND:-(\w+)\}$/m,
    "crates/server/src/backend.rs": /b"" \| b"(\w+)" =>/,
  };
  for (const [path, pattern] of Object.entries(places))
    assert.equal(read(path).match(pattern)?.[1], "vello", path);
});

/** Runs a probe of the Kubernetes manifest as the container would; resolves with its exit code. */
async function probe(command, port) {
  const [program, ...args] = command;
  const child = spawn(program, args, {
    env: { PATH: process.env.PATH, PORT: String(port) },
    stdio: "ignore",
  });
  return (await once(child, "exit"))[0];
}

test("the Kubernetes probes need no Node and tell a healthy server from others", async (t) => {
  const manifest = read("deploy/kubernetes/base/app.yaml");
  const commands = [
    ...manifest.matchAll(/(\w+)Probe:\n +exec:\n +command:\n((?: +- .+\n)+)/g),
  ].map(([, name, list]) => [
    name,
    list
      .trimEnd()
      .split("\n")
      .map((line) => line.replace(/^ +- /, "").replace(/^'(.*)'$/, "$1")),
  ]);
  assert.deepEqual(
    commands.map(([name, [program]]) => [name, program]),
    ["startup", "readiness", "liveness"].map((name) => [name, "bash"]),
  );

  const asked = [];
  let answer = 200;
  const server = createServer((request, response) => {
    asked.push(`${request.headers.host} ${request.url}`);
    if (answer) response.writeHead(answer).end("body");
  }).listen(0, "127.0.0.1");
  await once(server, "listening");
  // Also after a failed assertion: a listening server would keep the test run alive.
  t.after(() => {
    server.close();
    server.closeAllConnections();
  });
  const { port } = server.address();
  const run = () =>
    Promise.all(commands.map(([, command]) => probe(command, port)));

  assert.deepEqual(await run(), [0, 0, 0]);
  const host = `127.0.0.1:${port}`;
  assert.deepEqual(asked.sort(), [
    `${host} /`,
    `${host} /`,
    `${host} /api/v1/projects`,
  ]);
  for (const other of [503, 403, null]) {
    // null: no answer, which has to end by itself.
    answer = other;
    assert.ok(
      (await run()).every((code) => code > 0),
      `answer ${other}`,
    );
  }
  server.closeAllConnections();
  await new Promise((resolve) => server.close(resolve));
  assert.ok(
    (await run()).every((code) => code > 0),
    "nothing listens",
  );
});
