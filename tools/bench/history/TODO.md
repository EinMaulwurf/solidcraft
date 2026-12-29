# Design history handoff · [#7733](https://github.com/tangency-labs/solidcraft/issues/7733)

## Goal and scope

The long-term goal is to support most or all of Onshape's version-control workflows in SolidCraft. Use public documentation as a functional reference and design an independent implementation. The main use case is AI-assisted CAD. A person should be able to protect Main, let several agents explore alternatives independently, review what changed and safely accept all or part of a result.

Design for automatic edit history, immutable named versions, editable branch workspaces, branch protection, a history graph, non-destructive restore, feature and geometry comparisons with a shared camera, selective merges and conflict resolution. Keep future synchronization possible. Real-time co-editing is a separate problem. **The current priority is a standalone, headless prototype.** Defer UI, MCP and cloud integration while awaiting maintainer feedback.

## Resume here

Start with [README.md](README.md), [RESULTS.md](RESULTS.md) and [the user's benchmark comment](https://github.com/tangency-labs/solidcraft/issues/7733#issuecomment-8182680705). Check for new feedback. The prototype is committed on `prototype/design-history`. Commit `de28d128c7` preserves the old storage experiment. The fork is `origin` (EinMaulwurf), the project is `upstream`. See [MacBook handoff](MACBOOK-HANDOFF.md) for the fork and build steps.

The proposed `.solidcraft/` directory sits beside the working `.sc` file. The tool currently takes an explicit directory. Moving the file alone leaves history behind. Large identical compressed entries are shared by hash. No delta compression or replay is required. Preserve exact saves for named versions and pre-AI rollback points. Rebuildable checkpoints omit caches and can produce different geometry after kernel changes.

Run the standalone tests, Clippy and `workflow.py` from the README. The package corpus currently covers 1,032 tracked saves. The published timings used an earlier checkout detailed in RESULTS.md. This checkout has a local toolchain under `target/history-lab/` (set `CARGO_HOME` to its `cargo` directory and `RUSTUP_HOME` to its `rustup` directory) and SolidCraft CLI 0.76.0 there.

## Headless branch milestone

The acceptance scenario in `workflow.py` branches from protected Main, compares and merges independent parameters, refuses conflicts and cycles, picks one edit, incorporates the remainder and restores exact bytes. Local protection uses explicit reviewed fast-forwards. Each agent needs a separate directory with the original filename.

- [x] Version the history format. Separate immutable snapshots from commits with zero, one or two parent IDs, author, timestamp and description. Read existing single-parent records. Keep cache availability separate from retention.
- [x] Give each design a stable ID. Add movable branch heads, pinned versions and a separate checkout per agent. Publish a head atomically only if it still points at the expected commit. Test two writers starting at the same head.
- [x] Support history traversal, common ancestor lookup, protected branches, fast-forward and restore as a new commit. Local protection guards against accidents. Enforcing permissions across clients needs a trusted service.
- [x] Compare parameters and features against a common base and flag ambiguous identities. Use `evaluate.py --review` for independent CLI measurements of the base and both tips.
- [ ] Verify the optional geometry command using the README build and `workflow.py --geometry` instructions. It calls `compare_design_bytes`. Full builds were terminated with SIGTERM while compiling the engine on this machine, including a single-job retry with 256 codegen units. The lightweight CLI review path is tested separately.
- [x] Demonstrate a three-way merge of independent edits to existing named parameters. Apply to a disposable copy through the engine, rebuild and validate, then publish with both parents. Refuse conflicts, unsupported changes and stale heads without moving the target. A partial cherry-pick records its source separately and keeps one parent.

## Next milestone

Prioritize recovery before automatic capture or deletion. A synced file and an atomic rename alone do not guarantee durable directory entries after power loss. A losing writer can leave complete but unreachable commits. Define how to distinguish these from deliberately detached saves before adding garbage collection. Keep pins, both merge parents and pick provenance in mind.

## Reliability and benchmarks

- [ ] **Recovery.** Fault tests now cover partial writes, file sync, rename and directory sync across objects, snapshots, commits and refs. A child exits holding the publication lock before replacing refs. Verify real power-loss behavior on disk and directory durability on other platforms.
- [ ] **Retention.** Keep disposable autosaves separate from durable ancestry. Preserve merge bases, branch heads and pinned versions. Bound rolling checkpoints by bytes and test shared objects and damaged records before enabling deletion.
- [ ] **File identity.** Define what happens on rename, move, copy and Save As, including a missing `.solidcraft/` folder.
- [ ] **Growing designs.** Benchmark adding hundreds of features. The existing 200-edit test keeps feature count fixed.
- [ ] **Small records.** Compare packed and loose commits after the [format 1 storage check](RESULTS.md#format-1-storage-check). Measure allocated bytes, recovery and read cost.
- [ ] **Delta compression.** Compare against today's whole-part sharing on geometry-heavy edits. Measure storage, restore latency and damage from a missing base.

## Integration

The design ID lives in the sidecar. Manual commits trust that the agent supplied a save of the intended design. Automatic capture needs an engine hook for completed edits, including unsaved work. Preserve session undo and crash recovery separately.

Wait for maintainer feedback on UI, MCP and sync. Coordinate autosave and pre-AI capture with [#39622](https://github.com/tangency-labs/solidcraft/pull/39622).
