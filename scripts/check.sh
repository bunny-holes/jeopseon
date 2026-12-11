#!/usr/bin/env bash
# The one check. A change is done when this passes.
set -euo pipefail
cd "$(dirname "$0")/.."

cargo fmt --all --check
# Every module is a feature: check them all.
cargo clippy --all-targets --all-features --locked -- -D warnings
# No module has tests yet.
cargo nextest run --all-features --locked --no-tests=warn
cargo test --doc --all-features --locked
cargo deny --locked check
