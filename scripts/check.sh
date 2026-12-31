#!/usr/bin/env bash
# Runs every check of this repository. Keep going after a failure and exit 1 at the end.
#
# Items:
#   git sources     cargo fetch --locked; every git dependency declared in Cargo.toml is locked
#                   at exactly its declared rev (scripts/check_git_sources.py)
#   fmt             cargo fmt --all --check
#   clippy          each package of crates/ on its own, all targets, default features, -D warnings
#   clippy --all-features
#                   workspace, all targets, -D warnings
#   test            workspace --all-targets, default and --all-features
#   doctest         workspace --doc, default and --all-features
#   doc             cargo doc --workspace --all-features --no-deps with RUSTDOCFLAGS="-D warnings"
#   no_std          for each package whose src/lib.rs declares no_std (scripts/no_std_packages.py):
#                   cargo build on x86_64-unknown-none, plus iku --no-default-features and --all-features
#
# Environment (read by cargo, not set here): CARGO_NET_OFFLINE, CARGO_BUILD_JOBS,
# RUST_TEST_THREADS, CARGO_TARGET_DIR, RUSTFLAGS.
set -u
cd "$(dirname "${BASH_SOURCE[0]}")/.."

failed=()
run() {
  local name=$1
  shift
  echo "== $name"
  "$@"
  local status=$?
  if [ "$status" -eq 0 ]; then
    echo "ok"
  else
    echo "FAILED (exit $status)"
    failed+=("$name")
  fi
}

git_sources() {
  local metadata
  metadata=$(mktemp) || return 1
  cargo fetch --locked &&
    cargo metadata --locked --format-version 1 >"$metadata" &&
    python3 scripts/check_git_sources.py "$metadata"
  local status=$?
  rm -f "$metadata"
  return $status
}

no_std_packages=$(python3 scripts/no_std_packages.py) || {
  echo "cannot derive the no_std package list"
  exit 1
}
[ -n "$no_std_packages" ] || { echo "no_std package list is empty"; exit 1; }

run "git sources" git_sources
run "fmt" cargo fmt --all --check
for package in crates/*/; do
  package=$(basename "$package")
  run "clippy: $package" cargo clippy --locked -p "$package" --all-targets -- -D warnings
done
run "clippy --all-features" cargo clippy --locked --workspace --all-targets --all-features -- -D warnings
run "test" cargo test --locked --workspace --all-targets
run "test --all-features" cargo test --locked --workspace --all-targets --all-features
run "doctest" cargo test --locked --workspace --doc
run "doctest --all-features" cargo test --locked --workspace --doc --all-features
run "doc" env RUSTDOCFLAGS="-D warnings" cargo doc --locked --workspace --all-features --no-deps
for package in $no_std_packages; do
  run "no_std: $package" cargo build --locked -p "$package" --target x86_64-unknown-none
done
run "no_std: iku --no-default-features" cargo build --locked -p iku --target x86_64-unknown-none --no-default-features
run "no_std: iku --all-features" cargo build --locked -p iku --target x86_64-unknown-none --all-features

echo
if [ "${#failed[@]}" -ne 0 ]; then
  echo "FAILED items:"
  printf '  %s\n' "${failed[@]}"
  exit 1
fi
echo "all checks ok"
