#!/bin/sh
# Cargo's RUSTC_WRAPPER for releases: keeps the paths of the building machine out of the programs.
# Panic messages name source files, and fagent-server falls back to the checkout it was built in
# as its workspace (`fagent` always passes --workspace). As a wrapper it also reaches the WASM
# builds, which set RUSTFLAGS themselves.
rustc=$1
shift
crate=
for argument; do
  [ "$crate" != --crate-name ] || { crate=$argument; break; }
  [ "$argument" != --crate-name ] || crate=$argument
done
[ "$crate" != fagent_server ] || export CARGO_MANIFEST_DIR=/build/crates/server
# The last prefix that matches wins.
exec "$rustc" "$@" --remap-path-prefix "$HOME=/build" --remap-path-prefix "$FAGENT_BUILD_ROOT=/build"
