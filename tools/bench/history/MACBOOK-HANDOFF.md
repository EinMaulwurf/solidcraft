# Resume the headless history prototype on the 24 GB MacBook

**First task** — Build the optional geometry comparison and run its end-to-end test. Keep changes in `tools/bench/history`. The prototype has no UI, cloud, MCP or changes to the SolidCraft save format.

## Get the branch

The branch is `prototype/design-history`. It is committed locally and has not been pushed. It starts at `7bbbb50e66571664591eb22a28c14e55c6560fd2`. A normal clone of the fork alone will not contain this work.

An incremental Git bundle is available on the Linux machine at `target/design-history.bundle`. Copy it to the MacBook. In a clean SolidCraft checkout containing the base commit, run the following, adjusting the bundle path as needed. If the branch already exists locally, inspect it before switching.

```sh
git bundle verify ~/Downloads/design-history.bundle
git fetch ~/Downloads/design-history.bundle refs/heads/prototype/design-history:refs/heads/prototype/design-history
git switch prototype/design-history
git status -sb
```

If the bundle needs regenerating, run this in the Linux checkout.

```sh
git bundle create target/design-history.bundle prototype/design-history ^7bbbb50e66571664591eb22a28c14e55c6560fd2
```

## Run from the repository root

Use the repository's Rust toolchain (1.100.1), Python 3.11+ and a native macOS `solidcraft-cli` on PATH. The Linux tests used CLI 0.76.0. Do not copy the Linux binaries, Cargo cache or toolchain. The benchmark crate is a separate workspace. Seed its ignored lockfile once.

```sh
lab=tools/bench/history
export CARGO_TARGET_DIR="$PWD/target"
export CARGO_BUILD_JOBS=1 CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
test -f "$lab/Cargo.lock" || cp Cargo.lock "$lab/Cargo.lock"
cli=$(command -v solidcraft-cli)
cargo build --manifest-path "$lab/Cargo.toml" --features solidcraft-engine
python3 "$lab/workflow.py" "$CARGO_TARGET_DIR/debug/history-bench" "$cli" --geometry
```

If the CLI is unavailable, the build can still run. The workflow needs the CLI to generate saves and validate merged models. Close memory-heavy apps before the build. Use a single Cargo job and avoid concurrent tests during kernel and engine compilation.

**Success criteria** — The optional `geometry DIR A B` command calls `solidcraft_engine::version_compare::compare_design_bytes`. The workflow expects one changed body, no warnings or accuracy limit, and volumes of 1,000 and 1,920 mm³. Only after a successful run, mark geometry verification complete in [TODO.md](TODO.md). If a check fails, capture the first error and inspect the report before changing any expectation.

## Verified lightweight path

```sh
cargo fmt --manifest-path "$lab/Cargo.toml" -- --check
cargo clippy --release --manifest-path "$lab/Cargo.toml" --all-targets -- -D warnings
cargo test --release --manifest-path "$lab/Cargo.toml" -- --nocapture
cargo build --release --manifest-path "$lab/Cargo.toml"
python3 "$lab/workflow.py" "$CARGO_TARGET_DIR/release/history-bench" "$cli"
```

On Linux the lightweight build passed Clippy, 12 Rust tests including 1,032 tracked packages, and the CLI workflow. The workflow independently measured 1,000, 1,200, 1,600 and 1,920 mm³ for the base, wider branch, taller branch and merged block. It also checked protection, conflicts, cyclic dependencies, selective picks, subsequent full merge, exact restore and reachable history verification. CLI measurements do not establish that the optional surface comparison works.

## What blocked Linux

The 15 GiB Linux machine had nearly full swap. Multiple full builds ended with SIGTERM while compiling the kernel or engine. The kernel compiled with a single job, but the engine was terminated even with 256 codegen units and a retry disabling engine debug assertions. A parallel Cargo check was also terminated in the kernel. Memory pressure was observed, but the signal alone does not establish a cause. No successful optional executable was produced. The unused `for_import` warning was not the fatal error.

Next, review [README.md](README.md), [RESULTS.md](RESULTS.md) and [TODO.md](TODO.md). Check macOS directory sync and interrupted-writer tests. Keep retention read-only until detached saves can be distinguished from losing writers' unpublished commits. Never delete records based on `verify` alone. Commit progress on the prototype branch.
