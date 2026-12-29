#!/bin/bash
# Packages one release for macOS from one git commit: FAgent.app and the `fagent` server.
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd -P)
# shellcheck source=scripts/native/deploy-common.sh
source "$HERE/../native/deploy-common.sh"

usage() {
  cat <<'USAGE'
Usage: package.sh <git-ref> <output-dir>

Builds both programs from the exact tree of <git-ref> and writes into <output-dir>, which must
not exist:
  FAgent-<version>-macos-<arch>.zip      FAgent.app
  fagent-<version>-macos-<arch>.tar.gz   the server, its web viewer and the `fagent` command
  SHA256SUMS
The version is the one of crates/desktop and crates/server, which must agree. The server is built
by scripts/native/build-release.sh; see its --help for the tools and caches it needs.

Environment (optional):
  CODESIGN_IDENTITY   a "Developer ID Application" identity. Without one the app is signed ad hoc,
                      and macOS asks the user to allow it by hand. Notarizing is not done here.
See docs/RELEASING.md.
USAGE
}

[[ "${1:-}" != --help && "${1:-}" != -h ]] || { usage; exit 0; }
[[ $# == 2 ]] || { usage >&2; exit 2; }
[[ $(uname -s) == Darwin ]] || die "Packages are built on macOS only"
ref=$1
output=$2
[[ "$output" == /* ]] || output="$PWD/$output"
[[ ! -e "$output" ]] || die "Output already exists: $output"
sha=$(git -C "$NATIVE_REPO" rev-parse --verify --quiet "$ref^{commit}") || die "Unknown git ref: $ref"
crate_version() { git -C "$NATIVE_REPO" show "$sha:crates/$1/Cargo.toml" | sed -n 's/^version = "\(.*\)"$/\1/p' | head -n 1; }
version=$(crate_version desktop)
[[ -n "$version" && "$version" == "$(crate_version server)" ]] ||
  die "crates/desktop and crates/server must have the same version"
arch=$(uname -m)

export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$NATIVE_REPO/.runtime/native/target}
# Compilers write the paths of this machine into programs; see rustc-private-paths.sh.
export RUSTC_WRAPPER="$HERE/rustc-private-paths.sh"
export FAGENT_BUILD_ROOT=$NATIVE_REPO
export CFLAGS="${CFLAGS:-} -ffile-prefix-map=$HOME=/build -ffile-prefix-map=$NATIVE_REPO=/build"

mkdir -p "$(dirname "$output")"
staging=$(mktemp -d "$(dirname "$output")/.package-${sha:0:12}.XXXXXX")
trap 'rm -rf "$staging"' EXIT
src="$staging/src"
out="$staging/out"
mkdir -p "$src" "$out"

say "Building the server of $sha ($ref)"
"$HERE/../native/build-release.sh" "$sha" "$staging/server"

say "Building the desktop app"
git -C "$NATIVE_REPO" archive "$sha" | tar -x -C "$src"
cargo build --offline --locked --release --manifest-path "$src/Cargo.toml" -p fagent-desktop
desktop="$CARGO_TARGET_DIR/release/fagent-desktop"
(cd "$src" && npm --prefix web ci --offline --no-audit --no-fund --ignore-scripts >/dev/null)

# What every copy has to carry.
notices() {
  cp "$src/LICENSE-MIT" "$src/LICENSE-APACHE" "$1/"
  node "$HERE/third-party.mjs" "$src" "$2" "$1/THIRD-PARTY-LICENSES.txt"
}

say "Assembling FAgent.app"
app="$staging/FAgent.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$desktop" "$app/Contents/MacOS/FAgent"
minimum=$(vtool -show-build "$desktop" | awk '$1 == "minos" { print $2; exit }')
[[ -n "$minimum" ]] || die "The app does not say which macOS it needs"
sed -e "s/@VERSION@/$version/g" -e "s/@MINIMUM@/$minimum/g" "$HERE/Info.plist.in" > "$app/Contents/Info.plist"
plutil -lint -s "$app/Contents/Info.plist"
iconset="$staging/FAgent.iconset"
mkdir "$iconset"
icon="$src/crates/desktop/assets/app-icon/app-icon-1024.png"
for size in 16 32 128 256 512; do
  sips -z "$size" "$size" "$icon" --out "$iconset/icon_${size}x${size}.png" >/dev/null
  sips -z "$((size * 2))" "$((size * 2))" "$icon" --out "$iconset/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$iconset" -o "$app/Contents/Resources/FAgent.icns"
notices "$app/Contents/Resources" fagent-desktop
if [[ -n "${CODESIGN_IDENTITY:-}" ]]; then
  codesign --force --options runtime --timestamp --sign "$CODESIGN_IDENTITY" "$app"
else
  warn "No CODESIGN_IDENTITY: the app is signed ad hoc"
  codesign --force --sign - "$app"
fi
codesign --verify --strict "$app"

say "Assembling the fagent server"
name="fagent-$version-macos-$arch"
server="$staging/$name"
mkdir -p "$server/bin"
cp "$staging/server/bin/fagent-server" "$server/bin/"
cp -R "$staging/server/web" "$server/web"
cp "$staging/server/REVISION" "$server/"
printf '%s\n' "$version" > "$server/VERSION"
install -m 755 "$HERE/fagent" "$server/fagent"
cp "$HERE/README.txt" "$server/"
notices "$server" fagent-server
[[ -z "${CODESIGN_IDENTITY:-}" ]] ||
  codesign --force --options runtime --timestamp --sign "$CODESIGN_IDENTITY" "$server/bin/fagent-server"
# build-release.sh keeps its output private; this one is for everybody.
chmod -R u+rwX,go+rX,go-w "$server" "$app"

say "Looking for paths of this machine"
for path in "$HOME" "$NATIVE_REPO"; do
  if grep -rlaF "$path" "$app" "$server" >&2; then die "These files name a directory of this machine"; fi
done

ditto -c -k --keepParent "$app" "$out/FAgent-$version-macos-$arch.zip"
COPYFILE_DISABLE=1 tar -C "$staging" --uid 0 --gid 0 --uname '' --gname '' -czf "$out/$name.tar.gz" "$name"
(cd "$out" && shasum -a 256 -- *.zip *.tar.gz > SHA256SUMS)
mv "$out" "$output"
say "FAgent $version ($sha): $output"
