# Releases for macOS

A release has two packages, both built from one commit of `main` by `scripts/release/package.sh`:

| File | What |
| --- | --- |
| `FAgent-<version>-macos-<arch>.zip` | `FAgent.app`, the [desktop app](DESKTOP.md) with its optional MCP server |
| `fagent-<version>-macos-<arch>.tar.gz` | The server only: `fagent` (a script), `bin/fagent-server` and the web viewer it serves |
| `SHA256SUMS` | Checksums of both |

Each package carries FAgent's licenses and `THIRD-PARTY-LICENSES.txt`. Linux runs the server from the
[Docker image](GETTING-STARTED.md#docker); there is no package for it.

## Make one

1. Set the same new version in every `crates/*/Cargo.toml` and in `web/package.json`, refresh both
   lockfiles, and merge that to `main`. The script refuses when the app and the server differ.
2. Fill the caches, because the build is offline: `npm ci`, `npm --prefix web ci` and
   `cargo fetch --locked`. It needs the tools of `scripts/native/build-release.sh --help`.
3. Package the commit:

   ```sh
   scripts/release/package.sh main .runtime/release/<version>
   ```

4. Try both packages with a data root of their own, never `~/.fagent`:

   ```sh
   ./fagent --port 0 --data-root "$(mktemp -d)"      # then: node docker/smoke.mjs <the URL it prints>
   FAGENT_DESKTOP_CONFIG_DIR="$(mktemp -d)" FAGENT_DATA_ROOT="$(mktemp -d)" FAgent.app/Contents/MacOS/FAgent
   ```

5. Tag that commit `v<version>` and publish the three files with it.

## What to know

- **Architecture:** the packages are for the machine that builds them; so far that is Apple silicon.
- **Signing:** with `CODESIGN_IDENTITY` the script signs with a Developer ID and the hardened runtime.
  Without one the app is signed ad hoc: macOS stops it at the first start, and the user has to allow
  it under System Settings, Privacy & Security. Notarizing is not part of the script.
- **Private paths:** compilers write the directories of the building machine into programs.
  `scripts/release/rustc-private-paths.sh` replaces them, and the script stops when it still finds
  one in a package.
- **`fagent-server` on its own** takes the checkout it was built in as its workspace. `fagent` passes
  the folder it lies in, so the viewer works wherever the package is; a symlink to `fagent` works too.
