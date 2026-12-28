#!/bin/zsh
# Builds dist/TM-80.exe for 64-bit Windows, from a Mac. On a Windows PC, use
# build-windows.cmd.
# Needs: brew install mingw-w64; rustup target add x86_64-pc-windows-gnu
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="/opt/homebrew/opt/rustup/bin:$HOME/.cargo/bin:$PATH"
target=x86_64-pc-windows-gnu
cargo build --release -p tm80 --target $target
mkdir -p dist
cp target/$target/release/tm80.exe dist/TM-80.exe
cp crates/tm80-core/data/SCOWL-LICENSE.txt dist/
ls -l dist/TM-80.exe
