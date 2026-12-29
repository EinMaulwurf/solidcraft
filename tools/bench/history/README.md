# Local design history experiment for #7733

[Measurements and recommendation](RESULTS.md) · [Issue](https://github.com/tangency-labs/solidcraft/issues/7733)

This standalone Rust tool archives existing SolidCraft saves. It does not modify SolidCraft, the original design or the .sc format. Use a private, local scratch directory and trusted test saves. Keep your own backups.

## Try two alternatives

From the repository root, build the separate benchmark crate. Use the repository toolchain and start dependency resolution from the repository lock file in a fresh checkout.

```sh
lab=tools/bench/history
export CARGO_TARGET_DIR="$PWD/target"
cp Cargo.lock "$lab/Cargo.lock"
cargo test --release --manifest-path "$lab/Cargo.toml" -- --nocapture
cargo build --release --manifest-path "$lab/Cargo.toml"
bench="$CARGO_TARGET_DIR/release/history-bench"
```

With three existing saved states, give the two alternatives the same parent. A dash in the parent position creates a root. Each save prints a version ID.

```sh
base=$("$bench" save history - "Before AI edits" original.sc)
a=$("$bench" save history "$base" "Wider" wider.sc)
b=$("$bench" save history "$base" "Taller" taller.sc)
"$bench" list history
"$bench" restore history "$a" inspect-wider.sc
cmp wider.sc inspect-wider.sc
```

The optional `checkpoint DIR PARENT FILE` command drops every `cache/` entry. **Restoring a checkpoint requires a rebuild and can change the resulting geometry.** Save a named version to keep the original file. Restore always requires a new destination. Keep the entire history directory together.

`list` reports an unreadable version record with its ID and an `error` field, then continues with the other records. A successful listing does not verify shared objects. Restore checks those objects and refuses to write a file if any required object is missing or damaged.

## Repeat the measurements

Use Python 3.11+ for the review scripts and a released `solidcraft-cli` on PATH. The CLI runs the repository examples and the acceptance scenario edits. Each case takes eight real saves from a single session. Use a quiet machine. Set TMPDIR to a directory on the disk being tested, since a memory-backed temporary directory would change the results.

```sh
work=$(mktemp -d "$CARGO_TARGET_DIR/history.XXXXXXXX")
export TMPDIR="$work"
python3 "$lab/generate.py" solidcraft-cli "$work/inputs"
for case in "$work"/inputs/*; do
    "$bench" bench "$case" || break
done > "$work/storage.jsonl"
python3 "$lab/evaluate.py" "$bench" solidcraft-cli "$work/inputs" 2 > "$work/evaluation.jsonl"
python3 "$lab/summarize.py" "$work/storage.jsonl" "$work/evaluation.jsonl"
```

The input directories also contain the CLI command timings and warnings in `run.log`. The two JSONL outputs contain raw per-version samples. A custom directory of packaged .sc saves works with `bench` too. Use sortable filenames in chronological order. Each file is limited to 256 MiB and the series to 512 MiB.

## Layout and limits

- Each record in `versions/` starts with a JSON line containing the parent ID, optional name, rebuild flag and the offsets and IDs of shared parts. The remaining bytes are the gaps between those parts, including the ZIP headers and directory.
- `objects/` stores the exact compressed payload of each entry at least 16 KiB long. Smaller entries stay inline to limit file count. SHA-256 of stored bytes identifies records and objects. Compression differences can prevent sharing. No replay or parent lookup is needed on restore.
- The prototype reuses SolidCraft's container directory checks. It trusts the input save's meaning. Only SolidCraft can validate and evaluate the design. Hashes detect storage damage and do not authenticate the producer.
- A single writer publishes synced temporary files without replacing existing destinations. There is no directory sync, crash recovery, garbage collection, automatic expiry, concurrent branch management, external dependency capture or UI. Listing reads whole records. A production store would need to address these limits. Paths and credentials never belong in shared benchmark data.

## Repeat the 200-edit history test

Use the same setup and a fresh output directory. The long sequence alternates hole and spacing edits in a single SolidCraft session. The depth test keeps all 201 states and compares full versions with one full version every ten edits. Each restore runs after the complete history has been written.

```sh
python3 "$lab/generate.py" solidcraft-cli "$work/series" long
"$bench" depth "$work/series/long" > "$work/depth.jsonl"
python3 "$lab/summarize.py" "$work/depth.jsonl"
```

For the sampled CLI comparison, select the same seven inputs. This independently checks the retained ZIP entries and compares measured geometry on the same CLI build.

```sh
mkdir -p "$work/sample/long"
for n in 000 001 049 100 151 199 200; do
    cp "$work/series/long/$n.sc" "$work/sample/long/"
done
python3 "$lab/evaluate.py" "$bench" solidcraft-cli "$work/sample" 1
```
