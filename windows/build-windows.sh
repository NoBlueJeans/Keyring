#!/bin/zsh
# Runs the unit tests on this Mac, then cross-compiles Keyring.exe for 64-bit Windows.
# Needs: brew install rustup mingw-w64 && rustup default stable && rustup target add x86_64-pc-windows-gnu
set -euo pipefail
cd "${0:a:h}"
export PATH="$(brew --prefix rustup 2>/dev/null)/bin:$HOME/.cargo/bin:$PATH"

echo "==> Unit tests (portable core)"
cargo test

echo "==> Building Keyring.exe (x86_64-pc-windows-gnu)"
# Rust keeps source paths (for panic messages) in the binary. Rewrite the ones from this machine
# so the .exe doesn't contain the builder's username or folder layout.
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUSTFLAGS="--remap-path-prefix=$HOME/.cargo/registry/src=crates --remap-path-prefix=$HOME/.cargo/git/checkouts=git --remap-path-prefix=$HOME/.rustup=rustup --remap-path-prefix=$PWD=keyring --remap-path-prefix=$HOME=~"
cargo build --release --target x86_64-pc-windows-gnu
EXE=target/x86_64-pc-windows-gnu/release/Keyring.exe

echo "==> Checking the .exe for local paths"
if LC_ALL=C grep -a -q -i -e "$HOME" -e "/Users/$USER" "$EXE"; then
  echo "!! Keyring.exe contains a local path from this machine; refusing to copy it to dist/." >&2
  exit 1
fi

mkdir -p dist
cp "$EXE" dist/
echo "Built $(pwd)/dist/Keyring.exe"
shasum -a 256 dist/Keyring.exe
