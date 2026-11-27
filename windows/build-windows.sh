#!/bin/zsh
# Runs the unit tests on this Mac, then cross-compiles Keyring.exe for 64-bit Windows.
#   ./build-windows.sh          build dist/Keyring.exe (+ .sha256)
#   ./build-windows.sh release  also sign it (.sig) for in-app updates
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
( cd dist && shasum -a 256 Keyring.exe > Keyring.exe.sha256 )
echo "Built $(pwd)/dist/Keyring.exe"
cat dist/Keyring.exe.sha256

if [[ "${1:-}" == "release" ]]; then
  # Sign for in-app updates with the key in the login Keychain (see ../scripts/release-signer.swift).
  # The private key only travels through a pipe; it is never printed or written to disk.
  echo "==> Signing the release for in-app updates"
  VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
  SIGNER=../build/release-signer
  mkdir -p ../build
  if [[ ! -x "$SIGNER" || ../scripts/release-signer.swift -nt "$SIGNER" ]]; then
    swiftc -O -o "$SIGNER" ../scripts/release-signer.swift
  fi
  security find-generic-password -s io.github.nobluejeans.keyring.update-signing-key -a ed25519 -w \
    | "$SIGNER" sign windows "$VERSION" dist/Keyring.exe >/dev/null
  PUB=$(sed -n 's/^pub const PUBLIC_KEY_B64: &str = "\(.*\)";/\1/p' src/update.rs)
  "$SIGNER" verify "$PUB" dist/Keyring.exe
  # Cross-check with the app's own Rust verification code.
  KEYRING_SAMPLE_SIG="$PWD/dist/Keyring.exe.sig" cargo test --quiet verifies_a_sig_made_by_the_mac_signer_tool
fi
