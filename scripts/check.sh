#!/usr/bin/env bash
# The one check. A change is done when this passes.
set -euo pipefail
cd "$(dirname "$0")/.."

cargo fmt --all --check
# Every module is a feature: check them all.
cargo clippy --all-targets --all-features --locked -- -D warnings
cargo nextest run --all-features --locked
cargo test --doc --all-features --locked
# input's Windows code, from any host: clippy for Windows. Its own target directory keeps the builds above.
cargo clippy --all-targets --all-features --locked --target x86_64-pc-windows-msvc --target-dir target/windows \
  -- -D warnings
if [ "$(uname -s)" = Darwin ]; then
  # discovery goes through the system's DNS-SD on iOS: check it for iOS, and test it on this Mac, where
  # `--cfg jeopseon_dns_sd` takes that way. Its own target directory keeps the builds above.
  cargo clippy --all-targets --all-features --locked --target aarch64-apple-ios -- -D warnings
  RUSTFLAGS="--cfg jeopseon_dns_sd" cargo clippy --all-targets --all-features --locked --target-dir target/dns-sd \
    -- -D warnings
  RUSTFLAGS="--cfg jeopseon_dns_sd" cargo nextest run --all-features --locked --target-dir target/dns-sd
fi
cargo deny --locked check

pnpm --dir site install --frozen-lockfile
pnpm --dir site check
