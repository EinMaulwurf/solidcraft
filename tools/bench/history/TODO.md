# Design history handoff · [#7733](https://github.com/tangency-labs/solidcraft/issues/7733)

## Goal and scope

The long-term goal is to support most or all of Onshape's version-control workflows in SolidCraft. Use public documentation as a functional reference and design an independent implementation. The main use case is AI-assisted CAD. A person should be able to protect Main, let several agents explore alternatives independently, review what changed and safely accept all or part of a result.

Design for automatic edit history, immutable named versions, editable branch workspaces, branch protection, a history graph, non-destructive restore, feature and geometry comparisons with a shared camera, selective merges and conflict resolution. Keep future synchronization possible. Real-time co-editing is a separate problem. **The current priority is a standalone, headless prototype.** Defer UI, MCP and cloud integration while awaiting maintainer feedback.

## Resume here

Start with [README.md](README.md), [RESULTS.md](RESULTS.md) and [the user's benchmark comment](https://github.com/tangency-labs/solidcraft/issues/7733#issuecomment-8182680705). Check for new feedback. The Rust prototype is **untracked in this checkout** on `prototype/design-history`. A fresh clone will not contain it. The fork is `origin` (EinMaulwurf), the project is `upstream`. Nothing has been pushed.

The proposed `.solidcraft/` directory sits beside the working `.sc` file. The tool currently takes an explicit directory. Moving the file alone leaves history behind. Large identical compressed entries are shared by hash. No delta compression or replay is required. Preserve exact saves for named versions and pre-AI rollback points. Rebuildable checkpoints omit caches and can produce different geometry after kernel changes.

Last checks on `7bbbb50e66` passed formatting, Clippy and five prototype tests including 1,032 tracked packages. The published timings used an earlier checkout detailed in RESULTS.md. This checkout has a local toolchain under `target/history-lab/` (set `CARGO_HOME` to its `cargo` directory and `RUSTUP_HOME` to its `rustup` directory) and SolidCraft CLI 0.76.0 there.

## Next prototype milestone

Begin with the versioned data model and compatibility tests below. The milestone is complete when two branches from protected Main can change independent parameters, compare and merge successfully, refuse conflicting edits and restore earlier states. Keep the existing shared objects and byte-exact restore. The following items are proposals.

- [ ] Version the history format. Separate immutable snapshots from commits with zero, one or two parent IDs, author, timestamp and description. Read existing single-parent records. Keep cache availability separate from retention.
- [ ] Give each design a stable ID. Add movable branch heads, pinned versions and a separate checkout per agent. Publish a head atomically only if it still points at the expected commit. Test two writers starting at the same head.
- [ ] Support history traversal, common ancestor lookup, protected branches, fast-forward and restore as a new commit. Local protection guards against accidents. Enforcing permissions across clients needs a trusted service.
- [ ] Report parameter and feature changes relative to a common base. Reuse `compare_design_bytes` in `crates/engine/src/version_compare.rs` for geometry. Flag ambiguous identities. Independent branches can allocate the same numeric feature ID.
- [ ] Demonstrate a three-way merge of independent edits to existing named parameters. Apply to a disposable copy through the engine, rebuild and validate, then publish with both parents. Refuse conflicts, unsupported changes and stale heads without moving the target. A partial cherry-pick records its source separately and keeps one parent.

## Reliability and benchmarks

- [ ] **Recovery.** Simulate interrupted writes and a full disk. Verify older versions remain readable and incomplete saves stay unpublished.
- [ ] **Retention.** Keep disposable autosaves separate from durable ancestry. Preserve merge bases, branch heads and pinned versions. Bound rolling checkpoints by bytes and test shared objects and damaged records before enabling deletion.
- [ ] **File identity.** Define what happens on rename, move, copy and Save As, including a missing `.solidcraft/` folder.
- [ ] **Growing designs.** Benchmark adding hundreds of features. The existing 200-edit test keeps feature count fixed.
- [ ] **Delta compression.** Compare against today's whole-part sharing on geometry-heavy edits. Measure storage, restore latency and damage from a missing base.

## Integration

Today, versions have one optional parent. Multiple children can share a base and restore independently. Automatic capture needs an engine hook for completed edits, including unsaved work. Preserve session undo and crash recovery separately.

Wait for maintainer feedback on UI, MCP and sync. Coordinate autosave and pre-AI capture with [#39622](https://github.com/tangency-labs/solidcraft/pull/39622).
