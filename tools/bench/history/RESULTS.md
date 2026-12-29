# What should a SolidCraft version keep?

**Keep the entire saved file for a named version or a rollback point before an AI experiment.** Share unchanged compressed parts across versions. Offer smaller, explicitly rebuildable checkpoints for intermediate work.

Across [200 consecutive edits](#200-consecutive-edits), the prototype kept all 201 states in 11.92 MB with a mix of full versions and checkpoints, versus 54.62 MB for separate files.

The same 1,936-body assembly produced two very different results over eight saves.

| Edit | Eight files | Eight full versions | Two full versions and six checkpoints |
|---|---:|---:|---:|
| Move the layers apart | 2.005 MB | 0.525 MB | 0.497 MB |
| Widen a hole in the repeated part | 2.091 MB | 2.093 MB | 0.721 MB |

With spacing edits the 211,736-byte body payload stayed identical. Storing it once saved **74%** while restoring every original byte. Dropping six caches saved only another 28 KB. With hole edits every body payload changed. Sharing added 2 KB of overhead. Rebuilding the six intermediate states instead cut storage by **65%** versus separate files.

The spacing series took a median **7.9 ms to archive** a completed full save, versus 3.0 ms to write a separate copy. Creating the original save took 70.8 ms. Opening and measuring a restored file took **0.48 s with its cache and 1.45 s without**. On the enclosure, a single history write took 218 ms, so even this small amount of extra work belongs off the UI thread.

These are file lengths, including history metadata, in decimal MB. The table below also reports allocated disk blocks. Eight saves of a repeated part are a useful stress test for instance placement, with limited diversity of geometry.

## Suggested first contribution

1. **Name a version.** Keep an immutable local record outside the working .sc file. Reuse an ordinary save's output bytes. If there are unsaved edits, capture those through the existing save path on a worker. Never mark the working file clean just for making a version. Confirm persistence before an agent starts an experiment.
2. **Try two alternatives.** Each edit sequence starts from the same parent ID and writes a new child. Keep the active design unchanged until the user chooses a result. Compare on demand with the existing [shape comparison code](../../../crates/engine/src/version_compare.rs) and a shared camera. A cheap thumbnail can precede full evaluation.
3. **Restore safely.** Open a copy first. To replace the current state, preserve unsaved work as another full version, verify that the active revision is still the expected one, then apply the selected version as a new head. Keep named versions pinned. Bound temporary storage by bytes and delete shared objects only when no retained version needs them.
4. **Use one command path for people and agents.** Expose save, list, compare and restore through engine commands with the existing MCP access limits. Defer merging, automatic retention rules and sync until the ownership and collaboration model is settled.

These measurements describe the original combined-record store preserved in commit `de28d128c7`. The [headless branch prototype](README.md#review-and-merge-agent-work) now writes a separate commit and snapshot. See the [format 1 storage check](#format-1-storage-check) below. Timings still need a fresh benchmark.

## Why preserve the saved model?

Rebuilding can change the result after a kernel upgrade. In the repository's [puzzle cube regression](../../../crates/engine/src/tests/shell_thin_rounds_saved.rs), an older build saved a solid with 32 faces. A rebuild successfully shells the part, producing 50 faces. The CLI also warned that the old mesh fixture rebuilt differently before the first benchmark save. An exact file restores the evidence available to SolidCraft. Identical future geometry still depends on the reader, external references and kernel.

## How the measurements were made

- Debian 13 x86-64, Intel Core i5-9500T, four available CPUs, 15 GiB RAM, ext4. Rust 1.99.1 release build using the repository's format crate at `7032f8a7`. SolidCraft CLI 0.76.0 generated and evaluated the saves.
- **assembly** and **holes** use [large-assembly.json](../../../examples/perf/large-assembly.json), a plate with 24 holes and a loft, patterned 22 × 22 × 4. Layer spacing runs from 30 to 37 mm. The independent hole series changes one diameter from 3.0 to 3.7 mm in 0.1 mm steps.
- **enclosure** uses the [sensor enclosure scenario](../../../crates/ui-egui/tests/scenarios/acceptance_sensor_enclosure.json), including USB offset, snap suppression, wall and height changes. **mesh** uses [a mesh conversion fixture](../../../crates/engine/src/tests/fixtures/reconstruct-two-balls-0.70.0.sc) plus a separate test box whose height changes from 10 to 17 mm. The imported mesh stays unchanged.
- Each series has eight distinct saves. A second generation reproduced all 32 input files byte for byte. A separate attempt to save the 5,484-feature SELENE rover terminated before producing a file. No rover timing is included.
- **copies** writes independent files. **full** shares identical compressed ZIP payloads of at least 16 KiB. **mixed** keeps the first and last saves in full and omits `cache/` for the six middle saves. **rebuild** omits `cache/` for every save. Both smaller policies use the same sharing mechanism.
- One warm-up and 12 measured passes per case and policy, rotating the order. The table gives median (minimum–maximum) across 96 operations per row. Storage is the final series size. Allocated KiB counts file blocks and excludes directories. File writes include temporary file creation, file sync and publication. OS page caches remained warm.
- **Store** starts with completed .sc bytes in memory. It includes hashing, checking existing objects and writing history. This is additional work after generating a save. **Restore file** reads the history and writes a new .sc. A user can also open an existing independent copy directly.
- The CLI's own eight `file.save_as` command times were 70.8 ms (69.3–109.2) for spacing, 105.4 ms (97.6–111.5) for holes, 99.4 ms (81.5–1,602.0) for the enclosure and 49.1 ms (48.1–1,142.7) for the mesh. The first save was particularly slow on the two small designs. Only one generation run contributed these command timings.
- **Eval** is a separate wall-clock test on restored files. It includes process startup, opening, measuring and emitting JSON, with a fresh CLI home per invocation. Each pair alternates order over two trials per version. The UI, rendering and time to first preview were outside the test.
- The test suite also restored 793 tracked ZIP designs byte for byte, and checked every retained part in the rebuildable copies against its original. That corpus test checks storage only. The CLI comparisons below cover the 32 generated files and compare the reported bodies and totals with absolute and relative tolerance of 1e-8 for floats.

## Raw measurements summarized

| Case | Policy | Bytes | Allocated KiB | Store ms | Restore file ms |
|---|---|---:|---:|---:|---:|
| assembly | copies | 2,005,064 | 1984 | 3.0 (2.1–11.2) | 3.0 (2.0–11.3) |
| assembly | full | 525,018 | 560 | 7.9 (4.5–30.4) | 4.5 (3.8–29.6) |
| assembly | mixed | 497,036 | 536 | 6.4 (2.6–55.4) | 4.1 (1.5–34.8) |
| assembly | rebuild | 275,972 | 320 | 4.9 (2.5–36.5) | 2.4 (1.2–10.5) |
| enclosure | copies | 1,192,822 | 1180 | 2.3 (1.8–9.4) | 2.3 (1.7–3.8) |
| enclosure | full | 744,786 | 764 | 5.5 (2.7–217.9) | 3.4 (2.8–4.3) |
| enclosure | mixed | 339,957 | 352 | 3.0 (1.3–13.6) | 1.7 (1.2–4.0) |
| enclosure | rebuild | 49,740 | 64 | 1.8 (1.2–4.9) | 1.5 (1.1–2.9) |
| holes | copies | 2,091,054 | 2068 | 2.6 (2.2–5.3) | 2.6 (2.0–4.3) |
| holes | full | 2,093,160 | 2100 | 7.5 (5.8–15.0) | 4.3 (3.7–7.2) |
| holes | mixed | 721,476 | 756 | 4.8 (2.9–15.4) | 2.2 (1.4–10.4) |
| holes | rebuild | 276,468 | 320 | 3.8 (2.3–9.1) | 1.9 (1.3–3.5) |
| mesh | copies | 4,416,538 | 4320 | 3.2 (2.3–6.9) | 2.9 (2.3–4.7) |
| mesh | full | 1,586,348 | 1580 | 9.3 (8.3–22.2) | 5.9 (5.4–6.8) |
| mesh | mixed | 707,951 | 716 | 6.3 (5.5–21.8) | 5.0 (4.5–12.4) |
| mesh | rebuild | 415,154 | 428 | 5.9 (5.4–21.1) | 4.9 (4.4–5.8) |

| Case | Full eval ms | Rebuild eval ms | Matching reports |
|---|---:|---:|---:|
| assembly | 483.4 (459.1–549.9) | 1446.9 (1405.1–1571.1) | 16/16 |
| enclosure | 122.6 (118.8–133.8) | 639.6 (559.8–758.3) | 16/16 |
| holes | 475.2 (457.1–530.5) | 1443.2 (1389.3–1766.6) | 16/16 |
| mesh | 46.6 (44.6–54.3) | 688.4 (669.5–790.3) | 16/16 |

## 200 consecutive edits

The CLI saved the original assembly and every subsequent edit in a single session. I alternated 100 diameter changes across eight holes with 100 changes in layer spacing. The design kept 1,936 occurrences throughout. All 201 parametric documents were distinct. The saves contained 101 distinct body payloads. This tests history depth with a fixed feature count. Adding hundreds of new features could also increase the size of each save.

- **Full** kept every save byte-for-byte, using 31.39 MB versus 54.62 MB for separate files, a 43% saving.
- **Tenth** kept the original and every tenth edit in full, plus 180 rebuildable checkpoints. That took 11.92 MB, a 78% saving. The interval is an example for comparison. An AI workflow could instead pin the start and accepted result of each experiment.
- **History length affected listing most clearly.** Listing a full history took 0.5 ms at 11 states and 8.9 ms at 201. The current implementation reads every version record. For longer histories, a separate index would allow loading one page at a time.
- **Direct restore stayed about as fast.** Full versions took a median 4.5 ms to recreate a file from the first 40 edits and 4.4 ms from the last 40. The slowest file restore took 171 ms at edit 110, a full version in the mixed history. All file operations should run off the UI thread.

The same machine and CLI were used as above. One warm-up and four measured passes per policy alternated policy order and restore direction. Each pass created a fresh store and restored every state after all 201 writes. Full files matched the original bytes. Checkpoints matched the cache-stripped input. The table shows medians (minimum–maximum). Listing includes formatting the full list in memory. Store time starts with a completed save. File restore excludes opening in SolidCraft.

In a separate CLI check of states 0, 1, 49, 100, 151, 199 and 200, every pair of full and rebuilt reports agreed on body measurements and totals. Median opening and measuring time was 494 ms (470–546) with cache and 1,496 ms (1,423–1,714) without it.

| Policy | Edits | Separate saves (MB) | History (MB) | List ms |
|---|---:|---:|---:|---:|
| full | 10 | 2.93 | 1.79 | 0.5 (0.5–0.6) |
| full | 50 | 13.89 | 8.05 | 2.3 (2.3–2.3) |
| full | 100 | 27.57 | 15.88 | 4.5 (4.4–4.7) |
| full | 200 | 54.62 | 31.39 | 8.9 (8.8–9.5) |
| tenth | 10 | 2.93 | 0.83 | 0.3 (0.3–0.3) |
| tenth | 50 | 13.89 | 3.18 | 1.1 (1.1–1.5) |
| tenth | 100 | 27.57 | 6.10 | 2.0 (2.0–2.1) |
| tenth | 200 | 54.62 | 11.92 | 4.0 (4.0–4.0) |

| Policy | Edits | Store ms | Restore file ms |
|---|---|---:|---:|
| full | 1–40 | 8.1 (5.4–25.0) | 4.5 (3.9–9.4) |
| full | 161–200 | 6.9 (4.9–12.9) | 4.4 (3.9–6.1) |
| full | 1–200 | 7.1 (4.9–25.0) | 4.4 (3.9–19.2) |
| tenth | 1–40 | 7.6 (2.2–59.5) | 2.3 (1.2–4.7) |
| tenth | 161–200 | 3.9 (2.5–35.6) | 2.2 (1.4–4.6) |
| tenth | 1–200 | 4.1 (2.0–59.5) | 2.3 (1.2–171.0) |

## Growing designs

On Apple Silicon with macOS 27.0.1, APFS, Rust 1.100.1 release mode and CLI 0.77.0, the [growing series](README.md#repeat-the-200-edit-history-test) started with a 10 mm cube and added 200 separate cubes. All 201 saves had the expected feature count. CLI evaluation at edits 0, 10, 50, 100 and 200 confirmed the expected number of closed bodies, each 1,000 mm³. This tests independent additions. A tree with dependent features may behave differently.

| Policy | File bytes | Allocated bytes | Median store ms, edits 1–40 | Median store ms, edits 161–200 | Median restore ms, edits 1–200 |
|---|---:|---:|---:|---:|---:|
| Separate saves | 33,474,946 | — | — | — | — |
| Full | 33,569,307 | 35,590,144 | 23.1 | 39.5 | 9.0 |
| Tenth | 4,275,798 | 5,554,176 | 15.5 | 16.1 | 8.0 |

Full history cost 94,361 bytes more than separate saves. Keeping 21 exact saves and 180 rebuildable checkpoints reduced file bytes by 87.2%. The format 1 depth test used one warm-up and four measured passes per policy. All restores matched the expected full or cache-stripped bytes. Restore timing excludes opening and rebuilding. The earlier fixed-size measurements used different hardware and software, so their timings cannot isolate the effect of feature count.

## Format 1 storage check

I reran `depth` with the format 1 writer at `03631234d6` on the same saved 201 inputs, with the default author and 13-digit Unix millisecond timestamps. All four measured passes agreed on file lengths and allocated bytes. The benchmark checks each restore and includes detached commits, snapshots and shared objects. It excludes branch refs, working copies and directories. The build machine was busy, so this check makes no timing comparison.

| Policy | Original bytes | Format 1 bytes | Original allocated bytes | Format 1 allocated bytes |
|---|---:|---:|---:|---:|
| Full | 31,386,799 | 31,424,674 | 32,743,424 | 33,566,720 |
| Tenth | 11,924,062 | 11,961,676 | 13,234,176 | 14,057,472 |

Separating commit metadata added 37,875 bytes for Full and 37,614 for Tenth. Both policies used **823,296 additional bytes of disk blocks**, exactly 201 × 4,096. Small commit files can cost more on disk than their JSON suggests. A future benchmark should compare packing small records against loose files, including the cost of recovery and independent reads. The separate snapshots already allow several commits to point at one identical saved state. All 201 inputs here were distinct, so this test captures none of that benefit.
