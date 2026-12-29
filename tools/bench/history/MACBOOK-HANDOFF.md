# Resume the headless history prototype on the 24 GB MacBook

**Verified on macOS 27.0.1 (APFS)** — Both workflows passed with CLI 0.77.0, including one changed body from 1,000 to 1,920 mm³ at 0.0246577 mm tolerance with no warnings or accuracy limit. Formatting, release Clippy and all 12 tests passed, including 1,032 tracked packages. The next priority is recovery in [TODO.md](TODO.md). Keep changes in `tools/bench/history`.

## Get the branch

In a clean SolidCraft checkout, fetch the branch from the fork. Its base is `7bbbb50e66571664591eb22a28c14e55c6560fd2`. If the branch already exists locally, inspect it before switching.

```sh
git fetch https://github.com/EinMaulwurf/solidcraft.git prototype/design-history
git switch -c prototype/design-history FETCH_HEAD
git status -sb
```

## Run from the repository root

Use Rust 1.100.1, Python 3.11+ and a native macOS CLI. CLI 0.73.0 fails at merge because it lacks `inspect.check_body`. This checkout uses Homebrew rustup and a checksum-verified CLI from the project's 0.77.0 release. To reuse these local tools from the repository root, set the following variables before building. Other checkouts can use their own matching tools.

```sh
export CARGO_HOME="$PWD/target/history-lab/cargo" RUSTUP_HOME="$PWD/target/history-lab/rustup"
export PATH="$PWD/target/history-lab/cli/solidcraft-cli-0.77.0-macos-aarch64:/opt/homebrew/opt/rustup/bin:$PATH"
```

The benchmark crate is a separate workspace. Seed its ignored lockfile once.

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

**Success criteria** — The optional `geometry DIR A B` command calls `solidcraft_engine::version_compare::compare_design_bytes`. The workflow expects one changed body, no warnings or accuracy limit, and volumes of 1,000 and 1,920 mm³. If a check fails, capture the first error and inspect the report before changing any expectation.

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

The interrupted-writer tests passed on APFS on both sides of the refs rename. Physical power loss remains untested. Keep retention read-only until detached saves can be distinguished from losing writers' unpublished commits. Never delete records based on `verify` alone. Commit progress on the prototype branch.
