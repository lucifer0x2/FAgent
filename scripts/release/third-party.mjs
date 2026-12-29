// Writes the licenses of everything that is built into a program of a release.
// Usage: node scripts/release/third-party.mjs <source tree> <cargo package> <output file>
// For fagent-server also those of the web viewer, whose web/node_modules must be installed.
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";

const [source, program, output] = process.argv.slice(2);
if (!output)
  throw new Error("Usage: third-party.mjs <source> <package> <output>");
const cargo = (...args) =>
  execFileSync("cargo", [...args, "--offline", "--locked"], {
    cwd: source,
    encoding: "utf8",
    maxBuffer: 256 << 20,
    stdio: ["ignore", "pipe", "ignore"],
  });
const LICENSE = /^(licen[cs]e|copying|notice|copyright|unlicense|ofl)/i;

function texts(directory) {
  return readdirSync(directory, { withFileTypes: true })
    .filter((entry) => entry.isFile() && LICENSE.test(entry.name))
    .map((entry) => readFileSync(join(directory, entry.name), "utf8").trim());
}

function crates() {
  const packages = new Map(
    JSON.parse(cargo("metadata", "--format-version", "1")).packages.map(
      (item) => [`${item.name} ${item.version}`, item],
    ),
  );
  const used = (name, target) =>
    cargo(
      ...["tree", "-p", name, "-e", "normal", "--target", target],
      ...["--prefix", "none", "--format", "{p}"],
    )
      .split("\n")
      .map((line) => /^(\S+) v(\S+)/.exec(line))
      .filter(Boolean)
      .map((match) => `${match[1]} ${match[2]}`);
  const host = /^host: (.*)$/m.exec(
    execFileSync("rustc", ["-vV"], { encoding: "utf8" }),
  )[1];
  const names = new Set(used(program, host));
  if (program === "fagent-server")
    for (const wasm of ["fagent-engine-wasm", "fagent-scene-wasm"])
      for (const name of used(wasm, "wasm32-unknown-unknown")) names.add(name);
  return [...names]
    .map((name) => packages.get(name))
    .filter((item) => !item.name.startsWith("fagent-"))
    .map((item) => ({
      name: `${item.name} ${item.version}`,
      license: item.license ?? "see below",
      home: item.repository ?? `https://crates.io/crates/${item.name}`,
      texts: texts(dirname(item.manifest_path)),
    }));
}

function viewerPackages() {
  const { packages } = JSON.parse(
    readFileSync(join(source, "web/package-lock.json"), "utf8"),
  );
  return Object.entries(packages)
    .filter(([path, item]) => path && !item.dev && !item.devOptional)
    .filter(([path]) => existsSync(join(source, "web", path)))
    .map(([path, item]) => ({
      name: `${path.split("node_modules/").pop()} ${item.version}`,
      license: item.license ?? "see below",
      home: `https://www.npmjs.com/package/${path.split("node_modules/").pop()}`,
      texts: texts(join(source, "web", path)),
    }));
}

const own = [
  {
    name: "Noto Sans",
    license: "OFL-1.1",
    home: "https://fonts.google.com/noto",
    texts: [readFileSync(join(source, "renderer/fonts/OFL.txt"), "utf8")],
  },
];
if (program === "fagent-desktop")
  own.push({
    name: "Material Symbols",
    license: "Apache-2.0",
    home: "https://github.com/google/material-design-icons",
    texts: [
      readFileSync(
        join(source, "crates/desktop/assets/icons/LICENSE.txt"),
        "utf8",
      ),
    ],
  });
const items = [
  ...own,
  ...[
    ...crates(),
    ...(program === "fagent-server" ? viewerPackages() : []),
  ].sort((a, b) => (a.name < b.name ? -1 : 1)),
];

// Many share a text to the letter: each one is written once, after the names it is for.
const byText = new Map();
for (const item of items)
  for (const text of item.texts) {
    const key = text.replace(/\s+/g, " ").trim();
    const known = byText.get(key) ?? { text: text.trim(), names: [] };
    if (!known.names.includes(item.name)) known.names.push(item.name);
    byText.set(key, known);
  }
const rule = "=".repeat(78);
writeFileSync(
  output,
  [
    `Third-party software in ${program}`,
    "",
    ...items.map(
      (item) =>
        `${item.name} | ${item.license} | ${item.home}${item.texts.length ? "" : " | ships no license file"}`,
    ),
    ...[...byText.values()].flatMap(({ text, names }) => [
      "",
      rule,
      names.join(", "),
      rule,
      "",
      text,
    ]),
    "",
  ].join("\n"),
);
console.log(
  `${items.length} third-party items, ${byText.size} license texts, ${items.filter((item) => !item.texts.length).length} without a file`,
);
