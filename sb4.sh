#!/bin/sh
# Linux: builds the tools when they are not built or are out of date, then runs `sb4` from this
# checkout with what it is given. `sh sb4.sh build` builds everything from extracted/; see README.md.
set -e
cd "$(dirname "$0")"
# The C compiler setup put in the folder where the system has none (SteamOS): see tools/sb4/src/toolchain.rs.
if [ -x build-tools/bin/cc ]; then PATH="$PWD/build-tools/bin:$PATH"; export PATH; fi
cargo build --release --quiet -p sb4
exec target/release/sb4 "$@"
