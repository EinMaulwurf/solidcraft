# Local design history experiment for #7733

[Measurements and recommendation](RESULTS.md) · [Issue](https://github.com/tangency-labs/solidcraft/issues/7733)

This standalone Rust tool archives existing SolidCraft saves. It does not modify SolidCraft, the original design or the .sc format. Use a private, local scratch directory and trusted test saves. Keep your own backups.

## Archive existing alternatives

From the repository root, build the separate benchmark crate. Use the repository toolchain and start dependency resolution from the repository lock file in a fresh checkout.

```sh
lab=tools/bench/history
export CARGO_TARGET_DIR="$PWD/target"
cp Cargo.lock "$lab/Cargo.lock"
cargo test --release --manifest-path "$lab/Cargo.toml" -- --nocapture
cargo build --release --manifest-path "$lab/Cargo.toml"
bench="$CARGO_TARGET_DIR/release/history-bench"
```

With three existing saved states, give the two alternatives the same parent. A dash in the parent position creates a root. Each save prints a commit ID. These commands create detached history without moving branches.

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

## Review and merge agent work

Run the complete scenario with Python 3.11+ and a trusted SolidCraft CLI (tested with 0.76.0 and 0.77.0). The CLI must support `inspect.check_body`. Version 0.73.0 lacks this command. The scenario creates a temporary history, generates actual saves, checks refusals and verifies the merged solid and the exact restored file.

```sh
python3 "$lab/workflow.py" "$bench" solidcraft-cli
```

For manual use, set `SOLIDCRAFT_CLI` to the executable if it is outside PATH. Set `HISTORY_AUTHOR` to label commits (default `local`). This example starts with a packaged `Block.sc` whose user parameters are `span` and `rise`. Use a fresh directory per design. Keep the same filename in each checkout because Save As can change the document name.

```sh
root=$("$bench" save history - "Before agents" Block.sc)
"$bench" init history "$root"
"$bench" pin history Original "$root"
"$bench" branch history width "$root"
"$bench" branch history height "$root"
mkdir width height
w=$("$bench" checkout history width width/Block.sc)
h=$("$bench" checkout history height height/Block.sc)
# Edit each checkout independently and save it before committing.
a=$("$bench" commit history width "$w" "Widen block" width/Block.sc)
b=$("$bench" commit history height "$h" "Raise block" height/Block.sc)
"$bench" compare history "$a" "$b"
python3 "$lab/evaluate.py" --review "$bench" solidcraft-cli history "$a" "$b"
merged=$("$bench" merge history width "$a" height "$b")
"$bench" compare history "$root" "$merged"
"$bench" accept history Main "$root" width "$merged"
"$bench" refs history
"$bench" verify history
"$bench" log history "$merged"
restored=$("$bench" revert history width "$merged" "$root")
"$bench" accept history Main "$merged" width "$restored"
```

- `checkout` creates a fresh copy and prints its expected head. Keep that ID with the workspace. A stale commit fails. The tool never rewrites an existing checkout, including after merge or revert.
- `init` creates one design identity and protected Main at a full save. `branch` and `pin` take a reachable full commit. Pins are immutable. Only an explicit `accept` can advance Main. It checks both heads and requires the destination to be an ancestor of the reviewed source. Local protection prevents mistakes. Anyone with filesystem access can bypass it.
- `verify DIR` captures the current refs and checks each reachable commit and snapshot, including both parents and pick sources. It verifies hashes and reconstructs packages without invoking the CAD engine. The JSON report lists errors by commit ID and the command exits unsuccessfully on damage. An unreadable commit can hide further ancestors. Detached saves and leftover files are outside this check. It never repairs or deletes files.
- `log` emits the reachable graph as JSON lines in ID order. `base DIR A B` finds the unique latest common ancestor by ancestry. Unrelated or ambiguous histories fail. `revert` creates a child with the bytes of a full ancestor, preserving later work.
- `compare` reports both sides against their base, keyed by parameter name and numeric feature ID. Concurrent additions with the same key are ambiguous. A null `merge_error` only means the expression plan passed. The engine can still reject the combination.
- `merge` applies all incoming changes. Use `pick DIR TARGET EXPECTED SOURCE REVIEWED NAME [NAME ...]` to select incoming parameters. A pick records `picked_from` and only one parent so the rest of the source remains available for a later merge.
- Merging accepts only edits to existing user parameter expressions in simple, self-contained designs. Both sides must preserve every other document field and order. Extra non-cache parts, changed metadata, incompatible formats, conflicting selected expressions and ambiguous identities fail closed. For disposable saves, design names are limited to letters, digits, spaces, underscores and hyphens (160 bytes). Document JSON is limited to 32 MiB.
- A temporary CLI session opens the target without caches, runs a batch `parameters.change`, recomputes the timeline and requires a complete, sound `inspect.check_body` report. The resulting saved document must exactly match the planned JSON before publication. This deliberately rejects some valid designs, including ones that migrate on save. Use trusted standalone fixtures without external links. The CLI process is not sandboxed by the prototype.

### Measured review and optional body comparison

The `evaluate.py --review` command above extends the three-way diff with the CLI's body measurements and totals for the common base and both sides. A fresh CLI process evaluates each distinct save. It keeps body lists separate because names and positions in those lists can change independently. Equal volume alone does not establish that shapes match.

Build with the repository engine to run `geometry DIR A B`. It calls `compare_design_bytes` on those two saved states with a 120-second limit. The report includes body changes and volumes, tolerance, warnings and any accuracy limit. It omits display meshes. The default lightweight build needs only the external CLI for merges.

```sh
CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 cargo build -j1 --manifest-path "$lab/Cargo.toml" --features solidcraft-engine
python3 "$lab/workflow.py" "$CARGO_TARGET_DIR/debug/history-bench" solidcraft-cli --geometry
```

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

- Format 1 stores immutable JSON commits in `versions/` with zero to two parents, snapshot ID, description, author and Unix time in milliseconds. Older combined records remain readable in place with unknown author and time. `list` includes detached commits and any commits left behind by a losing writer. Use `refs` and `log` to see published history.
- Each record in `snapshots/` starts with a JSON line containing its format, rebuild flag and the offsets and IDs of shared parts. The remaining bytes are the gaps between those parts, including the ZIP headers and directory.
- `objects/` stores the exact compressed payload of each entry at least 16 KiB long. Smaller entries stay inline to limit file count. SHA-256 of stored bytes identifies records and objects. Compression differences can prevent sharing. No replay or parent lookup is needed on restore.
- The prototype reuses SolidCraft's container directory checks. It trusts the input save's meaning. Only SolidCraft can validate and evaluate the design. Hashes detect storage damage and do not authenticate the producer.
- Immutable files publish without replacement. Writers lock a stable `refs.lock`, recheck expected heads, then replace `refs.json` atomically with a synced temporary file. This assumes cooperating local writers and a filesystem supporting locks and atomic rename. On Unix each publication also syncs its containing directory. Create the parent of the history directory first. Other platforms have no directory durability guarantee. If a directory sync fails after a rename, the new file can already be visible. Inspect `refs` before retrying. There is no automatic repair, garbage collection, expiry, external dependency capture or UI. Traversal stops at 100,000 commits and refs are limited to 2 MiB. A production store would need to address these limits. Paths and credentials never belong in shared benchmark data.

## Proposed recovery and file identity rules

The prototype still takes an explicit history directory. These rules describe future automatic capture.

- A managed rename or move keeps the design ID and moves the history with the file. Verify the destination history and current save before retiring the source. If interrupted, preserve both copies and require an explicit choice before writing again.
- Copy and Save As start independent histories with new design IDs, rooted at full saves. To continue the same history in a separate workspace, use a branch checkout. A filesystem copy of the entire directory duplicates the ID. Treat it as a replica and never combine divergent heads automatically.
- If the sidecar is missing, open the design alone and pause capture. Allow explicit reattachment to a known history after checking its ID and comparing the saved bytes with the intended head. A mismatch needs review. A filename or identical file contents alone cannot prove identity. Starting fresh leaves any old history untouched.

For retention, record deliberate detached saves as explicit roots before reporting success. Track in-progress writers separately until they publish or abandon their candidate under the refs lock. An interrupted writer, an older unclassified record or an unreadable record requires review. A failed head update alone cannot establish that its commit is disposable because another writer may reference the same content. Preserve both parents, pick sources and every shared object needed by retained snapshots. Keep rolling checkpoints outside durable ancestry. The current tool never deletes records.

## Repeat the 200-edit history test

Use the same setup and a fresh output directory. The long sequence alternates hole and spacing edits in a single SolidCraft session. The depth test keeps all 201 states and compares full versions with one full version every ten edits. Each restore runs after the complete history has been written.

```sh
python3 "$lab/generate.py" solidcraft-cli "$work/series" long
"$bench" depth "$work/series/long" > "$work/depth.jsonl"
python3 "$lab/summarize.py" "$work/depth.jsonl"
```

To measure a growing feature tree, start with one 10 mm cube and add 200 more in a grid with 2 mm gaps. Each save adds one feature and one body. Use the same storage policies and restore checks as the fixed-size assembly.

```sh
python3 "$lab/generate.py" solidcraft-cli "$work/grid" growing
"$bench" depth "$work/grid/growing" > "$work/growing.jsonl"
python3 "$lab/summarize.py" "$work/growing.jsonl"
```

For the sampled CLI comparison, select the same seven inputs. This independently checks the retained ZIP entries and compares measured geometry on the same CLI build.

```sh
mkdir -p "$work/sample/long"
for n in 000 001 049 100 151 199 200; do
    cp "$work/series/long/$n.sc" "$work/sample/long/"
done
python3 "$lab/evaluate.py" "$bench" solidcraft-cli "$work/sample" 1
```
